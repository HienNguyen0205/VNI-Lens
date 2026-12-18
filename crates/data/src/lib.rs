//! Data layer: sidecar HTTP client, shared rate limiter, TTL cache with request
//! coalescing, retry/backoff and the local SQLite store.

pub mod cache;
pub mod rate_limit;
pub mod resilient;
pub mod sidecar;
pub mod store;

pub use cache::{Coalescer, TtlCache};
pub use rate_limit::{RateLimitConfig, RateLimiter};
pub use resilient::{CacheTtl, ResilientProvider, RetryConfig};
pub use sidecar::SidecarClient;
pub use store::{AnalysisRecord, Store, UsageRecord, UsageSummary, WatchlistItem};
