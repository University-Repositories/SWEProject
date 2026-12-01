use std::collections::HashSet;
use std::fmt;
use std::time::Duration;

use chrono::{DateTime, Utc};
use data_management::{
    CatalogRepo, GameRepo, GameRow, MatchDetails, MatchRepo, MoveRow, RepoError, UserRepo,
};
use game_engine::{
    CreditId, EndReason, Match, MatchOutcome, MatchSnapshot, MoveAttempt, MoveRejection, PlayerId,
    STARTING_LIVES, SubmitRejection, Turn,
};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::history::{HistoryError, SavedLink, Songs, engine_song};
use super::{CreditUseView, LinkView, NewMove, PgSongCatalog};
use crate::api_types::RecordingSummary;

const INVITE_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const INVITE_LENGTH: usize = 6;
const INVITE_TRIES: usize = 5;
const SAVE_TRIES: usize = 2;

#[derive(Debug)]
pub enum MatchError {
    NotFound,
    MatchFull,
    AlreadyInMatch,
    NotYourTurn,
    StaleTurn,
    MatchEnded,
    UnknownRecording,
    NoPlayableSongs,
    BrokenHistory,
    Repo(RepoError),
}

impl fmt::Display for MatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message: &str = match self {
            MatchError::NotFound => "match not found",
            MatchError::MatchFull => "that match already has two players",
            MatchError::AlreadyInMatch => "you are already in a match",
            MatchError::NotYourTurn => "it is not your turn",
            MatchError::StaleTurn => "that turn has already ended",
            MatchError::MatchEnded => "the match has ended",
            MatchError::UnknownRecording => "that recording is not in the catalog",
            MatchError::NoPlayableSongs => "the catalog has no playable songs",
            MatchError::BrokenHistory => "the saved match no longer follows the rules",
            MatchError::Repo(err) => return write!(f, "storage error: {err}"),
        };
        f.write_str(message)
    }
}

impl std::error::Error for MatchError {}

impl From<RepoError> for MatchError {
    fn from(err: RepoError) -> Self {
        MatchError::Repo(err)
    }
}

