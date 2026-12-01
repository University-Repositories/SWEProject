use authentication::session::SessionToken;
use axum::{Router, body::Body, http::Request};
use chrono::{DateTime, TimeDelta, Utc};
use data_management::{SessionRepo, UserRepo};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use server::{
    app::{AppState, router},
    config::Config,
    game_sessions::{MatchError, MatchSessions},
};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::time::Duration;
use tower::ServiceExt;
use uuid::Uuid;

const CODE_LETTERS: &str = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const TURN_SECONDS: i64 = 45;

struct TestApp {
    app: Router,
    pool: PgPool,
    admin: PgPool,
    schema: String,
}

struct Player {
    id: String,
    cookie: String,
}

impl Player {
    fn uuid(&self) -> Uuid {
        Uuid::parse_str(&self.id).unwrap()
    }
}

impl TestApp {
    async fn new() -> Self {
        let url = std::env::var("ACCOUNT_TEST_DATABASE_URL")
            .expect("set ACCOUNT_TEST_DATABASE_URL to a local test database");
        let admin = PgPoolOptions::new()
            .max_connections(1)
            .connect(&url)
            .await
            .unwrap();
        let mut setup = admin.begin().await.unwrap();
        sqlx::query("SELECT pg_advisory_xact_lock(4242)")
            .execute(&mut *setup)
            .await
            .unwrap();
        sqlx::query("CREATE EXTENSION IF NOT EXISTS pg_trgm WITH SCHEMA public")
            .execute(&mut *setup)
            .await
            .unwrap();
        sqlx::query("CREATE EXTENSION IF NOT EXISTS \"uuid-ossp\" WITH SCHEMA public")
            .execute(&mut *setup)
            .await
            .unwrap();
        setup.commit().await.unwrap();
        let schema = format!("match_test_{}", Uuid::new_v4().simple());
        sqlx::query(&format!("CREATE SCHEMA {schema}"))
            .execute(&admin)
            .await
            .unwrap();
        let search_path = format!("SET search_path TO {schema}, public");
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .after_connect(move |connection, _| {
                let search_path = search_path.clone();
                Box::pin(async move {
                    sqlx::query(&search_path).execute(connection).await?;
                    Ok(())
                })
            })
            .connect(&url)
            .await
            .unwrap();
        data_management::run_migrations(&pool).await.unwrap();
        seed_catalog(&pool).await;
        let config = Config::from_lookup(|key| match key {
            "DATABASE_URL" => Some(url.clone()),
            "SESSION_TTL_SECONDS" => Some("3600".into()),
            "COOKIE_SECURE" => Some("false".into()),
            _ => None,
        })
        .unwrap();
        let app = router(AppState {
            pool: pool.clone(),
            config,
        });
        TestApp {
            app,
            pool,
            admin,
            schema,
        }
    }
    async fn player(&self, name: &str) -> Player {
        let user = UserRepo::new(self.pool.clone())
            .create(name, "not-a-real-hash")
            .await
            .unwrap();
        let token = SessionToken::generate().unwrap();
        SessionRepo::new(self.pool.clone())
            .create(user.id, &token.hash(), Utc::now() + TimeDelta::hours(1))
            .await
            .unwrap();
        Player {
            id: user.id.to_string(),
            cookie: format!("b4b_session={}", token.as_str()),
        }
    }
    async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        player: Option<&Player>,
    ) -> (u16, Value) {
        let mut request = Request::builder().method(method).uri(path);
        if let Some(player) = player {
            request = request.header("cookie", &player.cookie);
        }
        let body = match body {
            Some(value) => {
                request = request.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        let response = self
            .app
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let status = response.status().as_u16();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        (status, value)
    }
    async fn create(&self, player: &Player) -> Value {
        let (status, created) = self.call("POST", "/api/matches", None, Some(player)).await;
        assert_eq!(status, 201, "{created}");
        created
    }
    async fn join(&self, player: &Player, code: &str) -> (u16, Value) {
        self.call(
            "POST",
            "/api/matches/join",
            Some(json!({"inviteCode": code})),
            Some(player),
        )
        .await
    }
    async fn started(&self) -> (Player, Player, Value) {
        let alice = self.player("alice").await;
        let bob = self.player("bob").await;
        let created = self.create(&alice).await;
        let (status, joined) = self.join(&bob, code(&created)).await;
        assert_eq!(status, 200, "{joined}");
        (alice, bob, joined)
    }
    async fn read(&self, player: &Player, state: &Value) -> Value {
        let path = format!("/api/matches/{}", id(state));
        let (status, read) = self.call("GET", &path, None, Some(player)).await;
        assert_eq!(status, 200, "{read}");
        read
    }
    async fn submit(
        &self,
        player: &Player,
        state: &Value,
        turn_number: u64,
        recording: Uuid,
        credit: Uuid,
    ) -> (u16, Value) {
        let path = format!("/api/matches/{}/moves", id(state));
        let body = json!({
            "turnNumber": turn_number,
            "recordingId": recording,
            "creditId": credit,
        });
        self.call("POST", &path, Some(body), Some(player)).await
    }
    async fn expire_turns(&self, state: &Value, turns: i64) {
        let seconds = (turns - 1) * TURN_SECONDS + 1;
        sqlx::query(
            "UPDATE games SET turn_deadline = now() - make_interval(secs => $2) WHERE id = $1",
        )
        .bind(Uuid::parse_str(id(state)).unwrap())
        .bind(seconds as f64)
        .execute(&self.pool)
        .await
        .unwrap();
    }
    fn sessions(&self) -> MatchSessions {
        MatchSessions::new(self.pool.clone(), Duration::from_secs(TURN_SECONDS as u64))
    }
    async fn queue(&self, players: &[&Player]) {
        for player in players {
            sqlx::query("INSERT INTO match_queue (user_id) VALUES ($1)")
                .bind(player.uuid())
                .execute(&self.pool)
                .await
                .unwrap();
        }
    }
    async fn queued(&self) -> Vec<Uuid> {
        sqlx::query_scalar("SELECT user_id FROM match_queue ORDER BY user_id")
            .fetch_all(&self.pool)
            .await
            .unwrap()
    }
    async fn game_count(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM games")
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
    async fn finish(self) {
        self.pool.close().await;
        sqlx::query(&format!("DROP SCHEMA {} CASCADE", self.schema))
            .execute(&self.admin)
            .await
            .unwrap();
        self.admin.close().await;
    }
}

// Test catalog. Songs 1 to 5 all share one producer, so any of them can open and link
// to the others. Song 6 shares nothing with the others.
fn song(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

const SHARED: Uuid = Uuid::from_u128(1_001);
const LONER: Uuid = Uuid::from_u128(1_002);

async fn seed_catalog(pool: &PgPool) {
    for n in 1..=6 {
        sqlx::query(
            "INSERT INTO recordings (id, title, artist_name, year) VALUES ($1, $2, $3, 2000)",
        )
        .bind(song(n))
        .bind(format!("Song {n}"))
        .bind(format!("Artist {n}"))
        .execute(pool)
        .await
        .unwrap();
    }
    for (id, name) in [(SHARED, "Shared Producer"), (LONER, "Loner")] {
        sqlx::query("INSERT INTO credit_entities (id, kind, name) VALUES ($1, 'person', $2)")
            .bind(id)
            .bind(name)
            .execute(pool)
            .await
            .unwrap();
    }
    let links = (1..=5)
        .map(|n| (song(n), SHARED, "producer"))
        .chain([(song(6), LONER, "artist")]);
    for (recording, credit, role) in links {
        sqlx::query(
            "INSERT INTO recording_credits (recording_id, credit_id, role) VALUES ($1, $2, $3)",
        )
        .bind(recording)
        .bind(credit)
        .bind(role)
        .execute(pool)
        .await
        .unwrap();
    }
}

fn id(state: &Value) -> &str {
    state["id"].as_str().unwrap()
}

fn code(state: &Value) -> &str {
    state["inviteCode"].as_str().unwrap()
}

fn lives(state: &Value) -> Vec<u64> {
    players(state)
        .iter()
        .map(|player| player["lives"].as_u64().unwrap())
        .collect()
}

fn players(state: &Value) -> &Vec<Value> {
    state["players"].as_array().unwrap()
}

fn whose_turn(state: &Value) -> Option<&str> {
    players(state)
        .iter()
        .find(|player| player["isTurn"] == true)
        .map(|player| player["userId"].as_str().unwrap())
}

fn error_code(body: &Value) -> &str {
    body["error"]["code"].as_str().unwrap()
}

fn time(value: &Value) -> DateTime<Utc> {
    value.as_str().unwrap().parse().unwrap()
}

fn unplayed(state: &Value) -> Uuid {
    let mut played = vec![state["opening"]["id"].as_str().unwrap().to_string()];
    for link in state["links"].as_array().unwrap() {
        played.push(link["recording"]["id"].as_str().unwrap().to_string());
    }
    (1..=5)
        .map(song)
        .find(|candidate| !played.contains(&candidate.to_string()))
        .unwrap()
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn creates_a_waiting_match_with_an_invite_code() {
    let app = TestApp::new().await;
    let alice = app.player("alice").await;
    let created = app.create(&alice).await;
    assert_eq!(created["status"], "waiting");
    let invite = code(&created);
    assert_eq!(invite.len(), 6);
    assert!(invite.chars().all(|c| CODE_LETTERS.contains(c)), "{invite}");
    assert_eq!(players(&created).len(), 1);
    assert_eq!(created["players"][0]["username"], "alice");
    assert_eq!(lives(&created), vec![3]);
    assert!(created["turnEndsAt"].is_null());
    assert!(created["links"].as_array().unwrap().is_empty());

    let read = app.read(&alice, &created).await;
    assert_eq!(read["inviteCode"], created["inviteCode"]);
    let (status, current) = app
        .call("GET", "/api/matches/current", None, Some(&alice))
        .await;
    assert_eq!(status, 200);
    assert_eq!(current["id"], created["id"]);
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn joining_by_code_starts_the_creators_turn() {
    let app = TestApp::new().await;
    let alice = app.player("alice").await;
    let bob = app.player("bob").await;
    let created = app.create(&alice).await;
    let typed = format!("  {} ", code(&created).to_lowercase());
    let (status, joined) = app.join(&bob, &typed).await;
    assert_eq!(status, 200, "{joined}");
    assert_eq!(joined["status"], "active");
    assert!(joined["inviteCode"].is_null());
    assert_eq!(joined["players"][0]["username"], "alice");
    assert_eq!(joined["players"][1]["username"], "bob");
    assert_eq!(lives(&joined), vec![3, 3]);
    assert_eq!(whose_turn(&joined), Some(alice.id.as_str()));
    assert_eq!(joined["turnNumber"], 1);
    let left = time(&joined["turnEndsAt"]) - time(&joined["serverTime"]);
    assert!(left <= TimeDelta::seconds(TURN_SECONDS), "{left}");
    assert!(left > TimeDelta::seconds(TURN_SECONDS - 5), "{left}");

    let seen_by_alice = app.read(&alice, &joined).await;
    assert_eq!(seen_by_alice["version"], joined["version"]);
    assert_eq!(seen_by_alice["turnEndsAt"], joined["turnEndsAt"]);
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn unknown_and_malformed_codes_return_not_found() {
    let app = TestApp::new().await;
    let bob = app.player("bob").await;
    for typed in ["ZZZZZZ", "abc", "", "0O1I23"] {
        let (status, body) = app.join(&bob, typed).await;
        assert_eq!(status, 404, "{typed}");
        assert_eq!(error_code(&body), "NOT_FOUND");
    }
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn a_full_match_returns_match_full() {
    let app = TestApp::new().await;
    let alice = app.player("alice").await;
    let bob = app.player("bob").await;
    let carol = app.player("carol").await;
    let created = app.create(&alice).await;
    assert_eq!(app.join(&bob, code(&created)).await.0, 200);
    let (status, body) = app.join(&carol, code(&created)).await;
    assert_eq!(status, 409);
    assert_eq!(error_code(&body), "MATCH_FULL");
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn joining_your_own_match_returns_already_in_match() {
    let app = TestApp::new().await;
    let alice = app.player("alice").await;
    let created = app.create(&alice).await;
    let (status, body) = app.join(&alice, code(&created)).await;
    assert_eq!(status, 409);
    assert_eq!(error_code(&body), "ALREADY_IN_MATCH");
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn players_already_in_a_match_cannot_create_or_join_another() {
    let app = TestApp::new().await;
    let alice = app.player("alice").await;
    let bob = app.player("bob").await;
    let alices = app.create(&alice).await;
    app.create(&bob).await;

    let (status, body) = app.join(&bob, code(&alices)).await;
    assert_eq!(status, 409);
    assert_eq!(error_code(&body), "ALREADY_IN_MATCH");
    let (status, body) = app.call("POST", "/api/matches", None, Some(&alice)).await;
    assert_eq!(status, 409);
    assert_eq!(error_code(&body), "ALREADY_IN_MATCH");
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn another_users_match_returns_not_found() {
    let app = TestApp::new().await;
    let (_alice, _bob, started) = app.started().await;
    let carol = app.player("carol").await;

    let path = format!("/api/matches/{}", id(&started));
    let (status, body) = app.call("GET", &path, None, Some(&carol)).await;
    assert_eq!(status, 404);
    assert_eq!(error_code(&body), "NOT_FOUND");
    let (status, _) = app
        .submit(&carol, &started, 1, unplayed(&started), SHARED)
        .await;
    assert_eq!(status, 404);
    let missing = format!("/api/matches/{}", Uuid::new_v4());
    assert_eq!(app.call("GET", &missing, None, Some(&carol)).await.0, 404);
    let (status, body) = app
        .call("GET", "/api/matches/not-an-id", None, Some(&carol))
        .await;
    assert_eq!(status, 400);
    assert_eq!(body["error"]["field"], "id");
    let (status, _) = app
        .call("GET", "/api/matches/current", None, Some(&carol))
        .await;
    assert_eq!(status, 404);
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn the_creator_can_cancel_a_match_nobody_joined() {
    let app = TestApp::new().await;
    let alice = app.player("alice").await;
    let bob = app.player("bob").await;
    let created = app.create(&alice).await;
    let path = format!("/api/matches/{}/cancel", id(&created));
    let (status, cancelled) = app.call("POST", &path, None, Some(&alice)).await;
    assert_eq!(status, 200, "{cancelled}");
    assert_eq!(cancelled["status"], "ended");
    assert!(cancelled["winnerUserId"].is_null());

    let (status, _) = app.join(&bob, code(&created)).await;
    assert_eq!(status, 404);
    app.create(&alice).await;
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn match_routes_need_a_session() {
    let app = TestApp::new().await;
    for (method, path) in [
        ("POST", "/api/matches"),
        ("POST", "/api/matches/join"),
        ("GET", "/api/matches/current"),
    ] {
        let (status, _) = app.call(method, path, None, None).await;
        assert_eq!(status, 401, "{method} {path}");
    }
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn turns_alternate_and_both_players_see_the_same_state() {
    let app = TestApp::new().await;
    let (alice, bob, started) = app.started().await;

    let (status, first) = app
        .submit(&alice, &started, 1, unplayed(&started), SHARED)
        .await;
    assert_eq!(status, 200, "{first}");
    assert_eq!(first["accepted"], true);
    let after_alice = &first["state"];
    assert_eq!(after_alice["turnNumber"], 2);
    assert_eq!(whose_turn(after_alice), Some(bob.id.as_str()));

    let (status, second) = app
        .submit(&bob, after_alice, 2, unplayed(after_alice), SHARED)
        .await;
    assert_eq!(status, 200, "{second}");
    let after_bob = &second["state"];
    assert_eq!(after_bob["turnNumber"], 3);
    assert_eq!(whose_turn(after_bob), Some(alice.id.as_str()));
    assert_eq!(after_bob["links"].as_array().unwrap().len(), 2);
    assert_eq!(after_bob["creditUses"][0]["used"], 2);

    let alice_sees = app.read(&alice, after_bob).await;
    let bob_sees = app.read(&bob, after_bob).await;
    for field in [
        "version",
        "turnNumber",
        "turnEndsAt",
        "links",
        "players",
        "creditUses",
    ] {
        assert_eq!(alice_sees[field], bob_sees[field], "{field}");
        assert_eq!(alice_sees[field], after_bob[field], "{field}");
    }
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn the_wrong_player_gets_not_your_turn() {
    let app = TestApp::new().await;
    let (alice, bob, started) = app.started().await;
    let (status, body) = app
        .submit(&bob, &started, 1, unplayed(&started), SHARED)
        .await;
    assert_eq!(status, 409);
    assert_eq!(error_code(&body), "NOT_YOUR_TURN");
    let read = app.read(&alice, &started).await;
    assert_eq!(read["turnNumber"], 1);
    assert!(read["links"].as_array().unwrap().is_empty());
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn a_double_submit_gets_stale_turn() {
    let app = TestApp::new().await;
    let (alice, _bob, started) = app.started().await;
    let next = unplayed(&started);
    assert_eq!(app.submit(&alice, &started, 1, next, SHARED).await.0, 200);
    let (status, body) = app.submit(&alice, &started, 1, next, SHARED).await;
    assert_eq!(status, 409);
    assert_eq!(error_code(&body), "STALE_TURN");
    let read = app.read(&alice, &started).await;
    assert_eq!(read["links"].as_array().unwrap().len(), 1);
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn a_rejected_link_keeps_the_turn_and_costs_nothing() {
    let app = TestApp::new().await;
    let (alice, _bob, started) = app.started().await;
    let (status, result) = app.submit(&alice, &started, 1, song(6), LONER).await;
    assert_eq!(status, 200, "{result}");
    assert_eq!(result["accepted"], false);
    assert_eq!(result["rejection"]["code"], "CREDIT_NOT_ON_PREVIOUS_SONG");
    let state = &result["state"];
    assert_eq!(state["turnNumber"], 1);
    assert_eq!(whose_turn(state), Some(alice.id.as_str()));
    assert_eq!(lives(state), vec![3, 3]);
    assert_eq!(state["version"], started["version"]);
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn a_timeout_found_on_get_costs_one_life() {
    let app = TestApp::new().await;
    let (_alice, bob, started) = app.started().await;
    app.expire_turns(&started, 1).await;

    let read = app.read(&bob, &started).await;
    assert_eq!(lives(&read), vec![2, 3]);
    assert_eq!(read["turnNumber"], 2);
    assert_eq!(whose_turn(&read), Some(bob.id.as_str()));
    assert_eq!(
        read["version"].as_i64(),
        started["version"].as_i64().map(|v| v + 1)
    );

    let again = app.read(&bob, &started).await;
    assert_eq!(again["version"], read["version"]);
    assert_eq!(lives(&again), vec![2, 3]);
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn a_late_move_gets_stale_turn_and_the_timeout_still_counts() {
    let app = TestApp::new().await;
    let (alice, bob, started) = app.started().await;
    app.expire_turns(&started, 1).await;
    let (status, body) = app
        .submit(&alice, &started, 1, unplayed(&started), SHARED)
        .await;
    assert_eq!(status, 409);
    assert_eq!(error_code(&body), "STALE_TURN");
    let saved_turn: i32 = sqlx::query_scalar("SELECT turn_number FROM games WHERE id = $1")
        .bind(Uuid::parse_str(id(&started)).unwrap())
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(saved_turn, 2);
    let read = app.read(&bob, &started).await;
    assert_eq!(lives(&read), vec![2, 3]);
    assert_eq!(read["turnNumber"], 2);
    assert!(read["links"].as_array().unwrap().is_empty());
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn zero_lives_ends_the_match_once_and_later_moves_get_game_ended() {
    let app = TestApp::new().await;
    let (alice, bob, started) = app.started().await;
    app.expire_turns(&started, 5).await;

    let ended = app.read(&alice, &started).await;
    assert_eq!(ended["status"], "ended");
    assert_eq!(ended["winnerUserId"], bob.id.as_str());
    assert_eq!(lives(&ended), vec![0, 1]);
    assert!(ended["turnEndsAt"].is_null());
    assert_eq!(whose_turn(&ended), None);
    let seen_by_bob = app.read(&bob, &started).await;
    assert_eq!(seen_by_bob["version"], ended["version"]);
    assert_eq!(lives(&seen_by_bob), vec![0, 1]);
    assert_eq!(seen_by_bob["winnerUserId"], bob.id.as_str());
    assert_eq!(whose_turn(&seen_by_bob), None);

    for (player, turn) in [(&alice, 5), (&bob, 6)] {
        let (status, body) = app
            .submit(player, &started, turn, unplayed(&started), SHARED)
            .await;
        assert_eq!(status, 409);
        assert_eq!(error_code(&body), "GAME_ENDED");
    }
    let row: (String, Option<i32>, Option<Uuid>, bool) = sqlx::query_as(
        "SELECT status, accepted_links, winner_user_id, ended_at IS NOT NULL FROM games WHERE id = $1",
    )
    .bind(Uuid::parse_str(id(&started)).unwrap())
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(row.0, "ended");
    assert_eq!(row.1, Some(0));
    assert_eq!(row.2.map(|winner| winner.to_string()), Some(bob.id.clone()));
    assert!(row.3);
    let (status, _) = app
        .call("GET", "/api/matches/current", None, Some(&alice))
        .await;
    assert_eq!(status, 404);
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn two_polls_at_once_apply_a_timeout_once() {
    let app = TestApp::new().await;
    let (alice, bob, started) = app.started().await;
    app.expire_turns(&started, 1).await;
    let (first, second) = tokio::join!(app.read(&alice, &started), app.read(&bob, &started));
    assert_eq!(lives(&first), vec![2, 3]);
    assert_eq!(lives(&second), vec![2, 3]);
    assert_eq!(first["version"], second["version"]);
    assert_eq!(
        first["version"].as_i64(),
        started["version"].as_i64().map(|v| v + 1)
    );
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn a_queue_match_starts_with_both_players_and_no_invite_code() {
    let app = TestApp::new().await;
    let alice = app.player("alice").await;
    let bob = app.player("bob").await;
    let started = app
        .sessions()
        .start_matched(alice.uuid(), bob.uuid())
        .await
        .unwrap();

    let (status, current) = app
        .call("GET", "/api/matches/current", None, Some(&alice))
        .await;
    assert_eq!(status, 200, "{current}");
    assert_eq!(current["id"], started.id.to_string());
    assert_eq!(current["status"], "active");
    assert_eq!(current["turnNumber"], 1);
    assert!(current["inviteCode"].is_null());
    assert_eq!(lives(&current), vec![3, 3]);
    assert_eq!(whose_turn(&current), Some(alice.id.as_str()));
    let (status, bobs) = app
        .call("GET", "/api/matches/current", None, Some(&bob))
        .await;
    assert_eq!(status, 200);
    assert_eq!(bobs["id"], current["id"]);

    let (status, moved) = app
        .submit(&alice, &current, 1, unplayed(&current), SHARED)
        .await;
    assert_eq!(status, 200, "{moved}");
    assert_eq!(moved["accepted"], true);
    assert_eq!(whose_turn(&moved["state"]), Some(bob.id.as_str()));
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn a_failed_queue_start_leaves_both_players_queued() {
    let app = TestApp::new().await;
    let alice = app.player("alice").await;
    let bob = app.player("bob").await;
    app.create(&bob).await;
    app.queue(&[&alice, &bob]).await;

    let mut tx = app.pool.begin().await.unwrap();
    sqlx::query("DELETE FROM match_queue WHERE user_id = ANY($1)")
        .bind(vec![alice.uuid(), bob.uuid()])
        .execute(&mut *tx)
        .await
        .unwrap();
    let failed = app
        .sessions()
        .start_matched_with_tx(&mut tx, alice.uuid(), bob.uuid())
        .await;
    assert!(
        matches!(failed, Err(MatchError::AlreadyInMatch)),
        "{failed:?}"
    );
    drop(tx);

    let mut expected = vec![alice.uuid(), bob.uuid()];
    expected.sort();
    assert_eq!(app.queued().await, expected);
    assert_eq!(app.game_count().await, 1);
    let (status, _) = app
        .call("GET", "/api/matches/current", None, Some(&alice))
        .await;
    assert_eq!(status, 404);
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn a_queue_match_is_only_saved_when_the_caller_commits() {
    let app = TestApp::new().await;
    let alice = app.player("alice").await;
    let bob = app.player("bob").await;
    let sessions = app.sessions();

    let mut tx = app.pool.begin().await.unwrap();
    sessions
        .start_matched_with_tx(&mut tx, alice.uuid(), bob.uuid())
        .await
        .unwrap();
    let (status, _) = app
        .call("GET", "/api/matches/current", None, Some(&alice))
        .await;
    assert_eq!(status, 404);
    tx.rollback().await.unwrap();
    assert_eq!(app.game_count().await, 0);

    let mut tx = app.pool.begin().await.unwrap();
    let match_id = sessions
        .start_matched_with_tx(&mut tx, alice.uuid(), bob.uuid())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (status, current) = app
        .call("GET", "/api/matches/current", None, Some(&bob))
        .await;
    assert_eq!(status, 200);
    assert_eq!(current["id"], match_id.to_string());
    app.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn a_player_cannot_be_queue_matched_with_themselves() {
    let app = TestApp::new().await;
    let alice = app.player("alice").await;
    let result = app
        .sessions()
        .start_matched(alice.uuid(), alice.uuid())
        .await;
    assert!(
        matches!(result, Err(MatchError::AlreadyInMatch)),
        "{result:?}"
    );
    assert_eq!(app.game_count().await, 0);
    app.finish().await;
}
