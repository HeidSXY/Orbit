pub mod connection;
pub mod targets;

pub use connection::CdpConnection;
pub use targets::{discover_targets, TargetInfo};
