use async_trait::async_trait;

use crate::{
    CoreError, Envelope, Financials, ForeignFlow, Health, MarketBreadth, MarketOverview, NewsItem,
    OhlcvSeries, OrderBook, Quote, SectorPerf, SymbolInfo,
};

/// Request priority for the shared rate limiter: open symbol > watchlist > background.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    High = 0,
    Normal = 1,
    Low = 2,
}

/// The single seam every data source implements (sidecar over HTTP now, anything else later).
#[async_trait]
pub trait MarketDataProvider: Send + Sync {
    async fn health(&self) -> Result<Health, CoreError>;
    async fn quotes(&self, symbols: &[String]) -> Result<Envelope<Vec<Quote>>, CoreError>;
    async fn ohlcv(
        &self,
        symbol: &str,
        interval: &str,
        limit: u32,
    ) -> Result<Envelope<OhlcvSeries>, CoreError>;
    async fn order_book(&self, symbol: &str) -> Result<Envelope<OrderBook>, CoreError>;
    async fn financials(&self, symbol: &str) -> Result<Envelope<Financials>, CoreError>;
    async fn news(&self, symbol: &str, limit: u32) -> Result<Envelope<Vec<NewsItem>>, CoreError>;
    async fn breadth(&self) -> Result<Envelope<MarketBreadth>, CoreError>;
    async fn foreign_flow(&self) -> Result<Envelope<ForeignFlow>, CoreError>;
    async fn sectors(&self) -> Result<Envelope<Vec<SectorPerf>>, CoreError>;
    async fn overview(&self) -> Result<Envelope<MarketOverview>, CoreError>;
    async fn search_symbols(&self, query: &str) -> Result<Envelope<Vec<SymbolInfo>>, CoreError>;
}
