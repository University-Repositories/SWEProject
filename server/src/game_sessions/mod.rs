mod history;
mod matches;
mod store;
#[cfg(test)]
mod tests;

pub use matches::{
    MatchError, MatchMoveOutcome, MatchPlayerView, MatchSessions, MatchStatus, MatchView,
};
pub use store::{
    GameMode, GameRecord, GameStatus, GameStore, MoveRecord, NewMove, PgGameStore, PgSongCatalog,
    SongCatalog, SongInfo,
};

use std::fmt;

use chrono::{DateTime, Utc};
use data_management::RepoError;
use game_engine::{CreditId, MoveAttempt, MoveRejection};
use sqlx::PgPool;
use uuid::Uuid;

use crate::api_types::{Credit, RecordingSummary};
use history::{HistoryError, SavedLink, Songs, engine_song};

#[derive(Debug)]
pub enum GameError {
    NotFound,
    GameEnded,
    NoPlayableSongs,
    UnknownRecording,
    TurnTaken,
    /// The saved moves no longer replay through the engine.
    BrokenHistory,
    Repo(RepoError),
}

impl fmt::Display for GameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message: &str = match self {
            GameError::NotFound => "game not found",
            GameError::GameEnded => "the game has ended",
            GameError::UnknownRecording => "that recording is not in the catalog",
            GameError::NoPlayableSongs => "the catalog has no playable songs",
            GameError::TurnTaken => "another move was saved for this turn first",
            GameError::BrokenHistory => "the saved moves no longer follow the rules",
            GameError::Repo(err) => return write!(f, "storage error: {err}"),
        };
        f.write_str(message)
    }
}

impl std::error::Error for GameError {}

impl From<RepoError> for GameError {
    fn from(err: RepoError) -> Self {
        GameError::Repo(err)
    }
}

impl From<HistoryError> for GameError {
    fn from(err: HistoryError) -> Self {
        match err {
            HistoryError::Broken => GameError::BrokenHistory,
            HistoryError::Repo(err) => GameError::Repo(err),
        }
    }
}

