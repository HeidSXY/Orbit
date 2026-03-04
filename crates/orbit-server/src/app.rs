use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::Response,
};
use tower_http::cors::{AllowOrigin, Any, CorsLayer};

use crate::state::AppState;

pub fn create_router(state: Arc<AppState>) -> Router {
    // M3 fix: restrict CORS to localhost origins only
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|origin, _| {
            let o = origin.as_bytes();
            o.starts_with(b"http://localhost")
                || o.starts_with(b"http://127.0.0.1")
                || o.starts_with(b"http://0.0.0.0")
                || o.starts_with(b"http://192.168.")
                || o.starts_with(b"http://10.")
        }))
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        // API routes — protected by auth middleware (S1 fix)
        .nest(
            "/api",
            crate::api::routes().layer(middleware::from_fn_with_state(
                state.clone(),
                auth_middleware,
            )),
        )
        // WebSocket endpoint (has its own auth via query param)
        .route("/ws", axum::routing::get(crate::ws::ws_handler))
        // Static files (embedded frontend, no auth needed)
        .fallback(crate::embed::static_handler)
        .layer(cors)
        .with_state(state)
}

/// S1 fix: Auth middleware for all API endpoints
async fn auth_middleware(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Result<Response, (StatusCode, axum::Json<serde_json::Value>)> {
    // Allow health check without auth
    if request.uri().path() == "/api/health" {
        return Ok(next.run(request).await);
    }

    // Block /api/eval unless --unsafe-eval flag is set
    if request.uri().path() == "/api/eval" && !state.eval_enabled {
        return Err((
            StatusCode::FORBIDDEN,
            axum::Json(serde_json::json!({
                "ok": false,
                "error": "eval endpoint is disabled. Start server with --unsafe-eval to enable."
            })),
        ));
    }

    // Check Authorization header
    let authorized = request
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .map(|v| {
            v.strip_prefix("Bearer ")
                .unwrap_or(v)
                == state.auth_token
        })
        .unwrap_or(false);

    // Also check query param ?token= as fallback for simple GET requests
    let authorized = authorized
        || request
            .uri()
            .query()
            .unwrap_or("")
            .split('&')
            .any(|p| {
                p.strip_prefix("token=")
                    .map(|t| t == state.auth_token)
                    .unwrap_or(false)
            });

    if !authorized {
        return Err((
            StatusCode::UNAUTHORIZED,
            axum::Json(serde_json::json!({
                "ok": false,
                "error": "unauthorized"
            })),
        ));
    }

    Ok(next.run(request).await)
}
