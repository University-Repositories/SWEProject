use data_management::{GameRepo, RepoError, UserRepo};
use game_engine::MoveRejection;
use server::game_sessions::{
    GameError, GameMode, GameStatus, GameStore, NewMove, PgGameSessions, PgGameStore,
};
use sqlx::{PgPool, postgres::PgPoolOptions};
use uuid::Uuid;

struct TestDb {
    pool: PgPool,
    admin: PgPool,
    schema: String,
}

impl TestDb {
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
        let schema = format!("game_test_{}", Uuid::new_v4().simple());
        sqlx::query(&format!("CREATE SCHEMA {schema}"))
            .execute(&admin)
            .await
            .unwrap();
        let search_path = format!("SET search_path TO {schema}, public");
        let pool = PgPoolOptions::new()
            .max_connections(3)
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
        TestDb {
            pool,
            admin,
            schema,
        }
    }
    fn service(&self) -> PgGameSessions {
        PgGameSessions::from_pool(self.pool.clone())
    }
    async fn moves(&self, game_id: Uuid) -> usize {
        GameRepo::new(self.pool.clone())
            .list_moves(game_id)
            .await
            .unwrap()
            .len()
    }
    async fn user(&self, name: &str) -> Uuid {
        UserRepo::new(self.pool.clone())
            .create(name, "not-a-real-hash")
            .await
            .unwrap()
            .id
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

// Test catalog. Songs 1 to 5 all share one producer, so 1 -> 2 -> 3 -> 4 uses it
// three times and 5 would be its fourth use. Song 6 shares nothing with the others.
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

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn starts_a_saved_game_with_a_random_playable_song() {
    let db = TestDb::new().await;
    let player = db.user("starter").await;
    let game = db.service().start_solo(player, None).await.unwrap();
    assert!((1..=5).map(song).any(|id| id == game.opening.id));
    assert_eq!(game.status, GameStatus::Active);
    assert!(game.links.is_empty());

    let state = db.service().get_state(player, game.id).await.unwrap();
    assert_eq!(state.opening.id, game.opening.id);
    assert_eq!(state.started_at, game.started_at);
    db.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn an_accepted_move_is_saved() {
    let db = TestDb::new().await;
    let player = db.user("mover").await;
    let game = db
        .service()
        .start_solo(player, Some(song(1)))
        .await
        .unwrap();
    let outcome = db
        .service()
        .submit_move(player, game.id, song(2), SHARED)
        .await
        .unwrap();
    assert!(outcome.accepted());

    let state = db.service().get_state(player, game.id).await.unwrap();
    assert_eq!(state.links.len(), 1);
    assert_eq!(state.links[0].recording.id, song(2));
    assert_eq!(state.links[0].credit.credit_id, SHARED);
    assert_eq!(state.credit_uses[0].used, 1);
    assert_eq!(state.credit_uses[0].remaining, 2);
    let saved = GameRepo::new(db.pool.clone())
        .list_moves(game.id)
        .await
        .unwrap();
    assert_eq!(saved[0].turn_number, 1);
    assert_eq!(saved[0].user_id, player);
    db.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn a_rejected_move_leaves_saved_moves_and_counts_unchanged() {
    let db = TestDb::new().await;
    let player = db.user("rejected").await;
    let game = db
        .service()
        .start_solo(player, Some(song(1)))
        .await
        .unwrap();
    db.service()
        .submit_move(player, game.id, song(2), SHARED)
        .await
        .unwrap();

    let outcome = db
        .service()
        .submit_move(player, game.id, song(6), LONER)
        .await
        .unwrap();
    assert_eq!(
        outcome.rejection,
        Some(MoveRejection::CreditNotOnPreviousSong)
    );
    assert_eq!(db.moves(game.id).await, 1);
    let state = db.service().get_state(player, game.id).await.unwrap();
    assert_eq!(state.links.len(), 1);
    assert_eq!(state.credit_uses[0].used, 1);
    assert_eq!(state.credit_uses[0].remaining, 2);
    db.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn the_fourth_use_of_a_credit_is_rejected() {
    let db = TestDb::new().await;
    let player = db.user("fourth").await;
    let game = db
        .service()
        .start_solo(player, Some(song(1)))
        .await
        .unwrap();
    for next in 2..=4 {
        let outcome = db
            .service()
            .submit_move(player, game.id, song(next), SHARED)
            .await
            .unwrap();
        assert!(outcome.accepted());
    }

    let fourth = db
        .service()
        .submit_move(player, game.id, song(5), SHARED)
        .await
        .unwrap();
    assert_eq!(fourth.rejection, Some(MoveRejection::CreditExhausted));
    assert_eq!(db.moves(game.id).await, 3);
    db.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn moves_after_end_are_rejected_and_the_result_does_not_change() {
    let db = TestDb::new().await;
    let player = db.user("ender").await;
    let game = db
        .service()
        .start_solo(player, Some(song(1)))
        .await
        .unwrap();
    for next in 2..=3 {
        db.service()
            .submit_move(player, game.id, song(next), SHARED)
            .await
            .unwrap();
    }

    let ended = db.service().end(player, game.id).await.unwrap();
    assert_eq!(ended.status, GameStatus::Ended);
    assert_eq!(ended.accepted_links, 2);
    let saved = GameRepo::new(db.pool.clone())
        .get(game.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ended.ended_at, saved.ended_at);

    let late_move = db
        .service()
        .submit_move(player, game.id, song(4), SHARED)
        .await;
    assert!(matches!(late_move, Err(GameError::GameEnded)));
    let second_end = db.service().end(player, game.id).await;
    assert!(matches!(second_end, Err(GameError::GameEnded)));

    let after = GameRepo::new(db.pool.clone())
        .get(game.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after, saved);
    assert_eq!(db.moves(game.id).await, 2);
    db.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn other_players_cannot_see_or_change_a_game() {
    let db = TestDb::new().await;
    let player = db.user("owner").await;
    let other = db.user("stranger").await;
    let game = db
        .service()
        .start_solo(player, Some(song(1)))
        .await
        .unwrap();

    let read = db.service().get_state(other, game.id).await;
    assert!(matches!(read, Err(GameError::NotFound)));
    let moved = db
        .service()
        .submit_move(other, game.id, song(2), SHARED)
        .await;
    assert!(matches!(moved, Err(GameError::NotFound)));
    let ended = db.service().end(other, game.id).await;
    assert!(matches!(ended, Err(GameError::NotFound)));
    assert_eq!(db.moves(game.id).await, 0);
    db.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn the_store_reads_back_games_and_refuses_a_second_save_for_a_turn() {
    let db = TestDb::new().await;
    let player = db.user("store").await;
    let store = PgGameStore::new(db.pool.clone());
    let game = store.create_solo(player, song(1)).await.unwrap();
    assert_eq!(game.mode, GameMode::Solo);
    assert_eq!(game.player_ids, vec![player]);
    assert_eq!(store.get(game.id).await.unwrap(), Some(game.clone()));

    let first = NewMove {
        game_id: game.id,
        user_id: player,
        turn_number: 1,
        recording_id: song(2),
        credit_id: SHARED,
    };
    assert!(store.add_move(first.clone()).await.unwrap());
    let again = store.add_move(first).await;
    assert!(matches!(again, Err(RepoError::Conflict(_))));
    assert_eq!(store.list_moves(game.id).await.unwrap().len(), 1);
    db.finish().await;
}

#[tokio::test]
#[ignore = "requires ACCOUNT_TEST_DATABASE_URL"]
async fn the_store_saves_no_move_on_an_ended_game_and_counts_moves_when_ending() {
    let db = TestDb::new().await;
    let player = db.user("closer").await;
    let store = PgGameStore::new(db.pool.clone());
    let game = store.create_solo(player, song(1)).await.unwrap();
    for (turn, next) in [(1, 2), (2, 3)] {
        let saved = store
            .add_move(NewMove {
                game_id: game.id,
                user_id: player,
                turn_number: turn,
                recording_id: song(next),
                credit_id: SHARED,
            })
            .await
            .unwrap();
        assert!(saved);
    }

    assert!(store.end(game.id).await.unwrap());
    let ended = store.get(game.id).await.unwrap().unwrap();
    assert_eq!(ended.status, GameStatus::Ended);
    assert_eq!(ended.accepted_links, Some(2));
    assert!(ended.ended_at.is_some());
    assert!(!store.end(game.id).await.unwrap());

    let late = store
        .add_move(NewMove {
            game_id: game.id,
            user_id: player,
            turn_number: 3,
            recording_id: song(4),
            credit_id: SHARED,
        })
        .await
        .unwrap();
    assert!(!late);
    assert_eq!(store.list_moves(game.id).await.unwrap().len(), 2);
    db.finish().await;
}