#[derive(Debug, Clone)]
pub struct GameView {
    pub id: Uuid,
    pub status: GameStatus,
    pub opening: RecordingSummary,
    pub links: Vec<LinkView>,
    pub credit_uses: Vec<CreditUseView>,
    pub accepted_links: u32,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
pub struct LinkView {
    pub position: u32,
    pub recording: RecordingSummary,
    pub credit: Credit,
    pub uses_after: u8,
}

#[derive(Debug, Clone)]
pub struct CreditUseView {
    pub credit: Credit,
    pub used: u8,
    pub remaining: u8,
}

#[derive(Debug, Clone)]
pub struct MoveOutcome {
    pub rejection: Option<MoveRejection>,
    pub game: GameView,
}

impl MoveOutcome {
    pub fn accepted(&self) -> bool {
        self.rejection.is_none()
    }
}

#[derive(Clone)]
pub struct GameSessions<S, C> {
    store: S,
    catalog: C,
}

pub type PgGameSessions = GameSessions<PgGameStore, PgSongCatalog>;

impl PgGameSessions {
    pub fn from_pool(pool: PgPool) -> Self {
        GameSessions::new(PgGameStore::new(pool.clone()), PgSongCatalog::new(pool))
    }
}

impl<S: GameStore, C: SongCatalog> GameSessions<S, C> {
    pub fn new(store: S, catalog: C) -> Self {
        GameSessions { store, catalog }
    }
    pub async fn start_solo(
        &self,
        user_id: Uuid,
        opening: Option<Uuid>,
    ) -> Result<GameView, GameError> {
        let opening_id = match opening {
            Some(id) => id,
            None => self
                .store
                .random_playable_recording()
                .await?
                .ok_or(GameError::NoPlayableSongs)?,
        };
        let mut songs = Songs::new(&self.catalog);
        match songs.find(opening_id).await? {
            Some(song) if !song.credits.is_empty() => {}
            _ => return Err(GameError::UnknownRecording),
        }

        let game = self.store.create_solo(user_id, opening_id).await?;
        game_view(&game, &[], &mut songs).await
    }
    pub async fn get_state(&self, user_id: Uuid, game_id: Uuid) -> Result<GameView, GameError> {
        let game = self.load_game(user_id, game_id).await?;
        let moves = self.store.list_moves(game_id).await?;
        game_view(&game, &moves, &mut Songs::new(&self.catalog)).await
    }
    pub async fn submit_move(
        &self,
        user_id: Uuid,
        game_id: Uuid,
        recording_id: Uuid,
        credit_id: Uuid,
    ) -> Result<MoveOutcome, GameError> {
        let game = self.load_game(user_id, game_id).await?;
        if game.status == GameStatus::Ended {
            return Err(GameError::GameEnded);
        }
        let mut moves = self.store.list_moves(game_id).await?;
        let mut songs = Songs::new(&self.catalog);
        let next = songs
            .find(recording_id)
            .await?
            .ok_or(GameError::UnknownRecording)?;

        let mut chain = songs
            .replay(game.opening_recording_id, &saved_links(&moves))
            .await?;
        let attempt = MoveAttempt {
            song: engine_song(&next),
            selected_credit: CreditId(credit_id),
        };
        if let Err(rejection) = chain.apply(attempt) {
            let game = game_view(&game, &moves, &mut songs).await?;
            return Ok(MoveOutcome {
                rejection: Some(rejection),
                game,
            });
        }

        let turn_number = moves.last().map_or(1, |last| last.turn_number + 1);
        let saved = self
            .store
            .add_move(NewMove {
                game_id,
                user_id,
                turn_number,
                recording_id,
                credit_id,
            })
            .await;
        match saved {
            Ok(true) => {}
            Ok(false) => return Err(GameError::GameEnded),
            Err(RepoError::Conflict(_)) => return Err(GameError::TurnTaken),
            Err(err) => return Err(err.into()),
        }

        moves.push(MoveRecord {
            turn_number,
            user_id,
            recording_id,
            credit_id,
        });
        let game = game_view(&game, &moves, &mut songs).await?;
        Ok(MoveOutcome {
            rejection: None,
            game,
        })
    }
    pub async fn end(&self, user_id: Uuid, game_id: Uuid) -> Result<GameView, GameError> {
        let game = self.load_game(user_id, game_id).await?;
        if game.status == GameStatus::Ended {
            return Err(GameError::GameEnded);
        }
        if !self.store.end(game_id).await? {
            return Err(GameError::GameEnded);
        }

        let ended = self.store.get(game_id).await?.ok_or(GameError::NotFound)?;
        let moves = self.store.list_moves(game_id).await?;
        game_view(&ended, &moves, &mut Songs::new(&self.catalog)).await
    }
    async fn load_game(&self, user_id: Uuid, game_id: Uuid) -> Result<GameRecord, GameError> {
        match self.store.get(game_id).await? {
            Some(game) if game.mode == GameMode::Solo && game.player_ids.contains(&user_id) => {
                Ok(game)
            }
            _ => Err(GameError::NotFound),
        }
    }
}

async fn game_view<C: SongCatalog>(
    game: &GameRecord,
    moves: &[MoveRecord],
    songs: &mut Songs<'_, C>,
) -> Result<GameView, GameError> {
    let chain = songs
        .chain_view(game.opening_recording_id, &saved_links(moves))
        .await?;
    let accepted_links = match game.status {
        GameStatus::Ended => game
            .accepted_links
            .map_or(chain.links.len() as u32, |count| count as u32),
        GameStatus::Active => chain.links.len() as u32,
    };

    Ok(GameView {
        id: game.id,
        status: game.status,
        opening: chain.opening,
        links: chain.links,
        credit_uses: chain.credit_uses,
        accepted_links,
        started_at: game.started_at,
        ended_at: game.ended_at,
    })
}

fn saved_links(moves: &[MoveRecord]) -> Vec<SavedLink> {
    moves
        .iter()
        .map(|saved| SavedLink {
            recording_id: saved.recording_id,
            credit_id: saved.credit_id,
        })
        .collect()
}