impl From<HistoryError> for MatchError {
    fn from(err: HistoryError) -> Self {
        match err {
            HistoryError::Broken => MatchError::BrokenHistory,
            HistoryError::Repo(err) => MatchError::Repo(err),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchStatus {
    Waiting,
    Active,
    Ended,
}

#[derive(Debug, Clone)]
pub struct MatchPlayerView {
    pub user_id: Uuid,
    pub username: String,
    pub lives: u8,
    pub is_turn: bool,
}

#[derive(Debug, Clone)]
pub struct MatchView {
    pub id: Uuid,
    pub status: MatchStatus,
    pub invite_code: Option<String>,
    pub players: Vec<MatchPlayerView>,
    pub turn_number: u32,
    pub turn_ends_at: Option<DateTime<Utc>>,
    pub server_time: DateTime<Utc>,
    pub opening: RecordingSummary,
    pub links: Vec<LinkView>,
    pub credit_uses: Vec<CreditUseView>,
    pub winner_user_id: Option<Uuid>,
    pub version: i32,
}

#[derive(Debug, Clone)]
pub struct MatchMoveOutcome {
    pub rejection: Option<MoveRejection>,
    pub state: MatchView,
}

impl MatchMoveOutcome {
    pub fn accepted(&self) -> bool {
        self.rejection.is_none()
    }
}

pub struct MatchSessions {
    pool: PgPool,
    catalog: PgSongCatalog,
    turn_length: Duration,
}

impl MatchSessions {
    pub fn new(pool: PgPool, turn_length: Duration) -> Self {
        MatchSessions {
            catalog: PgSongCatalog::new(pool.clone()),
            pool,
            turn_length,
        }
    }
    pub async fn create(&self, user_id: Uuid) -> Result<MatchView, MatchError> {
        let game = self.create_waiting(user_id).await?;
        self.get_state(user_id, game.id).await
    }
    pub async fn join(&self, user_id: Uuid, invite_code: &str) -> Result<MatchView, MatchError> {
        let code = normalize_invite_code(invite_code).ok_or(MatchError::NotFound)?;
        let game = self
            .matches()
            .find_by_invite_code(&code)
            .await?
            .ok_or(MatchError::NotFound)?;

        self.start(&game, user_id).await?;
        self.get_state(user_id, game.id).await
    }
    pub async fn start_matched(
        &self,
        player_one: Uuid,
        player_two: Uuid,
    ) -> Result<MatchView, MatchError> {
        let mut tx = self.pool.begin().await.map_err(RepoError::from_sqlx)?;
        let match_id = self
            .start_matched_with_tx(&mut tx, player_one, player_two)
            .await?;
        tx.commit().await.map_err(RepoError::from_sqlx)?;
        self.get_state(player_one, match_id).await
    }
    /// Starts the match inside the caller's transaction so it commits or rolls back
    /// together with the queue rows. Nothing is visible until that commit, so only the id
    /// comes back and the caller reads the state afterwards.
    pub async fn start_matched_with_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        player_one: Uuid,
        player_two: Uuid,
    ) -> Result<Uuid, MatchError> {
        if player_one == player_two {
            return Err(MatchError::AlreadyInMatch);
        }
        for player in [player_one, player_two] {
            let current =
                MatchRepo::find_user_waiting_or_active_match_with_executor(&mut **tx, player)
                    .await?;
            if current.is_some() {
                return Err(MatchError::AlreadyInMatch);
            }
        }
        let opening = CatalogRepo::random_playable_recording_with_executor(&mut **tx)
            .await?
            .ok_or(MatchError::NoPlayableSongs)?;

        let game = GameRepo::create_match_with_tx(tx, player_one, player_two, opening).await?;
        let deadline = time_from_ms(now_ms() + self.turn_ms());
        let started = MatchRepo::save_match_with_executor(
            &mut **tx,
            game.id,
            game.version,
            "active",
            Some(player_one),
            1,
            Some(deadline),
            None,
            None,
        )
        .await?;
        if !started {
            return Err(MatchError::MatchFull);
        }
        Ok(game.id)
    }
    pub async fn current(&self, user_id: Uuid) -> Result<MatchView, MatchError> {
        let game = self
            .matches()
            .find_user_waiting_or_active_match(user_id)
            .await?
            .ok_or(MatchError::NotFound)?;
        self.get_state(user_id, game.id).await
    }
    pub async fn cancel(&self, user_id: Uuid, match_id: Uuid) -> Result<MatchView, MatchError> {
        let details = self.load(user_id, match_id).await?;
        let game = &details.game;
        if game.status != "waiting" {
            return Err(MatchError::MatchFull);
        }

        let cancelled = self
            .matches()
            .save_match(
                game.id,
                game.version,
                "ended",
                game.turn_user_id,
                game.turn_number,
                None,
                Some(0),
                None,
            )
            .await?;
        if !cancelled {
            return Err(MatchError::MatchFull);
        }
        self.get_state(user_id, match_id).await
    }
    pub async fn get_state(&self, user_id: Uuid, match_id: Uuid) -> Result<MatchView, MatchError> {
        let mut tries = 0;
        loop {
            tries += 1;
            let now = now_ms();
            let mut details = self.load(user_id, match_id).await?;
            let mut songs = Songs::new(&self.catalog);
            let mut live = self.rebuild(&details, &mut songs).await?;

            if let Some(live) = live.as_mut() {
                let before = live.snapshot();
                live.settle(now);
                let changed = live.snapshot() != before;
                if changed && !self.save(&mut details, live, None).await? && tries < SAVE_TRIES {
                    continue;
                }
            }
            return self
                .view(user_id, &details, live.as_ref(), now, &mut songs)
                .await;
        }
    }
    pub async fn submit_move(
        &self,
        user_id: Uuid,
        match_id: Uuid,
        turn_number: u32,
        recording_id: Uuid,
        credit_id: Uuid,
    ) -> Result<MatchMoveOutcome, MatchError> {
        let mut tries = 0;
        loop {
            tries += 1;
            let now = now_ms();
            let mut details = self.load(user_id, match_id).await?;
            let mut songs = Songs::new(&self.catalog);
            let Some(mut live) = self.rebuild(&details, &mut songs).await? else {
                return Err(MatchError::NotYourTurn);
            };
            let next = songs
                .find(recording_id)
                .await?
                .ok_or(MatchError::UnknownRecording)?;

            let before = live.snapshot();
            let attempt = MoveAttempt {
                song: engine_song(&next),
                selected_credit: CreditId(credit_id),
            };
            let result = live.submit(PlayerId(user_id), turn_number, attempt, now);
            let played = result.is_ok().then_some(NewMove {
                game_id: match_id,
                user_id,
                turn_number: turn_number as i32,
                recording_id,
                credit_id,
            });
            let changed = played.is_some() || live.snapshot() != before;
            if changed && !self.save(&mut details, &live, played).await? {
                if tries < SAVE_TRIES {
                    continue;
                }
                if result.is_ok() {
                    return Err(MatchError::StaleTurn);
                }
            }

            let rejection = match result {
                Ok(_) => None,
                Err(SubmitRejection::MatchOver) => return Err(MatchError::MatchEnded),
                Err(SubmitRejection::NotYourTurn) => return Err(MatchError::NotYourTurn),
                Err(SubmitRejection::StaleTurn) => return Err(MatchError::StaleTurn),
                Err(SubmitRejection::Chain(reason)) => Some(reason),
            };
            let state = self
                .view(user_id, &details, Some(&live), now, &mut songs)
                .await?;
            return Ok(MatchMoveOutcome { rejection, state });
        }
    }
    fn matches(&self) -> MatchRepo {
        MatchRepo::new(self.pool.clone())
    }
    fn turn_ms(&self) -> u64 {
        self.turn_length.as_millis() as u64
    }
    async fn create_waiting(&self, user_id: Uuid) -> Result<GameRow, MatchError> {
        let matches = self.matches();
        if matches
            .find_user_waiting_or_active_match(user_id)
            .await?
            .is_some()
        {
            return Err(MatchError::AlreadyInMatch);
        }
        let opening = CatalogRepo::new(self.pool.clone())
            .random_playable_recording()
            .await?
            .ok_or(MatchError::NoPlayableSongs)?;

        for _ in 0..INVITE_TRIES {
            match matches
                .create_waiting_match(user_id, opening, &new_invite_code())
                .await
            {
                Ok(game) => return Ok(game),
                Err(RepoError::Conflict(_)) => continue,
                Err(err) => return Err(err.into()),
            }
        }
        Err(MatchError::Repo(RepoError::Conflict(
            "no unused invite code found".into(),
        )))
    }
    async fn start(&self, game: &GameRow, user_id: Uuid) -> Result<(), MatchError> {
        let matches = self.matches();
        let details = matches
            .load_match(game.id)
            .await?
            .ok_or(MatchError::NotFound)?;
        if details
            .players
            .iter()
            .any(|player| player.user_id == user_id)
        {
            return Err(MatchError::AlreadyInMatch);
        }
        match details.game.status.as_str() {
            "waiting" => {}
            "active" => return Err(MatchError::MatchFull),
            _ => return Err(MatchError::NotFound),
        }
        if matches
            .find_user_waiting_or_active_match(user_id)
            .await?
            .is_some()
        {
            return Err(MatchError::AlreadyInMatch);
        }

        let creator = details.game.turn_user_id.ok_or(MatchError::BrokenHistory)?;
        let deadline = time_from_ms(now_ms() + self.turn_ms());
        let mut tx = self.pool.begin().await.map_err(RepoError::from_sqlx)?;
        if !MatchRepo::add_second_player_with_tx(&mut tx, game.id, user_id).await? {
            return Err(MatchError::MatchFull);
        }
        // add_second_player already bumped the version once.
        let started = MatchRepo::save_match_with_executor(
            &mut *tx,
            game.id,
            details.game.version + 1,
            "active",
            Some(creator),
            1,
            Some(deadline),
            None,
            None,
        )
        .await?;
        if !started {
            return Err(MatchError::MatchFull);
        }
        tx.commit().await.map_err(RepoError::from_sqlx)?;
        Ok(())
    }
    async fn load(&self, user_id: Uuid, match_id: Uuid) -> Result<MatchDetails, MatchError> {
        match self.matches().load_match(match_id).await? {
            Some(details)
                if details.game.mode == "live"
                    && details
                        .players
                        .iter()
                        .any(|player| player.user_id == user_id) =>
            {
                Ok(details)
            }
            _ => Err(MatchError::NotFound),
        }
    }
    async fn rebuild(
        &self,
        details: &MatchDetails,
        songs: &mut Songs<'_, PgSongCatalog>,
    ) -> Result<Option<Match>, MatchError> {
        let game = &details.game;
        let [first, second] = details.players.as_slice() else {
            return Ok(None);
        };
        if game.status == "waiting" {
            return Ok(None);
        }

        let turn_user = game.turn_user_id.ok_or(MatchError::BrokenHistory)?;
        let other = if turn_user == first.user_id {
            second.user_id
        } else if turn_user == second.user_id {
            first.user_id
        } else {
            return Err(MatchError::BrokenHistory);
        };
        // The creator plays the odd turns, so the turn number says who created the match.
        let (player_one, player_two) = if game.turn_number % 2 == 1 {
            (turn_user, other)
        } else {
            (other, turn_user)
        };

        let ended = game.status == "ended";
        let outcome = match game.winner_user_id {
            Some(winner) if ended => {
                let loser = if winner == player_one {
                    player_two
                } else {
                    player_one
                };
                Some(MatchOutcome {
                    winner: PlayerId(winner),
                    loser: PlayerId(loser),
                    reason: EndReason::OutOfLives,
                })
            }
            None if ended => return Err(MatchError::BrokenHistory),
            _ => None,
        };
        let deadline = match game.turn_deadline {
            Some(deadline) => ms_of(deadline),
            None if ended => 0,
            None => return Err(MatchError::BrokenHistory),
        };
        let [missed_one, missed_two] = missed_turns(game.turn_number, &details.moves, ended);
        let chain = songs
            .replay(game.opening_recording_id, &saved_links(&details.moves))
            .await?;

        Ok(Some(Match::from_snapshot(MatchSnapshot {
            chain,
            player_one: PlayerId(player_one),
            player_two: PlayerId(player_two),
            lives_one: STARTING_LIVES.saturating_sub(missed_one),
            lives_two: STARTING_LIVES.saturating_sub(missed_two),
            active_turn: if turn_user == player_one {
                Turn::PlayerOne
            } else {
                Turn::PlayerTwo
            },
            turn_number: game.turn_number.max(1) as u32,
            turn_length_ms: self.turn_ms(),
            turn_deadline_ms: deadline,
            outcome,
        })))
    }
    async fn save(
        &self,
        details: &mut MatchDetails,
        live: &Match,
        played: Option<NewMove>,
    ) -> Result<bool, MatchError> {
        let game = &details.game;
        let over = live.is_over();
        let mut tx = self.pool.begin().await.map_err(RepoError::from_sqlx)?;
        let mut saved_move = None;
        if let Some(played) = played {
            let saved = GameRepo::add_move_with_executor(
                &mut *tx,
                game.id,
                played.user_id,
                played.turn_number,
                played.recording_id,
                played.credit_id,
            )
            .await;
            match saved {
                Ok(row) => saved_move = Some(row),
                Err(RepoError::Conflict(_)) => return Ok(false),
                Err(err) => return Err(err.into()),
            }
        }

        let accepted = details.moves.len() as i32 + i32::from(saved_move.is_some());
        let saved = MatchRepo::save_match_with_executor(
            &mut *tx,
            game.id,
            game.version,
            if over { "ended" } else { "active" },
            Some(live.active_player().0),
            live.turn_number() as i32,
            Some(time_from_ms(live.turn_deadline_ms())),
            over.then_some(accepted),
            live.winner().map(|winner| winner.0),
        )
        .await?;
        if !saved {
            return Ok(false);
        }
        tx.commit().await.map_err(RepoError::from_sqlx)?;

        details.game.version += 1;
        details.moves.extend(saved_move);
        Ok(true)
    }
    async fn view(
        &self,
        viewer: Uuid,
        details: &MatchDetails,
        live: Option<&Match>,
        now: u64,
        songs: &mut Songs<'_, PgSongCatalog>,
    ) -> Result<MatchView, MatchError> {
        let game = &details.game;
        let chain = songs
            .chain_view(game.opening_recording_id, &saved_links(&details.moves))
            .await?;
        let users = UserRepo::new(self.pool.clone());

        let mut players = Vec::with_capacity(2);
        let (status, turn_number, turn_ends_at, winner_user_id) = match live {
            Some(live) => {
                let over = live.is_over();
                let snapshot = live.snapshot();
                for player in [snapshot.player_one, snapshot.player_two] {
                    players.push(MatchPlayerView {
                        user_id: player.0,
                        username: username(&users, player.0).await?,
                        lives: live.lives(player).unwrap_or(0),
                        is_turn: !over && live.active_player() == player,
                    });
                }
                let status = if over {
                    MatchStatus::Ended
                } else {
                    MatchStatus::Active
                };
                let turn_ends_at = (!over).then(|| time_from_ms(live.turn_deadline_ms()));
                (
                    status,
                    live.turn_number(),
                    turn_ends_at,
                    live.winner().map(|winner| winner.0),
                )
            }
            None => {
                for player in &details.players {
                    players.push(MatchPlayerView {
                        user_id: player.user_id,
                        username: username(&users, player.user_id).await?,
                        lives: STARTING_LIVES,
                        is_turn: false,
                    });
                }
                let status = if game.status == "waiting" {
                    MatchStatus::Waiting
                } else {
                    MatchStatus::Ended
                };
                (status, 0, None, None)
            }
        };
        let invite_code = if status == MatchStatus::Waiting && game.turn_user_id == Some(viewer) {
            game.invite_code.clone()
        } else {
            None
        };

        Ok(MatchView {
            id: game.id,
            status,
            invite_code,
            players,
            turn_number,
            turn_ends_at,
            server_time: time_from_ms(now),
            opening: chain.opening,
            links: chain.links,
            credit_uses: chain.credit_uses,
            winner_user_id,
            version: game.version,
        })
    }
}

async fn username(users: &UserRepo, user_id: Uuid) -> Result<String, MatchError> {
    users
        .find_by_id(user_id)
        .await?
        .map(|user| user.username)
        .ok_or(MatchError::BrokenHistory)
}

// Lives are worked out from the turn history: every finished turn with no saved move
// ran out of time, and turns alternate starting with the creator.
fn missed_turns(turn_number: i32, moves: &[MoveRow], ended: bool) -> [u8; 2] {
    let played: HashSet<i32> = moves.iter().map(|saved| saved.turn_number).collect();
    let last = if ended { turn_number } else { turn_number - 1 };
    let mut missed = [0u8; 2];
    for turn in 1..=last {
        if !played.contains(&turn) {
            let player = ((turn - 1) % 2) as usize;
            missed[player] = missed[player].saturating_add(1);
        }
    }
    missed
}

fn saved_links(moves: &[MoveRow]) -> Vec<SavedLink> {
    moves
        .iter()
        .map(|saved| SavedLink {
            recording_id: saved.recording_id,
            credit_id: saved.credit_id,
        })
        .collect()
}

fn new_invite_code() -> String {
    Uuid::new_v4().as_bytes()[..INVITE_LENGTH]
        .iter()
        .map(|byte| INVITE_ALPHABET[(byte % 32) as usize] as char)
        .collect()
}

fn normalize_invite_code(code: &str) -> Option<String> {
    let code = code.trim().to_ascii_uppercase();
    let valid = code.len() == INVITE_LENGTH && code.bytes().all(|b| INVITE_ALPHABET.contains(&b));
    valid.then_some(code)
}

fn now_ms() -> u64 {
    ms_of(Utc::now())
}

fn ms_of(time: DateTime<Utc>) -> u64 {
    time.timestamp_millis().max(0) as u64
}

fn time_from_ms(ms: u64) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(ms as i64).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moves_on(turns: &[i32]) -> Vec<MoveRow> {
        turns
            .iter()
            .map(|&turn_number| MoveRow {
                id: Uuid::new_v4(),
                game_id: Uuid::nil(),
                user_id: Uuid::nil(),
                turn_number,
                recording_id: Uuid::nil(),
                credit_id: Uuid::nil(),
                created_at: Utc::now(),
            })
            .collect()
    }

    #[test]
    fn invite_codes_use_six_unambiguous_characters() {
        for _ in 0..200 {
            let code = new_invite_code();

            assert_eq!(code.len(), 6);
            assert!(!code.contains(['0', 'O', '1', 'I']));
            assert_eq!(normalize_invite_code(&code), Some(code.clone()));
        }
    }

    #[test]
    fn typed_codes_are_trimmed_and_uppercased_and_bad_ones_refused() {
        assert_eq!(
            normalize_invite_code(" ab2cd3 "),
            Some("AB2CD3".to_string())
        );
        for bad in ["", "ABC", "ABCDEFG", "ABCD0E", "ABCDIE", "AB CD3"] {
            assert_eq!(normalize_invite_code(bad), None, "{bad}");
        }
    }

    #[test]
    fn turns_without_a_move_cost_the_player_whose_turn_it_was() {
        assert_eq!(missed_turns(4, &moves_on(&[1, 3]), false), [0, 1]);
        assert_eq!(missed_turns(4, &moves_on(&[]), false), [2, 1]);
        assert_eq!(missed_turns(1, &moves_on(&[]), false), [0, 0]);
    }

    #[test]
    fn the_turn_that_ended_a_match_counts_as_missed() {
        assert_eq!(missed_turns(5, &moves_on(&[]), true), [3, 2]);
    }
}
