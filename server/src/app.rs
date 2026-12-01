use crate::{
    api_types::{ApiError, ApiErrorCode},
    config::Config,
};
use axum::{
    Json, Router,
    http::{HeaderValue, Response, header},
    routing::get,
};
use serde::Serialize;
use sqlx::PgPool;
use std::path::Path;
use tower_http::{
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeader,
};

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: Config,
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
}

async fn health() -> Json<Health> {
    // process check only no db query
    Json(Health { status: "ok" })
}

async fn not_found() -> ApiError {
    ApiError::new(ApiErrorCode::NotFound, "Route not found", None)
}

pub fn router(state: AppState) -> Router {
    // i want auth routes grouped beside the health check
    let api = Router::new()
        .route("/health", get(health))
        .nest("/users", crate::profiles::router(state.clone()))
        .nest("/auth", crate::auth::router(state.clone()))
        .nest("/catalog", crate::catalog::router(state.clone()))
        .nest("/matches", crate::matches::router(state.clone()))
        .nest("/games", crate::games::router(state.clone()))
        .nest("/reports", crate::reports::router(state.clone()))
        .nest(
            "/moderation/reports",
            crate::reports::moderation_router(state.clone()),
        )
        // unknown api paths stay json even when the frontend fallback is on
        .fallback(not_found);
    let app = Router::new().nest("/api", api);
    let app = match &state.config.static_dir {
        Some(dir) => with_frontend(app, dir),
        None => app.fallback(not_found),
    };
    app.with_state(state)
}

// serves the vite build so the site and the api share one origin and one cookie
fn with_frontend(app: Router<AppState>, dir: &Path) -> Router<AppState> {
    // file names in assets change on every build, so browsers can keep them.
    // the docker build adds .gz copies, which go out to browsers that accept gzip
    let assets = SetResponseHeader::overriding(
        SetResponseHeader::overriding(
            ServeDir::new(dir.join("assets")).precompressed_gzip(),
            header::VARY,
            HeaderValue::from_static("accept-encoding"),
        ),
        header::CACHE_CONTROL,
        keep_when_found,
    );
    // any other path gets index.html so react router can open /solo/... on refresh
    let pages = SetResponseHeader::overriding(
        ServeDir::new(dir).fallback(ServeFile::new(dir.join("index.html"))),
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-cache"),
    );
    app.nest_service("/assets", assets).fallback_service(pages)
}

// a missing bundle must not be cached for a year, or a browser that asks mid deploy stays broken
fn keep_when_found<B>(response: &Response<B>) -> Option<HeaderValue> {
    response
        .status()
        .is_success()
        .then(|| HeaderValue::from_static("public, max-age=31536000, immutable"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use http_body_util::BodyExt;
    use sqlx::postgres::PgPoolOptions;
    use tower::ServiceExt;

    fn app() -> Router {
        app_serving(None)
    }

    fn app_serving(static_dir: Option<&Path>) -> Router {
        let config = Config::from_lookup(|key| match key {
            "DATABASE_URL" => Some("postgres://localhost/beat4beat".into()),
            "SESSION_TTL_SECONDS" => Some("604800".into()),
            "COOKIE_SECURE" => Some("false".into()),
            "STATIC_DIR" => static_dir.map(|dir| dir.to_string_lossy().into_owned()),
            _ => None,
        })
        .unwrap();
        // lazy pool keeps tests independent of db
        let pool = PgPoolOptions::new()
            .connect_lazy(&config.database_url)
            .unwrap();
        router(AppState { pool, config })
    }

    async fn get(app: Router, uri: &str) -> (StatusCode, Option<String>, String) {
        let response = app
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let cache = response
            .headers()
            .get(header::CACHE_CONTROL)
            .map(|value| value.to_str().unwrap().to_owned());
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, cache, String::from_utf8_lossy(&bytes).into_owned())
    }

    #[tokio::test]
    async fn serves_health_without_account_features() {
        let response = app()
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
            serde_json::json!({"status":"ok"})
        );
    }

    #[tokio::test]
    async fn returns_shared_not_found_error() {
        let response = app()
            .oneshot(
                Request::builder()
                    .uri("/api/missing")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        assert!(value["error"].get("field").unwrap().is_null());
    }

    #[tokio::test]
    async fn only_serves_the_api_without_a_frontend_folder() {
        let (status, _, body) = get(app(), "/solo/123").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("NOT_FOUND"));
    }

    #[tokio::test]
    async fn serves_the_built_frontend_beside_the_api() {
        let dir = std::env::temp_dir().join(format!("b4b-frontend-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("index.html"), "<div id=\"root\"></div>").unwrap();
        std::fs::write(dir.join("assets/index-abc123.js"), "console.log(1)").unwrap();
        let app = app_serving(Some(&dir));

        for page in ["/", "/solo/123", "/profile/someone"] {
            let (status, cache, body) = get(app.clone(), page).await;
            assert_eq!(status, StatusCode::OK, "{page}");
            assert_eq!(cache.as_deref(), Some("no-cache"), "{page}");
            assert!(body.contains("root"), "{page}");
        }

        let (status, cache, body) = get(app.clone(), "/assets/index-abc123.js").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            cache.as_deref(),
            Some("public, max-age=31536000, immutable")
        );
        assert_eq!(body, "console.log(1)");

        // a stale bundle name must not come back as the html page or stay cached
        let (status, cache, body) = get(app.clone(), "/assets/index-old.js").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(cache, None);
        assert!(!body.contains("root"));

        std::fs::write(dir.join("assets/index-abc123.js.gz"), "zipped").unwrap();
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/assets/index-abc123.js")
                    .header(header::ACCEPT_ENCODING, "gzip")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_ENCODING], "gzip");
        assert_eq!(response.headers()[header::VARY], "accept-encoding");

        let (status, _, body) = get(app.clone(), "/api/missing").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let value: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value["error"]["code"], "NOT_FOUND");

        let (status, _, body) = get(app, "/api/health").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, r#"{"status":"ok"}"#);

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
