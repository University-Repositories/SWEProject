use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    middleware,
    routing::{get, patch},
};
use chrono::{DateTime, Utc};
use data_management::{GameRepo, UserRepo, UserRow};
use serde::Deserialize;

use crate::{
    api_types::{
        ApiError, ApiErrorCode, GameSummary, Profile, ProfileRecord, UpdateProfileRequest, User,
    },
    app::AppState,
    auth::{no_store, require_session},
    json::ApiJson,
};

pub fn router(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/me", patch(update))
        .route("/{username}", get(read))
        .route("/{username}/games", get(history))
        .route_layer(middleware::from_fn_with_state(state, require_session))
        .layer(middleware::from_fn(no_store))
}

fn not_found() -> ApiError {
    ApiError::new(ApiErrorCode::NotFound, "User not found", None)
}

async fn find(state: &AppState, username: &str) -> Result<UserRow, ApiError> {
    UserRepo::new(state.pool.clone())
        .find_by_username(username)
        .await
        .map_err(|_| ApiError::internal())?
        .ok_or_else(not_found)
}

async fn profile(state: &AppState, row: UserRow) -> Result<Profile, ApiError> {
    let record = GameRepo::new(state.pool.clone())
        .get_user_record(row.id)
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Profile {
        username: row.username,
        display_name: row.display_name,
        bio: row.bio,
        record: ProfileRecord {
            best_solo_chain: record.best_solo_chain,
            matches_won: record.matches_won,
            matches_lost: record.matches_lost,
        },
    })
}

async fn read(
    State(state): State<AppState>,
    Path(username): Path<String>,
) -> Result<Json<Profile>, ApiError> {
    Ok(Json(profile(&state, find(&state, &username).await?).await?))
}

async fn update(
    State(state): State<AppState>,
    Extension(user): Extension<User>,
    ApiJson(input): ApiJson<UpdateProfileRequest>,
) -> Result<Json<Profile>, ApiError> {
    let display_name = input.display_name.trim();
    if display_name.is_empty() || display_name.chars().count() > 30 {
        return Err(ApiError::validation(Some("displayName")));
    }
    if input.bio.chars().count() > 160 {
        return Err(ApiError::validation(Some("bio")));
    }
    // only the signed in acct can be changed
    let repo = UserRepo::new(state.pool.clone());
    let saved = repo
        .update_profile(user.id, Some(display_name), Some(&input.bio))
        .await
        .map_err(|_| ApiError::internal())?;
    if !saved {
        return Err(not_found());
    }
    let row = repo
        .find_by_id(user.id)
        .await
        .map_err(|_| ApiError::internal())?
        .ok_or_else(not_found)?;
    Ok(Json(profile(&state, row).await?))
}

#[derive(Deserialize)]
struct HistoryParams {
    limit: Option<String>,
    before: Option<String>,
}

async fn history(
    State(state): State<AppState>,
    Path(username): Path<String>,
    Query(params): Query<HistoryParams>,
) -> Result<Json<Vec<GameSummary>>, ApiError> {
    let limit = params
        .limit
        .as_deref()
        .unwrap_or("20")
        .parse::<i64>()
        .ok()
        .filter(|limit| (1..=50).contains(limit))
        .ok_or_else(|| ApiError::validation(Some("limit")))?;
    let before = params
        .before
        .map(|value| value.parse::<DateTime<Utc>>())
        .transpose()
        .map_err(|_| ApiError::validation(Some("before")))?;
    let user = find(&state, &username).await?;
    // use the existing db query for newest first paging
    let rows = GameRepo::new(state.pool)
        .list_user_games(user.id, limit, before)
        .await
        .map_err(|_| ApiError::internal())?;
    Ok(Json(
        rows.into_iter()
            .map(|row| GameSummary {
                id: row.id,
                mode: row.mode,
                accepted_links: row.accepted_links,
                opponent_username: row.opponent_username,
                won: row.won,
                ended_at: row.ended_at,
            })
            .collect(),
    ))
}
