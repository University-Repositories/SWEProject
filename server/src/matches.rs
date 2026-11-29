use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::StatusCode,
    middleware,
    routing::{get, post},
};
use uuid::Uuid;

use crate::{
    api_types::{
        ApiError, ApiErrorCode, ChainLink, CreditUse, JoinMatchRequest, MatchMoveResult,
        MatchPlayer, MatchState, MatchStatus, MoveRejectionDetail, SubmitMatchMoveRequest, User,
    },
    app::AppState,
    auth::require_session,
    game_sessions::{self, MatchError, MatchSessions, MatchView},
    json::ApiJson,
};

pub fn router(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/", post(create))
        .route("/join", post(join))
        .route("/current", get(current))
        .route("/{id}", get(read))
        .route("/{id}/moves", post(submit))
        .route("/{id}/cancel", post(cancel))
        .route_layer(middleware::from_fn_with_state(state, require_session))
}

fn sessions(state: &AppState) -> MatchSessions {
    MatchSessions::new(state.pool.clone(), state.config.turn_length)
}

fn match_id(id: &str) -> Result<Uuid, ApiError> {
    id.parse().map_err(|_| ApiError::validation(Some("id")))
}

async fn create(
    State(state): State<AppState>,
    Extension(user): Extension<User>,
) -> Result<(StatusCode, Json<MatchState>), ApiError> {
    let created = sessions(&state).create(user.id).await?;
    Ok((StatusCode::CREATED, Json(match_state(created))))
}

async fn join(
    State(state): State<AppState>,
    Extension(user): Extension<User>,
    ApiJson(input): ApiJson<JoinMatchRequest>,
) -> Result<Json<MatchState>, ApiError> {
    let joined = sessions(&state).join(user.id, &input.invite_code).await?;
    Ok(Json(match_state(joined)))
}

async fn current(
    State(state): State<AppState>,
    Extension(user): Extension<User>,
) -> Result<Json<MatchState>, ApiError> {
    let found = sessions(&state).current(user.id).await?;
    Ok(Json(match_state(found)))
}

async fn read(
    State(state): State<AppState>,
    Extension(user): Extension<User>,
    Path(id): Path<String>,
) -> Result<Json<MatchState>, ApiError> {
    let found = sessions(&state).get_state(user.id, match_id(&id)?).await?;
    Ok(Json(match_state(found)))
}

async fn submit(
    State(state): State<AppState>,
    Extension(user): Extension<User>,
    Path(id): Path<String>,
    ApiJson(input): ApiJson<SubmitMatchMoveRequest>,
) -> Result<Json<MatchMoveResult>, ApiError> {
    let outcome = sessions(&state)
        .submit_move(
            user.id,
            match_id(&id)?,
            input.turn_number,
            input.recording_id,
            input.credit_id,
        )
        .await?;
    Ok(Json(MatchMoveResult {
        accepted: outcome.accepted(),
        rejection: outcome.rejection.map(|why| MoveRejectionDetail {
            code: why.into(),
            message: why.to_string(),
        }),
        state: match_state(outcome.state),
    }))
}

async fn cancel(
    State(state): State<AppState>,
    Extension(user): Extension<User>,
    Path(id): Path<String>,
) -> Result<Json<MatchState>, ApiError> {
    let cancelled = sessions(&state).cancel(user.id, match_id(&id)?).await?;
    Ok(Json(match_state(cancelled)))
}

impl From<MatchError> for ApiError {
    fn from(error: MatchError) -> Self {
        let (code, field) = match error {
            MatchError::NotFound => (ApiErrorCode::NotFound, None),
            MatchError::MatchFull => (ApiErrorCode::MatchFull, None),
            MatchError::AlreadyInMatch => (ApiErrorCode::AlreadyInMatch, None),
            MatchError::NotYourTurn => (ApiErrorCode::NotYourTurn, None),
            MatchError::StaleTurn => (ApiErrorCode::StaleTurn, Some("turnNumber")),
            MatchError::MatchEnded => (ApiErrorCode::GameEnded, None),
            MatchError::UnknownRecording => (ApiErrorCode::ValidationFailed, Some("recordingId")),
            MatchError::NoPlayableSongs | MatchError::BrokenHistory | MatchError::Repo(_) => {
                return Self::internal();
            }
        };
        Self::new(code, &error.to_string(), field)
    }
}

fn match_state(view: MatchView) -> MatchState {
    MatchState {
        id: view.id,
        status: match view.status {
            game_sessions::MatchStatus::Waiting => MatchStatus::Waiting,
            game_sessions::MatchStatus::Active => MatchStatus::Active,
            game_sessions::MatchStatus::Ended => MatchStatus::Ended,
        },
        invite_code: view.invite_code,
        players: view
            .players
            .into_iter()
            .map(|player| MatchPlayer {
                user_id: player.user_id,
                username: player.username,
                lives: player.lives,
                is_turn: player.is_turn,
            })
            .collect(),
        turn_number: view.turn_number,
        turn_ends_at: view.turn_ends_at,
        server_time: view.server_time,
        opening: view.opening,
        links: view
            .links
            .into_iter()
            .map(|link| ChainLink {
                position: link.position,
                recording: link.recording,
                credit: link.credit,
                uses_after: link.uses_after,
            })
            .collect(),
        credit_uses: view
            .credit_uses
            .into_iter()
            .map(|credit| CreditUse {
                credit: credit.credit,
                used: credit.used,
                remaining: credit.remaining,
            })
            .collect(),
        winner_user_id: view.winner_user_id,
        version: view.version,
    }
}
