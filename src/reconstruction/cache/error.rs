use thiserror::Error;

#[derive(Debug, Error)]
pub enum CacheError {
    #[error("single-flight loader failed")]
    Loader,
}
