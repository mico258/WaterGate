mod health;

use axum::Router;
use tower_http::trace::TraceLayer;

pub fn router() -> Router {
    Router::new()
        .merge(health::router())
        .layer(TraceLayer::new_for_http())
}
