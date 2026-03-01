pub mod cdp;
pub mod error;

pub use error::OrbitError;
pub type Result<T> = std::result::Result<T, OrbitError>;
