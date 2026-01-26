use std::time::Duration;

/// Database connection pool configuration
/// 
/// # Example
/// ```no_run
/// use envio_rs::db::DbConfig;
/// use std::time::Duration;
/// 
/// let config = DbConfig::builder()
///     .url("postgresql://user:pass@localhost/db")
///     .max_connections(20)
///     .min_connections(5)
///     .build();
/// ```
#[derive(Debug, Clone)]
pub struct DbConfig {
    pub url: String,
    pub max_connections: u32,
    pub min_connections: u32,
    pub acquire_timeout: Duration,
    pub idle_timeout: Duration,
    pub max_lifetime: Duration,
}

impl DbConfig {
    /// Create a new builder for database configuration
    pub fn builder() -> DbConfigBuilder {
        DbConfigBuilder::new()
    }
}

impl Default for DbConfig {
    fn default() -> Self {
        Self {
            url: std::env::var("DATABASE_URL").unwrap_or_else(|_| {
                // Fallback to constructing from individual env vars
                let user = std::env::var("DB_USER").unwrap_or_else(|_| "postgres".to_string());
                let password = std::env::var("DB_PASSWORD").unwrap_or_else(|_| "postgres".to_string());
                let host = std::env::var("DB_HOST").unwrap_or_else(|_| "localhost".to_string());
                let port = std::env::var("DB_PORT").unwrap_or_else(|_| "5432".to_string());
                let db_name = std::env::var("DB_NAME").unwrap_or_else(|_| "envio_rs".to_string());
                format!("postgresql://{}:{}@{}:{}/{}", user, password, host, port, db_name)
            }),
            max_connections: std::env::var("DB_MAX_CONNECTIONS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(10),
            min_connections: std::env::var("DB_MIN_CONNECTIONS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(2),
            acquire_timeout: Duration::from_secs(30),
            idle_timeout: Duration::from_secs(600),
            max_lifetime: Duration::from_secs(1800),
        }
    }
}

/// Builder for `DbConfig`
pub struct DbConfigBuilder {
    url: Option<String>,
    max_connections: Option<u32>,
    min_connections: Option<u32>,
    acquire_timeout: Option<Duration>,
    idle_timeout: Option<Duration>,
    max_lifetime: Option<Duration>,
}

impl DbConfigBuilder {
    pub fn new() -> Self {
        Self {
            url: None,
            max_connections: None,
            min_connections: None,
            acquire_timeout: None,
            idle_timeout: None,
            max_lifetime: None,
        }
    }

    pub fn url(mut self, url: impl Into<String>) -> Self {
        self.url = Some(url.into());
        self
    }

    pub fn max_connections(mut self, max: u32) -> Self {
        self.max_connections = Some(max);
        self
    }

    pub fn min_connections(mut self, min: u32) -> Self {
        self.min_connections = Some(min);
        self
    }

    pub fn acquire_timeout(mut self, timeout: Duration) -> Self {
        self.acquire_timeout = Some(timeout);
        self
    }

    pub fn idle_timeout(mut self, timeout: Duration) -> Self {
        self.idle_timeout = Some(timeout);
        self
    }

    pub fn max_lifetime(mut self, lifetime: Duration) -> Self {
        self.max_lifetime = Some(lifetime);
        self
    }

    pub fn build(self) -> DbConfig {
        let default = DbConfig::default();
        DbConfig {
            url: self.url.unwrap_or(default.url),
            max_connections: self.max_connections.unwrap_or(default.max_connections),
            min_connections: self.min_connections.unwrap_or(default.min_connections),
            acquire_timeout: self.acquire_timeout.unwrap_or(default.acquire_timeout),
            idle_timeout: self.idle_timeout.unwrap_or(default.idle_timeout),
            max_lifetime: self.max_lifetime.unwrap_or(default.max_lifetime),
        }
    }
}

impl Default for DbConfigBuilder {
    fn default() -> Self {
        Self::new()
    }
}
