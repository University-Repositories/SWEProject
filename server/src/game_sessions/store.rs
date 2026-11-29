use std::future::Future;

use chrono::{DateTime, Utc};
use data_management::{CatalogRepo, GameRepo, GameRow, MoveRow, RecordingCredit, RepoError};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::api_types::{Credit, CreditKind, CreditRole, RecordingSummary};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameMode {
    Solo,
    Live,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameStatus {
    Active,
    Ended,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameRecord {
    pub id: Uuid,
    pub mode: GameMode,
    pub status: GameStatus,
    pub player_ids: Vec<Uuid>,
    pub opening_recording_id: Uuid,
    pub accepted_links: Option<i32>,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveRecord {
    pub turn_number: i32,
    pub user_id: Uuid,
    pub recording_id: Uuid,
    pub credit_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMove {
    pub game_id: Uuid,
    pub user_id: Uuid,
    pub turn_number: i32,
    pub recording_id: Uuid,
    pub credit_id: Uuid,
}

pub trait GameStore: Send + Sync {
    fn create_solo(
        &self,
        user_id: Uuid,
        opening_recording_id: Uuid,
    ) -> impl Future<Output = Result<GameRecord, RepoError>> + Send;
    fn get(
        &self,
        game_id: Uuid,
    ) -> impl Future<Output = Result<Option<GameRecord>, RepoError>> + Send;
    fn list_moves(
        &self,
        game_id: Uuid,
    ) -> impl Future<Output = Result<Vec<MoveRecord>, RepoError>> + Send;
    fn add_move(&self, new_move: NewMove) -> impl Future<Output = Result<bool, RepoError>> + Send;
    fn end(&self, game_id: Uuid) -> impl Future<Output = Result<bool, RepoError>> + Send;
    fn random_playable_recording(
        &self,
    ) -> impl Future<Output = Result<Option<Uuid>, RepoError>> + Send;
}

#[derive(Debug, Clone)]
pub struct PgGameStore {
    games: GameRepo,
    catalog: CatalogRepo,
}

impl PgGameStore {
    pub fn new(pool: PgPool) -> Self {
        PgGameStore {
            games: GameRepo::new(pool.clone()),
            catalog: CatalogRepo::new(pool),
        }
    }
}

impl GameStore for PgGameStore {
    async fn create_solo(
        &self,
        user_id: Uuid,
        opening_recording_id: Uuid,
    ) -> Result<GameRecord, RepoError> {
        let row = self
            .games
            .create_solo(user_id, opening_recording_id)
            .await?;
        Ok(game_record(row, vec![user_id]))
    }
    async fn get(&self, game_id: Uuid) -> Result<Option<GameRecord>, RepoError> {
        let Some(row) = self.games.get(game_id).await? else {
            return Ok(None);
        };
        let players = self.games.get_players(game_id).await?;
        let player_ids = players.into_iter().map(|player| player.user_id).collect();
        Ok(Some(game_record(row, player_ids)))
    }
    async fn list_moves(&self, game_id: Uuid) -> Result<Vec<MoveRecord>, RepoError> {
        let rows = self.games.list_moves(game_id).await?;
        Ok(rows.into_iter().map(move_record).collect())
    }
    async fn add_move(&self, new_move: NewMove) -> Result<bool, RepoError> {
        let mut tx = self
            .games
            .pool()
            .begin()
            .await
            .map_err(RepoError::from_sqlx)?;
        if !lock_active_game(&mut tx, new_move.game_id).await? {
            return Ok(false);
        }

        GameRepo::add_move_with_executor(
            &mut *tx,
            new_move.game_id,
            new_move.user_id,
            new_move.turn_number,
            new_move.recording_id,
            new_move.credit_id,
        )
        .await?;
        tx.commit().await.map_err(RepoError::from_sqlx)?;
        Ok(true)
    }
    async fn end(&self, game_id: Uuid) -> Result<bool, RepoError> {
        let mut tx = self
            .games
            .pool()
            .begin()
            .await
            .map_err(RepoError::from_sqlx)?;
        if !lock_active_game(&mut tx, game_id).await? {
            return Ok(false);
        }

        let saved = GameRepo::list_moves_with_executor(&mut *tx, game_id).await?;
        let ended =
            GameRepo::end_with_executor(&mut *tx, game_id, saved.len() as i32, None).await?;
        tx.commit().await.map_err(RepoError::from_sqlx)?;
        Ok(ended)
    }
    async fn random_playable_recording(&self) -> Result<Option<Uuid>, RepoError> {
        self.catalog.random_playable_recording().await
    }
}

async fn lock_active_game(
    tx: &mut Transaction<'_, Postgres>,
    game_id: Uuid,
) -> Result<bool, RepoError> {
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM games WHERE id = $1 FOR UPDATE")
            .bind(game_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(RepoError::from_sqlx)?;
    Ok(status.as_deref() == Some("active"))
}

fn game_record(row: GameRow, player_ids: Vec<Uuid>) -> GameRecord {
    let mode = if row.mode == "solo" {
        GameMode::Solo
    } else {
        GameMode::Live
    };
    let status = if row.status == "ended" {
        GameStatus::Ended
    } else {
        GameStatus::Active
    };
    GameRecord {
        id: row.id,
        mode,
        status,
        player_ids,
        opening_recording_id: row.opening_recording_id,
        accepted_links: row.accepted_links,
        started_at: row.started_at,
        ended_at: row.ended_at,
    }
}

fn move_record(row: MoveRow) -> MoveRecord {
    MoveRecord {
        turn_number: row.turn_number,
        user_id: row.user_id,
        recording_id: row.recording_id,
        credit_id: row.credit_id,
    }
}

#[derive(Debug, Clone)]
pub struct SongInfo {
    pub summary: RecordingSummary,
    pub credits: Vec<Credit>,
}

pub trait SongCatalog: Send + Sync {
    fn song(
        &self,
        recording_id: Uuid,
    ) -> impl Future<Output = Result<Option<SongInfo>, RepoError>> + Send;
}

#[derive(Debug, Clone)]
pub struct PgSongCatalog {
    repo: CatalogRepo,
}

impl PgSongCatalog {
    pub fn new(pool: PgPool) -> Self {
        PgSongCatalog {
            repo: CatalogRepo::new(pool),
        }
    }
}

impl SongCatalog for PgSongCatalog {
    async fn song(&self, recording_id: Uuid) -> Result<Option<SongInfo>, RepoError> {
        let row = self.repo.get_recording(recording_id).await?;
        Ok(row.map(|row| SongInfo {
            summary: RecordingSummary {
                id: row.id,
                title: row.title,
                artist_name: row.artist_name,
                year: row.year,
                release_id: row.release_id,
            },
            credits: row.credits.into_iter().map(credit_from_row).collect(),
        }))
    }
}

fn credit_from_row(row: RecordingCredit) -> Credit {
    let kind = match row.kind.to_lowercase().as_str() {
        "label" => CreditKind::Label,
        "album" | "release" => CreditKind::Album,
        _ => CreditKind::Person,
    };
    let role = match row.role.to_lowercase().as_str() {
        "feature" | "featured_artist" => CreditRole::Feature,
        "producer" => CreditRole::Producer,
        "writer" | "songwriter" => CreditRole::Writer,
        "label" => CreditRole::Label,
        "album" => CreditRole::Album,
        _ => CreditRole::Artist,
    };
    Credit {
        credit_id: row.credit_id,
        name: row.name,
        kind,
        role,
    }
}
