use crate::{
    api_types::{
        ApiError, ApiErrorCode, ChainLink, CreditUse, GameState, GameStatus, MoveRejectionDetail,
        MoveResult, StartGameRequest, SubmitMoveRequest, User,
    },
    app::AppState,
    auth::require_session,
    game_sessions::{GameError, GameStatus as StoredStatus, GameView, PgGameSessions},
    json::ApiJson,
};
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::StatusCode,
    middleware,
    routing::{get, post},
};
use uuid::Uuid;

pub fn router(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/", post(start))
        .route("/{id}", get(read))
        .route("/{id}/moves", post(submit))
        .route("/{id}/end", post(end))
        .route_layer(middleware::from_fn_with_state(state, require_session))
}

pub(crate) fn request_id(id: &str) -> Result<Uuid, ApiError> {
    id.parse().map_err(|_| ApiError::validation(Some("id")))
}

fn sessions(state: AppState) -> PgGameSessions {
    // i want the routes to use the shared db store
    PgGameSessions::from_pool(state.pool)
}

async fn start(
    State(state): State<AppState>,
    Extension(user): Extension<User>,
    ApiJson(input): ApiJson<StartGameRequest>,
) -> Result<(StatusCode, Json<GameState>), ApiError> {
    let game = sessions(state)
        .start_solo(user.id, input.opening_recording_id)
        .await?;
    Ok((StatusCode::CREATED, Json(game.into())))
}

async fn read(
    State(state): State<AppState>,
    Extension(user): Extension<User>,
    Path(id): Path<String>,
) -> Result<Json<GameState>, ApiError> {
    let game = sessions(state).get_state(user.id, request_id(&id)?).await?;
    Ok(Json(game.into()))
}

async fn submit(
    State(state): State<AppState>,
    Extension(user): Extension<User>,
    Path(id): Path<String>,
    ApiJson(input): ApiJson<SubmitMoveRequest>,
) -> Result<Json<MoveResult>, ApiError> {
    let outcome = sessions(state)
        .submit_move(
            user.id,
            request_id(&id)?,
            input.recording_id,
            input.credit_id,
        )
        .await?;
    Ok(Json(MoveResult {
        accepted: outcome.accepted(),
        rejection: outcome.rejection.map(|why| MoveRejectionDetail {
            code: why.into(),
            message: why.to_string(),
        }),
        game: outcome.game.into(),
    }))
}

async fn end(
    State(state): State<AppState>,
    Extension(user): Extension<User>,
    Path(id): Path<String>,
) -> Result<Json<GameState>, ApiError> {
    let game = sessions(state).end(user.id, request_id(&id)?).await?;
    Ok(Json(game.into()))
}

impl From<GameError> for ApiError {
    fn from(error: GameError) -> Self {
        let code = match error {
            GameError::NotFound => ApiErrorCode::NotFound,
            GameError::GameEnded => ApiErrorCode::GameEnded,
            GameError::TurnTaken => ApiErrorCode::TurnTaken,
            GameError::UnknownRecording | GameError::NoPlayableSongs => {
                ApiErrorCode::ValidationFailed
            }
            GameError::BrokenHistory | GameError::Repo(_) => return Self::internal(),
        };
        Self::new(code, &error.to_string(), None)
    }
}

impl From<GameView> for GameState {
    fn from(game: GameView) -> Self {
        Self {
            id: game.id,
            status: match game.status {
                StoredStatus::Active => GameStatus::Active,
                StoredStatus::Ended => GameStatus::Ended,
            },
            opening: game.opening,
            links: game
                .links
                .into_iter()
                .map(|link| ChainLink {
                    position: link.position,
                    recording: link.recording,
                    credit: link.credit,
                    uses_after: link.uses_after,
                })
                .collect(),
            credit_uses: game
                .credit_uses
                .into_iter()
                .map(|credit| CreditUse {
                    credit: credit.credit,
                    used: credit.used,
                    remaining: credit.remaining,
                })
                .collect(),
            accepted_links: game.accepted_links,
            started_at: game.started_at,
            ended_at: game.ended_at,
        }
    }
}
