from __future__ import annotations

from abc import ABC, abstractmethod
from datetime import datetime, timezone, timedelta

from ..models import (
    Envelope,
    Financials,
    ForeignFlow,
    Health,
    MarketBreadth,
    MarketOverview,
    NewsItem,
    OhlcvSeries,
    OrderBook,
    Quote,
    SectorPerf,
    SymbolInfo,
)

VN_TZ = timezone(timedelta(hours=7))

INDEX_SYMBOLS = ("VNINDEX", "VN30", "HNXINDEX", "UPCOMINDEX")
INDEX_NAMES = {
    "VNINDEX": "VN-Index",
    "VN30": "VN30",
    "HNXINDEX": "HNX-Index",
    "UPCOMINDEX": "UPCoM-Index",
}


def now_utc() -> datetime:
    return datetime.now(timezone.utc)


def now_vn() -> datetime:
    return datetime.now(VN_TZ)


class ProviderError(Exception):
    """Domain error raised by a provider. `status` is the HTTP status the API should use."""

    def __init__(self, code: str, message: str, *, status: int = 503, retryable: bool = False,
                 retry_after: int | None = None):
        super().__init__(message)
        self.code = code
        self.message = message
        self.status = status
        self.retryable = retryable
        self.retry_after = retry_after


class MarketDataProvider(ABC):
    name: str = "base"
    demo: bool = False

    @abstractmethod
    async def health(self) -> Health: ...

    @abstractmethod
    async def quotes(self, symbols: list[str]) -> Envelope[list[Quote]]: ...

    @abstractmethod
    async def ohlcv(self, symbol: str, interval: str, limit: int) -> Envelope[OhlcvSeries]: ...

    @abstractmethod
    async def order_book(self, symbol: str) -> Envelope[OrderBook]: ...

    @abstractmethod
    async def financials(self, symbol: str) -> Envelope[Financials]: ...

    @abstractmethod
    async def news(self, symbol: str, limit: int) -> Envelope[list[NewsItem]]: ...

    @abstractmethod
    async def breadth(self) -> Envelope[MarketBreadth]: ...

    @abstractmethod
    async def foreign_flow(self) -> Envelope[ForeignFlow]: ...

    @abstractmethod
    async def sectors(self) -> Envelope[list[SectorPerf]]: ...

    @abstractmethod
    async def overview(self) -> Envelope[MarketOverview]: ...

    @abstractmethod
    async def search_symbols(self, query: str) -> Envelope[list[SymbolInfo]]: ...
