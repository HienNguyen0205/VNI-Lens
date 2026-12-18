//! Domain types, errors and the data-provider contract shared by every crate.

pub mod error;
pub mod models;
pub mod provider;

pub use error::{CoreError, ErrorCode};
pub use models::*;
pub use provider::{MarketDataProvider, Priority};
