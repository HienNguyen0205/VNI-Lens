"""Wire models shared with the Rust data crate.

All JSON on the wire is camelCase. Keep field names in sync with
``crates/core/src/models.rs``.
"""

from __future__ import annotations

from datetime import datetime
from typing import Generic, Literal, Optional, TypeVar

from pydantic import BaseModel, ConfigDict, Field
from pydantic.alias_generators import to_camel

T = TypeVar("T")


class ApiModel(BaseModel):
    model_config = ConfigDict(
        alias_generator=to_camel,
        populate_by_name=True,
        serialize_by_alias=True,
    )


class Meta(ApiModel):
    source: str
    fetched_at: datetime
    stale: bool = False
    demo: bool = False
    note: Optional[str] = None


class Envelope(ApiModel, Generic[T]):
    data: T
    meta: Meta


class Quote(ApiModel):
    symbol: str
    name: Optional[str] = None
    exchange: Optional[str] = None
    price: float
    change: float = 0.0
    change_pct: float = 0.0
    volume: int = 0
    value: Optional[float] = None
    open: Optional[float] = None
    high: Optional[float] = None
    low: Optional[float] = None
    reference_price: Optional[float] = None
    ceiling: Optional[float] = None
    floor: Optional[float] = None
    updated_at: datetime
    is_index: bool = False
    advance: Optional[int] = None
    decline: Optional[int] = None
    unchanged: Optional[int] = None


class OhlcvBar(ApiModel):
    time: int  # unix seconds, UTC
    open: float
    high: float
    low: float
    close: float
    volume: int


class OhlcvSeries(ApiModel):
    symbol: str
    interval: str
    bars: list[OhlcvBar]


class PriceLevel(ApiModel):
    price: float
    volume: int


class OrderBook(ApiModel):
    symbol: str
    bids: list[PriceLevel] = Field(default_factory=list)
    asks: list[PriceLevel] = Field(default_factory=list)
    total_bid_volume: int = 0
    total_ask_volume: int = 0


class FinancialMetrics(ApiModel):
    pe: Optional[float] = None
    pb: Optional[float] = None
    ps: Optional[float] = None
    roe: Optional[float] = None
    roa: Optional[float] = None
    eps: Optional[float] = None
    dividend_yield: Optional[float] = None
    debt_to_equity: Optional[float] = None
    gross_margin: Optional[float] = None
    net_margin: Optional[float] = None
    market_cap: Optional[float] = None
    revenue_growth: Optional[float] = None
    profit_growth: Optional[float] = None
    industry_pe: Optional[float] = None
    industry_pb: Optional[float] = None


class FinancialPeriod(ApiModel):
    period: str
    pe: Optional[float] = None
    pb: Optional[float] = None
    roe: Optional[float] = None
    roa: Optional[float] = None
    eps: Optional[float] = None
    revenue: Optional[float] = None
    net_profit: Optional[float] = None
    revenue_growth: Optional[float] = None
    profit_growth: Optional[float] = None


class Financials(ApiModel):
    symbol: str
    period: Optional[str] = None
    metrics: FinancialMetrics
    history: list[FinancialPeriod] = Field(default_factory=list)
    updated_at: Optional[datetime] = None


class NewsItem(ApiModel):
    id: str
    title: str
    summary: str = ""
    published_at: datetime
    source: str
    url: Optional[str] = None
    kind: Literal["news", "event"] = "news"
    sentiment: Optional[str] = None


class MarketBreadth(ApiModel):
    as_of: datetime
    advance: int = 0
    decline: int = 0
    unchanged: int = 0
    ceiling: int = 0
    floor: int = 0
    total: int = 0


class ForeignFlowPoint(ApiModel):
    time: str  # YYYY-MM-DD
    buy_value: float = 0.0
    sell_value: float = 0.0
    net_value: float = 0.0


class SymbolFlow(ApiModel):
    symbol: str
    name: Optional[str] = None
    net_value: float = 0.0


class ForeignFlow(ApiModel):
    points: list[ForeignFlowPoint] = Field(default_factory=list)
    total_net_value: float = 0.0
    buy_value: float = 0.0
    sell_value: float = 0.0
    top_buy: list[SymbolFlow] = Field(default_factory=list)
    top_sell: list[SymbolFlow] = Field(default_factory=list)


class SectorPerf(ApiModel):
    slug: str
    name: str
    change_pct: float = 0.0
    market_cap: float = 0.0
    value: float = 0.0
    weight: float = 0.0
    constituents: int = 0
    advance: int = 0
    decline: int = 0
    unchanged: int = 0


class Liquidity(ApiModel):
    total_value: float = 0.0
    total_volume: int = 0


class SymbolInfo(ApiModel):
    symbol: str
    name: str
    exchange: Optional[str] = None
    sector: Optional[str] = None
    is_index: bool = False


class MarketOverview(ApiModel):
    indices: list[Quote] = Field(default_factory=list)
    breadth: MarketBreadth
    foreign: ForeignFlow
    sectors: list[SectorPerf] = Field(default_factory=list)
    liquidity: Liquidity
    top_gainers: list[Quote] = Field(default_factory=list)
    top_losers: list[Quote] = Field(default_factory=list)


class SourceStatus(ApiModel):
    id: str
    configured: bool
    preferred: bool = False


class Health(ApiModel):
    status: str = "ok"
    version: str
    demo: bool
    active_source: str
    sources: list[SourceStatus] = Field(default_factory=list)
    vnstock_version: Optional[str] = None
    notes: list[str] = Field(default_factory=list)


def envelope(data: T, *, source: str, fetched_at: datetime, demo: bool = False,
             stale: bool = False, note: Optional[str] = None) -> Envelope[T]:
    return Envelope(data=data, meta=Meta(source=source, fetched_at=fetched_at, stale=stale, demo=demo, note=note))
