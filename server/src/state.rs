use object_store::ObjectStore;
use sqlx::PgPool;
use std::sync::Arc;

use crate::config::Config;
use crate::gateway::hub::Hub;
use crate::ratelimit::RateLimiter;

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub hub: Arc<Hub>,
    pub store: Arc<dyn ObjectStore>,
    pub cfg: Arc<Config>,
    pub http: reqwest::Client,
    pub limiter: Arc<RateLimiter>,
    pub voice: Arc<crate::voice::Voice>,
}
