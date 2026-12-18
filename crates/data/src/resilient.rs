//! Decorator around any [`MarketDataProvider`] adding the app-wide rate limiter,
//! per-type TTL cache, single-flight coalescing, retry with backoff and stale fallback.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use vni_copilot_core::{
    CoreError, Envelope, Financials, ForeignFlow, Health, MarketBreadth, MarketDataProvider,
    MarketOverview, NewsItem, OhlcvSeries, OrderBook, Priority, Quote, SectorPerf, SymbolInfo,
};

use crate::cache::{AnyValue, Coalescer, TtlCache};
use crate::rate_limit::RateLimiter;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryConfig {
    pub max_attempts: u32,
    pub base_delay: Duration,
    pub max_delay: Duration,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            base_delay: Duration::from_millis(400),
            max_delay: Duration::from_secs(8),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheTtl {
    pub quotes: Duration,
    pub ohlcv: Duration,
    pub order_book: Duration,
    pub financials: Duration,
    pub news: Duration,
    pub breadth: Duration,
    pub foreign_flow: Duration,
    pub sectors: Duration,
    pub overview: Duration,
    pub symbols: Duration,
}

impl Default for CacheTtl {
    fn default() -> Self {
        Self {
            quotes: Duration::from_secs(3),
            ohlcv: Duration::from_secs(60),
            order_book: Duration::from_secs(2),
            financials: Duration::from_secs(6 * 3600),
            news: Duration::from_secs(10 * 60),
            breadth: Duration::from_secs(15),
            foreign_flow: Duration::from_secs(60),
            sectors: Duration::from_secs(60),
            overview: Duration::from_secs(15),
            symbols: Duration::from_secs(24 * 3600),
        }
    }
}

pub struct ResilientProvider<P: MarketDataProvider> {
    inner: Arc<P>,
    limiter: RateLimiter,
    retry: RetryConfig,
    ttl: CacheTtl,
    cache: TtlCache,
    coalescer: Coalescer,
}

impl<P: MarketDataProvider + 'static> ResilientProvider<P> {
    pub fn new(inner: P, limiter: RateLimiter, retry: RetryConfig, ttl: CacheTtl) -> Self {
        Self {
            inner: Arc::new(inner),
            limiter,
            retry,
            ttl,
            cache: TtlCache::new(),
            coalescer: Coalescer::new(),
        }
    }

    pub fn inner(&self) -> &Arc<P> {
        &self.inner
    }

    pub fn limiter(&self) -> &RateLimiter {
        &self.limiter
    }

    pub fn clear_cache(&self) {
        self.cache.clear();
    }

    /// Fetch through cache + coalescing + rate limit + retry (+ stale fallback).
    async fn cached<T, F, Fut>(
        &self,
        key: String,
        ttl: Duration,
        priority: Priority,
        load: F,
    ) -> Result<Envelope<T>, CoreError>
    where
        T: Clone + Send + Sync + 'static,
        F: FnMut() -> Fut + Send + 'static,
        Fut: Future<Output = Result<Envelope<T>, CoreError>> + Send + 'static,
    {
        if let Some((env, true)) = self.cache.get::<Envelope<T>>(&key) {
            return Ok(env);
        }
        let limiter = self.limiter.clone();
        let retry = self.retry;
        let result = self
            .coalescer
            .run(key.clone(), move || async move {
                let env = load_with_retry(limiter, retry, priority, load).await?;
                Ok(Arc::new(env) as AnyValue)
            })
            .await;

        match result {
            Ok(any) => {
                let env = any
                    .downcast::<Envelope<T>>()
                    .map_err(|_| CoreError::Other("kiểu dữ liệu cache không khớp".into()))?;
                let env = (*env).clone();
                self.cache.insert(key, env.clone(), ttl);
                Ok(env)
            }
            Err(err) => {
                // Serve expired data flagged `stale` rather than failing outright.
                if let Some((mut env, _fresh)) = self.cache.get::<Envelope<T>>(&key) {
                    tracing::warn!(%key, error = %err, "upstream failed; serving stale cache");
                    env.mark_stale();
                    return Ok(env);
                }
                Err(err)
            }
        }
    }
}

