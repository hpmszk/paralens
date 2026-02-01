//! API layer: read-only, stateless (Purpose §16–17).

mod handler;
mod middleware;
mod response;

pub use handler::router;
pub use response::BehaviorSummary;