async fn load_with_retry<F, Fut, T>(
    limiter: RateLimiter,
    retry: RetryConfig,
    priority: Priority,
    load: F,
) -> Result<T, CoreError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, CoreError>>,
{
    let mut load = load;
    let mut attempt = 0u32;
    loop {
        limiter.acquire(priority).await;
        let result = load().await;
        match result {
            Ok(value) => return Ok(value),
            Err(err) if err.is_retryable() && attempt + 1 < retry.max_attempts => {
                attempt += 1;
                tracing::warn!(attempt, error = %err, "retrying data request after backoff");
                let backoff = retry
                    .base_delay
                    .saturating_mul(1u32 << (attempt - 1).min(10));
                let delay = err.retry_after().unwrap_or(backoff).min(retry.max_delay);
                tokio::time::sleep(delay).await;
            }
            Err(err) => return Err(err),
        }
    }
}

fn quote_key(symbols: &[String]) -> String {
    let mut syms: Vec<String> = symbols
        .iter()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    syms.sort();
    syms.dedup();
    format!("quotes:{}", syms.join(","))
}

#[async_trait]
impl<P: MarketDataProvider + 'static> MarketDataProvider for ResilientProvider<P> {
    async fn health(&self) -> Result<Health, CoreError> {
        let inner = self.inner.clone();
        load_with_retry(
            self.limiter.clone(),
            self.retry,
            Priority::High,
            move || {
                let inner = inner.clone();
                async move { inner.health().await }
            },
        )
        .await
    }

    async fn quotes(&self, symbols: &[String]) -> Result<Envelope<Vec<Quote>>, CoreError> {
        self.quotes_with_priority(symbols, Priority::Normal).await
    }

    async fn ohlcv(
        &self,
        symbol: &str,
        interval: &str,
        limit: u32,
    ) -> Result<Envelope<OhlcvSeries>, CoreError> {
        let key = format!("ohlcv:{}:{}:{}", symbol.to_uppercase(), interval, limit);
        let sym = symbol.to_string();
        let iv = interval.to_string();
        let inner = self.inner.clone();
        self.cached(key, self.ttl.ohlcv, Priority::Normal, move || {
            let inner = inner.clone();
            let sym = sym.clone();
            let iv = iv.clone();
            async move { inner.ohlcv(&sym, &iv, limit).await }
        })
        .await
    }

    async fn order_book(&self, symbol: &str) -> Result<Envelope<OrderBook>, CoreError> {
        let key = format!("orderbook:{}", symbol.to_uppercase());
        let sym = symbol.to_string();
        let inner = self.inner.clone();
        self.cached(key, self.ttl.order_book, Priority::Normal, move || {
            let inner = inner.clone();
            let sym = sym.clone();
            async move { inner.order_book(&sym).await }
        })
        .await
    }

    async fn financials(&self, symbol: &str) -> Result<Envelope<Financials>, CoreError> {
        let key = format!("financials:{}", symbol.to_uppercase());
        let sym = symbol.to_string();
        let inner = self.inner.clone();
        self.cached(key, self.ttl.financials, Priority::Normal, move || {
            let inner = inner.clone();
            let sym = sym.clone();
            async move { inner.financials(&sym).await }
        })
        .await
    }

    async fn news(&self, symbol: &str, limit: u32) -> Result<Envelope<Vec<NewsItem>>, CoreError> {
        let key = format!("news:{}:{}", symbol.to_uppercase(), limit);
        let sym = symbol.to_string();
        let inner = self.inner.clone();
        self.cached(key, self.ttl.news, Priority::Normal, move || {
            let inner = inner.clone();
            let sym = sym.clone();
            async move { inner.news(&sym, limit).await }
        })
        .await
    }

    async fn breadth(&self) -> Result<Envelope<MarketBreadth>, CoreError> {
        let inner = self.inner.clone();
        self.cached(
            "breadth".into(),
            self.ttl.breadth,
            Priority::Low,
            move || {
                let inner = inner.clone();
                async move { inner.breadth().await }
            },
        )
        .await
    }

    async fn foreign_flow(&self) -> Result<Envelope<ForeignFlow>, CoreError> {
        let inner = self.inner.clone();
        self.cached(
            "foreign_flow".into(),
            self.ttl.foreign_flow,
            Priority::Low,
            move || {
                let inner = inner.clone();
                async move { inner.foreign_flow().await }
            },
        )
        .await
    }

    async fn sectors(&self) -> Result<Envelope<Vec<SectorPerf>>, CoreError> {
        let inner = self.inner.clone();
        self.cached(
            "sectors".into(),
            self.ttl.sectors,
            Priority::Low,
            move || {
                let inner = inner.clone();
                async move { inner.sectors().await }
            },
        )
        .await
    }

    async fn overview(&self) -> Result<Envelope<MarketOverview>, CoreError> {
        let inner = self.inner.clone();
        self.cached(
            "overview".into(),
            self.ttl.overview,
            Priority::Low,
            move || {
                let inner = inner.clone();
                async move { inner.overview().await }
            },
        )
        .await
    }

    async fn search_symbols(&self, query: &str) -> Result<Envelope<Vec<SymbolInfo>>, CoreError> {
        let key = format!("symbols:{}", query.trim().to_lowercase());
        let q = query.to_string();
        let inner = self.inner.clone();
        self.cached(key, self.ttl.symbols, Priority::Normal, move || {
            let inner = inner.clone();
            let q = q.clone();
            async move { inner.search_symbols(&q).await }
        })
        .await
    }
}

impl<P: MarketDataProvider + 'static> ResilientProvider<P> {
    /// Quotes with an explicit priority: `High` for the symbol open on screen,
    /// `Normal` for the watchlist poller, `Low` for background work.
    pub async fn quotes_with_priority(
        &self,
        symbols: &[String],
        priority: Priority,
    ) -> Result<Envelope<Vec<Quote>>, CoreError> {
        let key = quote_key(symbols);
        let syms = symbols.to_vec();
        let inner = self.inner.clone();
        self.cached(key, self.ttl.quotes, priority, move || {
            let inner = inner.clone();
            let syms = syms.clone();
            async move { inner.quotes(&syms).await }
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use vni_copilot_core::Meta;

    fn envelope<T>(data: T) -> Envelope<T> {
        Envelope {
            data,
            meta: Meta {
                source: "mock".into(),
                fetched_at: chrono::Utc::now(),
                stale: false,
                demo: false,
                note: None,
            },
        }
    }

    fn sample_quote(symbol: &str, price: f64) -> Quote {
        Quote {
            symbol: symbol.into(),
            price,
            ..Default::default()
        }
    }

    /// Provider that returns scripted results per call.
    struct Scripted {
        script: Mutex<Vec<Result<Envelope<Vec<Quote>>, CoreError>>>,
    }

    impl Scripted {
        fn new(script: Vec<Result<Envelope<Vec<Quote>>, CoreError>>) -> Self {
            Self {
                script: Mutex::new(script),
            }
        }
    }

    #[async_trait]
    impl MarketDataProvider for Scripted {
        async fn health(&self) -> Result<Health, CoreError> {
            unreachable!()
        }
        async fn quotes(&self, _symbols: &[String]) -> Result<Envelope<Vec<Quote>>, CoreError> {
            let mut script = self.script.lock().unwrap();
            if script.is_empty() {
                return Err(CoreError::Other("script exhausted".into()));
            }
            script.remove(0)
        }
        async fn ohlcv(
            &self,
            _: &str,
            _: &str,
            _: u32,
        ) -> Result<Envelope<OhlcvSeries>, CoreError> {
            Err(CoreError::sidecar("UNKNOWN_SYMBOL", "x", false))
        }
        async fn order_book(&self, _: &str) -> Result<Envelope<OrderBook>, CoreError> {
            unreachable!()
        }
        async fn financials(&self, _: &str) -> Result<Envelope<Financials>, CoreError> {
            unreachable!()
        }
        async fn news(&self, _: &str, _: u32) -> Result<Envelope<Vec<NewsItem>>, CoreError> {
            unreachable!()
        }
        async fn breadth(&self) -> Result<Envelope<MarketBreadth>, CoreError> {
            unreachable!()
        }
        async fn foreign_flow(&self) -> Result<Envelope<ForeignFlow>, CoreError> {
            unreachable!()
        }
        async fn sectors(&self) -> Result<Envelope<Vec<SectorPerf>>, CoreError> {
            unreachable!()
        }
        async fn overview(&self) -> Result<Envelope<MarketOverview>, CoreError> {
            unreachable!()
        }
        async fn search_symbols(&self, _: &str) -> Result<Envelope<Vec<SymbolInfo>>, CoreError> {
            unreachable!()
        }
    }

    fn fast_retry() -> RetryConfig {
        RetryConfig {
            max_attempts: 3,
            base_delay: Duration::from_millis(1),
            max_delay: Duration::from_millis(5),
        }
    }

    fn provider(
        script: Vec<Result<Envelope<Vec<Quote>>, CoreError>>,
    ) -> ResilientProvider<Scripted> {
        ResilientProvider::new(
            Scripted::new(script),
            RateLimiter::new(Default::default()),
            fast_retry(),
            CacheTtl::default(),
        )
    }

    #[tokio::test]
    async fn retries_retryable_errors_then_succeeds() {
        let script = vec![
            Err(CoreError::sidecar("UPSTREAM_ERROR", "flaky", true)),
            Err(CoreError::sidecar("RATE_LIMITED", "slow down", false)),
            Ok(envelope(vec![sample_quote("VCB", 93_000.0)])),
        ];
        let p = provider(script);
        let env = p.quotes(&["VCB".to_string()]).await.unwrap();
        assert_eq!(env.data[0].price, 93_000.0);
        // cache now holds the value, so no further upstream calls are needed
        let cached = p.quotes(&["vcb".to_string()]).await.unwrap();
        assert_eq!(cached.data[0].symbol, "VCB");
    }

    #[tokio::test]
    async fn does_not_retry_non_retryable_errors() {
        let script = vec![
            Err(CoreError::sidecar("UNKNOWN_SYMBOL", "nope", false)),
            Ok(envelope(vec![])),
        ];
        let p = provider(script);
        let err = p.quotes(&["NOPE".to_string()]).await.unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::NotFound);
    }

    #[tokio::test]
    async fn gives_up_after_max_attempts() {
        let script = vec![
            Err(CoreError::sidecar("UPSTREAM_ERROR", "1", true)),
            Err(CoreError::sidecar("UPSTREAM_ERROR", "2", true)),
            Err(CoreError::sidecar("UPSTREAM_ERROR", "3", true)),
            Ok(envelope(vec![])),
        ];
        let p = provider(script);
        let err = p.quotes(&["VCB".to_string()]).await.unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::Upstream);
        // the 3rd error was terminal (max_attempts = 3), the 4th scripted result is unused:
        // a fresh call now picks up the remaining Ok and succeeds.
        let ok = p.quotes(&["VCB".to_string()]).await.unwrap();
        assert!(ok.data.is_empty());
    }

    #[tokio::test]
    async fn serves_stale_cache_when_upstream_fails() {
        let ttl = CacheTtl {
            quotes: Duration::from_millis(1),
            ..Default::default()
        };
        let script = vec![
            Ok(envelope(vec![sample_quote("VCB", 93_000.0)])),
            Err(CoreError::sidecar("UPSTREAM_ERROR", "down", true)),
            Err(CoreError::sidecar("UPSTREAM_ERROR", "down", true)),
            Err(CoreError::sidecar("UPSTREAM_ERROR", "down", true)),
        ];
        let p = ResilientProvider::new(
            Scripted::new(script),
            RateLimiter::new(Default::default()),
            fast_retry(),
            ttl,
        );
        let fresh = p.quotes(&["VCB".to_string()]).await.unwrap();
        assert!(!fresh.meta.stale);
        tokio::time::sleep(Duration::from_millis(5)).await;
        let stale = p.quotes(&["VCB".to_string()]).await.unwrap();
        assert!(stale.meta.stale);
        assert_eq!(stale.data[0].price, 93_000.0);
    }

    #[tokio::test]
    async fn coalesces_concurrent_quotes_requests() {
        let script = vec![Ok(envelope(vec![sample_quote("VCB", 93_000.0)]))];
        let p = Arc::new(ResilientProvider::new(
            Scripted::new(script),
            RateLimiter::new(Default::default()),
            fast_retry(),
            CacheTtl::default(),
        ));
        let mut handles = Vec::new();
        for _ in 0..5 {
            let p = p.clone();
            handles.push(tokio::spawn(
                async move { p.quotes(&["VCB".to_string()]).await },
            ));
        }
        for h in handles {
            assert_eq!(h.await.unwrap().unwrap().data[0].price, 93_000.0);
        }
    }

    #[tokio::test]
    async fn quote_cache_key_is_order_and_case_insensitive() {
        assert_eq!(
            quote_key(&["vcb".into(), "bid".into(), "VCB".into()]),
            quote_key(&["BID".into(), "VCB".into()])
        );
        assert_eq!(quote_key(&["VCB".into(), "BID".into()]), "quotes:BID,VCB");
    }
}
