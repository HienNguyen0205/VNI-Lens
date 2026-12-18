"""Deterministic simulated market data (demo mode).

Every envelope produced here carries ``meta.demo = true`` and ``meta.source = "demo"`` so
the UI and Claude always know the numbers are synthetic. The generator is seeded per
symbol so histories are stable across restarts while live quotes random-walk on each poll.
"""

from __future__ import annotations

import hashlib
import math
import random
import threading
import unicodedata
from dataclasses import dataclass
from datetime import date, datetime, timedelta, timezone
from typing import Optional

from .. import __version__
from ..models import (
    Envelope,
    FinancialMetrics,
    FinancialPeriod,
    Financials,
    ForeignFlow,
    ForeignFlowPoint,
    Health,
    Liquidity,
    MarketBreadth,
    MarketOverview,
    NewsItem,
    OhlcvBar,
    OhlcvSeries,
    OrderBook,
    PriceLevel,
    Quote,
    SectorPerf,
    SourceStatus,
    SymbolFlow,
    SymbolInfo,
    envelope,
)
from .base import INDEX_NAMES, INDEX_SYMBOLS, MarketDataProvider, ProviderError, VN_TZ, now_utc, now_vn

SECTORS: dict[str, str] = {
    "banks": "Ngân hàng",
    "securities": "Chứng khoán",
    "real_estate": "Bất động sản",
    "technology": "Công nghệ",
    "consumer": "Tiêu dùng",
    "materials": "Thép & VLXD",
    "energy": "Năng lượng",
    "healthcare": "Y tế",
    "logistics": "Hàng không & Logistics",
    "agri": "Thủy sản & Nông nghiệp",
}


@dataclass(frozen=True)
class Stock:
    symbol: str
    name: str
    exchange: str
    sector: str
    base_price: float  # VND
    shares_m: float  # million shares outstanding
    base_volume: int  # shares per session

    @property
    def band(self) -> float:
        return {"HOSE": 0.07, "HNX": 0.10, "UPCOM": 0.15}[self.exchange]


STOCKS: tuple[Stock, ...] = (
    # banks
    Stock("VCB", "Ngân hàng TMCP Ngoại thương Việt Nam", "HOSE", "banks", 92_400, 5_580, 1_900_000),
    Stock("BID", "Ngân hàng TMCP Đầu tư và Phát triển Việt Nam", "HOSE", "banks", 46_800, 5_700, 1_600_000),
    Stock("CTG", "Ngân hàng TMCP Công thương Việt Nam", "HOSE", "banks", 38_600, 5_360, 2_100_000),
    Stock("TCB", "Ngân hàng TMCP Kỹ thương Việt Nam", "HOSE", "banks", 27_900, 3_530, 1_800_000),
    Stock("MBB", "Ngân hàng TMCP Quân đội", "HOSE", "banks", 26_400, 5_280, 2_300_000),
    Stock("ACB", "Ngân hàng TMCP Á Châu", "HOSE", "banks", 25_100, 4_340, 1_500_000),
    # securities
    Stock("SSI", "Công ty CP Chứng khoán SSI", "HOSE", "securities", 36_800, 1_980, 3_400_000),
    Stock("VND", "Công ty CP Chứng khoán VNDIRECT", "HOSE", "securities", 21_500, 2_440, 3_100_000),
    Stock("HCM", "Công ty CP Chứng khoán TP.HCM", "HOSE", "securities", 29_700, 980, 1_500_000),
    Stock("VIX", "Công ty CP Chứng khoán VIX", "HOSE", "securities", 14_200, 1_520, 2_600_000),
    # real estate
    Stock("VHM", "Công ty CP Vinhomes", "HOSE", "real_estate", 61_200, 4_360, 1_700_000),
    Stock("VIC", "Tập đoàn Vingroup", "HOSE", "real_estate", 42_800, 7_700, 1_200_000),
    Stock("VRE", "Công ty CP Vincom Retail", "HOSE", "real_estate", 28_400, 2_270, 1_400_000),
    Stock("KDH", "Công ty CP Đầu tư và Kinh doanh Nhà Khang Điền", "HOSE", "real_estate", 33_500, 800, 900_000),
    Stock("DIG", "Tổng Công ty CP Đầu tư Phát triển Xây dựng", "HOSE", "real_estate", 24_800, 610, 2_200_000),
    # technology
    Stock("FPT", "Công ty CP FPT", "HOSE", "technology", 132_500, 1_640, 2_400_000),
    Stock("FRT", "Công ty CP Bán lẻ Kỹ thuật số FPT", "HOSE", "technology", 182_000, 137, 700_000),
    Stock("CMG", "Tập đoàn Công nghệ CMC", "HOSE", "technology", 41_200, 350, 800_000),
    Stock("ELC", "Công ty CP Đầu tư Phát triển Công nghệ Điện tử - Viễn thông", "HNX", "technology", 27_400, 240, 300_000),
    # consumer
    Stock("VNM", "Công ty CP Sữa Việt Nam", "HOSE", "consumer", 68_200, 2_090, 2_200_000),
    Stock("MSN", "Tập đoàn Masan", "HOSE", "consumer", 76_500, 1_430, 1_300_000),
    Stock("MWG", "Công ty CP Đầu tư Thế Giới Di Động", "HOSE", "consumer", 58_400, 730, 1_900_000),
    Stock("PNJ", "Công ty CP Vàng bạc Đá quý Phú Nhuận", "HOSE", "consumer", 96_300, 330, 800_000),
    # materials
    Stock("HPG", "Công ty CP Tập đoàn Hòa Phát", "HOSE", "materials", 27_600, 6_390, 6_500_000),
    Stock("HSG", "Công ty CP Tập đoàn Hoa Sen", "HOSE", "materials", 19_200, 600, 1_600_000),
    Stock("NKG", "Công ty CP Thép Nam Kim", "HOSE", "materials", 15_800, 420, 1_100_000),
    Stock("GVR", "Tập đoàn Công nghiệp Cao su Việt Nam", "HOSE", "materials", 34_800, 4_000, 900_000),
    Stock("HT1", "Công ty CP Xi măng Hà Tiên 1", "HNX", "materials", 14_300, 330, 250_000),
    # energy
    Stock("GAS", "Tổng Công ty Khí Việt Nam", "HOSE", "energy", 71_500, 1_910, 600_000),
    Stock("PLX", "Tập đoàn Xăng dầu Việt Nam", "HOSE", "energy", 39_200, 1_290, 1_500_000),
    Stock("POW", "Tổng Công ty Điện lực Dầu khí Việt Nam", "HOSE", "energy", 12_400, 2_340, 2_000_000),
    Stock("PVS", "Tổng Công ty CP Dịch vụ Kỹ thuật Dầu khí Việt Nam", "HNX", "energy", 38_600, 500, 700_000),
    Stock("REE", "Công ty CP Cơ Điện Lạnh", "HOSE", "energy", 67_400, 480, 650_000),
    # healthcare
    Stock("DHG", "Công ty CP Dược Hậu Giang", "HOSE", "healthcare", 112_400, 130, 220_000),
    Stock("IMP", "Công ty CP Dược phẩm Imexpharm", "HOSE", "healthcare", 58_900, 180, 260_000),
    Stock("TRA", "Công ty CP Traphaco", "HOSE", "healthcare", 76_300, 80, 110_000),
    Stock("DBH", "Công ty CP Tập đoàn Bệnh viện Đa khoa Tâm Anh", "UPCOM", "healthcare", 38_500, 90, 160_000),
    # logistics
    Stock("VJC", "Công ty CP Hàng không Vietjet", "HOSE", "logistics", 102_500, 540, 900_000),
    Stock("HVN", "Tổng Công ty Hàng không Việt Nam", "HOSE", "logistics", 21_300, 2_230, 1_900_000),
    Stock("GMD", "Công ty CP Gemadept", "HOSE", "logistics", 78_600, 320, 600_000),
    Stock("HAH", "Công ty CP Vận tải và Xếp dỡ Hải An", "HNX", "logistics", 45_200, 180, 500_000),
    # agri
    Stock("VHC", "Công ty CP Vĩnh Hoàn", "HOSE", "agri", 72_100, 190, 700_000),
    Stock("ANV", "Công ty CP Nam Việt", "HNX", "agri", 33_200, 140, 400_000),
    Stock("FMC", "Công ty CP Thực phẩm Sao Ta", "HOSE", "agri", 48_100, 70, 250_000),
    Stock("DBC", "Công ty CP Tập đoàn Dabaco Việt Nam", "HOSE", "agri", 28_900, 240, 1_000_000),
)
STOCK_BY_SYMBOL: dict[str, Stock] = {s.symbol: s for s in STOCKS}

INDEX_REFS: dict[str, tuple[float, str]] = {
    "VNINDEX": (1_285.60, "HOSE"),
    "VN30": (1_352.40, "HOSE"),
    "HNXINDEX": (231.80, "HNX"),
    "UPCOMINDEX": (94.60, "UPCOM"),
}

_NEWS_TEMPLATES: tuple[tuple[str, str], ...] = (
    ("Mô phỏng: Kết quả kinh doanh quý gần nhất tăng trưởng tích cực",
     "Dữ liệu minh họa cho chế độ demo. Doanh thu và lợi nhuận sau thuế được mô phỏng tăng so với cùng kỳ."),
    ("Mô phỏng: Doanh nghiệp công bố kế hoạch mở rộng công suất",
     "Dữ liệu minh họa cho chế độ demo. Kế hoạch đầu tư mở rộng sản xuất được mô phỏng trong giai đoạn tới."),
    ("Mô phỏng: Khối ngoại quay lại mua ròng cổ phiếu",
     "Dữ liệu minh họa cho chế độ demo. Dòng tiền khối ngoại được mô phỏng mua ròng trong vài phiên gần đây."),
    ("Mô phỏng: Chia cổ tức tiền mặt cho cổ đông",
     "Dữ liệu minh họa cho chế độ demo. Phương án chi trả cổ tức được mô phỏng theo nghị quyết đại hội."),
    ("Mô phỏng: Phân tích kỹ thuật cho thấy vùng tích lũy",
     "Dữ liệu minh họa cho chế độ demo. Giá đang được mô phỏng dao động trong vùng tích lũy ngắn hạn."),
)

_EVENT_TEMPLATES: tuple[str, ...] = (
    "Mô phỏng: Đại hội đồng cổ đông thường niên",
    "Mô phỏng: Chốt danh sách cổ đông nhận cổ tức",
)


def _seed_for(*parts: object) -> int:
    raw = ":".join(str(p) for p in parts).encode("utf-8")
    return int(hashlib.sha256(raw).hexdigest()[:8], 16)


def tick_size(price: float) -> int:
    if price < 10_000:
        return 10
    if price < 50_000:
        return 50
    return 100


def round_tick(price: float) -> float:
    ts = tick_size(price)
    return float(max(ts, math.floor(price / ts + 0.5) * ts))


def _normalize(text: str) -> str:
    text = unicodedata.normalize("NFD", text.lower())
    return "".join(ch for ch in text if unicodedata.category(ch) != "Mn")


def _vn_date(d: date) -> int:
    """VN trading day timestamp (00:00 UTC == 07:00 Asia/Ho_Chi_Minh), unix seconds."""
    return int(datetime(d.year, d.month, d.day, tzinfo=timezone.utc).timestamp())


def _weekday(d: date) -> date:
    while d.weekday() >= 5:
        d -= timedelta(days=1)
    return d


class DemoProvider(MarketDataProvider):
    name = "demo"
    demo = True

    def __init__(self, seed: int = 20261218) -> None:
        self._seed = seed
        self._lock = threading.Lock()
        self._rng = random.Random(seed)
        self._today = _weekday(now_vn().date())
        self._price: dict[str, float] = {}
        self._ref: dict[str, float] = {}
        self._open: dict[str, float] = {}
        self._high: dict[str, float] = {}
        self._low: dict[str, float] = {}
        self._volume: dict[str, int] = {}
        self._histories: dict[str, list[OhlcvBar]] = {}
        for stock in STOCKS:
            rng = random.Random(_seed_for(seed, "init", stock.symbol))
            ref = round_tick(stock.base_price * (1 + rng.uniform(-0.025, 0.025)))
            gap = rng.uniform(-0.012, 0.012)
            open_px = round_tick(ref * (1 + gap))
            price = round_tick(open_px * (1 + rng.uniform(-0.015, 0.02)))
            price = self._clamp(stock, ref, price)
            self._ref[stock.symbol] = ref
            self._open[stock.symbol] = open_px
            self._price[stock.symbol] = price
            self._high[stock.symbol] = max(open_px, price)
            self._low[stock.symbol] = min(open_px, price)
            self._volume[stock.symbol] = int(stock.base_volume * rng.uniform(0.35, 0.8))

    # ------------------------------------------------------------------ state helpers
    @staticmethod
    def _clamp(stock: Stock, ref: float, price: float) -> float:
        ceil = round_tick(ref * (1 + stock.band))
        floor = round_tick(ref * (1 - stock.band))
        return float(min(ceil, max(floor, price)))

    def _band_limits(self, stock: Stock) -> tuple[float, float]:
        ref = self._ref[stock.symbol]
        return round_tick(ref * (1 + stock.band)), round_tick(ref * (1 - stock.band))

    def _tick(self) -> None:
        for stock in STOCKS:
            sym = stock.symbol
            px = self._price[sym]
            ref = self._ref[sym]
            # small mean-reverting random walk around the previous close
            drift = 0.06 * (ref / px - 1)
            px = px * (1 + self._rng.gauss(0, 0.0011) + drift)
            px = round_tick(self._clamp(stock, ref, px))
            self._price[sym] = px
            self._high[sym] = max(self._high[sym], px)
            self._low[sym] = min(self._low[sym], px)
            self._volume[sym] += self._rng.randint(stock.base_volume // 900, stock.base_volume // 140)

    def _change(self, sym: str) -> tuple[float, float]:
        price = self._price[sym]
        ref = self._ref[sym]
        change = price - ref
        return change, (change / ref * 100.0) if ref else 0.0

    def _stock_quote(self, stock: Stock, ts: datetime) -> Quote:
        sym = stock.symbol
        price = self._price[sym]
        ref = self._ref[sym]
        change, change_pct = self._change(sym)
        ceiling, floor = self._band_limits(stock)
        return Quote(
            symbol=sym,
            name=stock.name,
            exchange=stock.exchange,
            price=price,
            change=round(change, 2),
            change_pct=round(change_pct, 2),
            volume=self._volume[sym],
            value=round(price * self._volume[sym], 0),
            open=self._open[sym],
            high=self._high[sym],
            low=self._low[sym],
            reference_price=ref,
            ceiling=ceiling,
            floor=floor,
            updated_at=ts,
            is_index=False,
        )

    def _index_members(self, index_symbol: str) -> list[Stock]:
        if index_symbol == "VNINDEX":
            return [s for s in STOCKS if s.exchange == "HOSE"]
        if index_symbol == "VN30":
            return sorted(STOCKS, key=lambda s: s.base_price * s.shares_m, reverse=True)[:30]
        if index_symbol == "HNXINDEX":
            return [s for s in STOCKS if s.exchange == "HNX"]
        if index_symbol == "UPCOMINDEX":
            return [s for s in STOCKS if s.exchange == "UPCOM"]
        raise ProviderError("UNKNOWN_SYMBOL", f"Không có chỉ số {index_symbol}", status=404)

    def _index_quote(self, index_symbol: str, ts: datetime) -> Quote:
        ref, exchange = INDEX_REFS[index_symbol]
        members = self._index_members(index_symbol)
        total_cap = sum(self._price[s.symbol] * s.shares_m for s in members) or 1.0
        w_change = sum(self._change(s.symbol)[1] * self._price[s.symbol] * s.shares_m for s in members) / total_cap
        # index moves as the cap-weighted average of its members
        change_pct = w_change
        price = round(ref * (1 + change_pct / 100.0), 2)
        change = round(price - ref, 2)
        volume = sum(self._volume[s.symbol] for s in members)
        value = sum(self._price[s.symbol] * self._volume[s.symbol] for s in members)
        advance = sum(1 for s in members if self._change(s.symbol)[1] > 0.05)
        decline = sum(1 for s in members if self._change(s.symbol)[1] < -0.05)
        unchanged = len(members) - advance - decline
        opens = [self._open[s.symbol] for s in members]
        high = round(ref * (1 + max(change_pct, max(self._change(s.symbol)[1] for s in members)) / 100.0), 2) if members else ref
        low = round(ref * (1 + min(change_pct, min(self._change(s.symbol)[1] for s in members)) / 100.0), 2) if members else ref
        return Quote(
            symbol=index_symbol,
            name=INDEX_NAMES[index_symbol],
            exchange=exchange,
            price=price,
            change=change,
            change_pct=round(change_pct, 2),
            volume=volume,
            value=round(value, 0),
            open=round(ref * (1 + (opens[0] / self._ref[members[0].symbol] - 1) / 100.0), 2) if members else ref,
            high=high,
            low=low,
            reference_price=ref,
            ceiling=None,
            floor=None,
            updated_at=ts,
            is_index=True,
            advance=advance,
            decline=decline,
            unchanged=unchanged,
        )

    # ------------------------------------------------------------------ history
    def _history(self, stock: Stock) -> list[OhlcvBar]:
        cached = self._histories.get(stock.symbol)
        if cached is not None:
            return cached
        rng = random.Random(_seed_for(self._seed, "history", stock.symbol))
        ref = self._ref[stock.symbol]
        n_days = 260
        dates: list[date] = []
        d = self._today - timedelta(days=1)
        while len(dates) < n_days:
            if d.weekday() < 5:
                dates.append(d)
            d -= timedelta(days=1)
        dates.reverse()
        vol_daily = rng.uniform(0.012, 0.026)
        drift_daily = rng.uniform(-0.0006, 0.0011)
        # build forward from an arbitrary start, then rescale so the last close == ref
        price = 100.0
        raw: list[tuple[float, float, float, float, int]] = []
        for _ in dates:
            ret = rng.gauss(drift_daily, vol_daily)
            ret = max(-0.065, min(0.065, ret))
            open_px = price * (1 + rng.gauss(0, vol_daily * 0.25))
            close_px = price * (1 + ret)
            high_px = max(open_px, close_px) * (1 + abs(rng.gauss(0, vol_daily * 0.4)))
            low_px = min(open_px, close_px) * (1 - abs(rng.gauss(0, vol_daily * 0.4)))
            volume = int(stock.base_volume * rng.uniform(0.55, 1.35))
            raw.append((open_px, high_px, low_px, close_px, volume))
            price = close_px
        scale = ref / raw[-1][3]
        bars: list[OhlcvBar] = []
        for day, (o, h, l, c, v) in zip(dates, raw):
            bars.append(OhlcvBar(
                time=_vn_date(day),
                open=round_tick(o * scale),
                high=round_tick(h * scale),
                low=round_tick(l * scale),
                close=round_tick(c * scale),
                volume=v,
            ))
        self._histories[stock.symbol] = bars
        return bars

    def _live_bars(self, stock: Stock) -> list[OhlcvBar]:
        bars = [b.model_copy() for b in self._history(stock)]
        today_bar = OhlcvBar(
            time=_vn_date(self._today),
            open=self._open[stock.symbol],
            high=self._high[stock.symbol],
            low=self._low[stock.symbol],
            close=self._price[stock.symbol],
            volume=self._volume[stock.symbol],
        )
        if bars and bars[-1].time == today_bar.time:
            bars[-1] = today_bar
        else:
            bars.append(today_bar)
        return bars

    @staticmethod
    def _weekly(bars: list[OhlcvBar]) -> list[OhlcvBar]:
        out: list[OhlcvBar] = []
        current_key: Optional[tuple[int, int]] = None
        for bar in bars:
            d = datetime.fromtimestamp(bar.time, tz=timezone.utc).date()
            key = d.isocalendar()[:2]
            if key != current_key:
                monday = d - timedelta(days=d.weekday())
                out.append(OhlcvBar(time=_vn_date(monday), open=bar.open, high=bar.high, low=bar.low,
                                    close=bar.close, volume=bar.volume))
                current_key = key
            else:
                last = out[-1]
                out[-1] = OhlcvBar(time=last.time, open=last.open, high=max(last.high, bar.high),
                                   low=min(last.low, bar.low), close=bar.close, volume=last.volume + bar.volume)
        return out

    # ------------------------------------------------------------------ provider API
    async def health(self) -> Health:
        return Health(
            status="ok",
            version=__version__,
            demo=True,
            active_source="demo",
            sources=[SourceStatus(id="demo", configured=True, preferred=True)],
            vnstock_version=None,
            notes=["Dữ liệu mô phỏng (demo) — không phải giá thị trường thật."],
        )

    async def quotes(self, symbols: list[str]) -> Envelope[list[Quote]]:
        wanted = [s.strip().upper() for s in symbols if s.strip()]
        if not wanted:
            raise ProviderError("EMPTY_SYMBOLS", "Cần ít nhất một mã", status=400)
        with self._lock:
            self._tick()
            ts = now_utc()
            items: list[Quote] = []
            unknown: list[str] = []
            for sym in wanted:
                if sym in INDEX_REFS:
                    items.append(self._index_quote(sym, ts))
                elif sym in STOCK_BY_SYMBOL:
                    items.append(self._stock_quote(STOCK_BY_SYMBOL[sym], ts))
                else:
                    unknown.append(sym)
            if not items:
                raise ProviderError("UNKNOWN_SYMBOL", f"Không tìm thấy mã {unknown[0]}", status=404)
        note = f"bỏ qua mã không tồn tại: {', '.join(unknown)}" if unknown else None
        return envelope(items, source="demo", fetched_at=ts, demo=True, note=note)

    async def ohlcv(self, symbol: str, interval: str, limit: int) -> Envelope[OhlcvSeries]:
        sym = symbol.strip().upper()
        interval = interval.upper()
        if interval not in ("1D", "1W"):
            raise ProviderError("UNSUPPORTED_INTERVAL", "Chế độ demo hỗ trợ khung 1D và 1W", status=400)
        with self._lock:
            ts = now_utc()
            if sym in STOCK_BY_SYMBOL:
                bars = self._live_bars(STOCK_BY_SYMBOL[sym])
            elif sym in INDEX_REFS:
                members = self._index_members(sym)
                # index history = market-cap weighted normalized average of member histories
                base = self._history(members[0]) if members else []
                weights = {s.symbol: self._price[s.symbol] * s.shares_m for s in members}
                total_w = sum(weights.values()) or 1.0
                n = len(base)
                agg_o = [0.0] * n
                agg_h = [0.0] * n
                agg_l = [0.0] * n
                agg_c = [0.0] * n
                agg_v = [0] * n
                for s in members:
                    h = self._history(s)
                    w = weights[s.symbol] / total_w
                    scale = self._ref[s.symbol] / h[-1].close if h[-1].close else 1.0
                    for i in range(n):
                        agg_o[i] += h[i].open * scale * w
                        agg_h[i] += h[i].high * scale * w
                        agg_l[i] += h[i].low * scale * w
                        agg_c[i] += h[i].close * scale * w
                        agg_v[i] += h[i].volume
                ref0 = INDEX_REFS[sym][0]
                factor = ref0 / (agg_c[-1] or 1.0)
                bars = [OhlcvBar(time=base[i].time, open=round(agg_o[i] * factor, 2), high=round(agg_h[i] * factor, 2),
                                  low=round(agg_l[i] * factor, 2), close=round(agg_c[i] * factor, 2), volume=agg_v[i])
                        for i in range(n)]
                live = self._index_quote(sym, ts)
                if bars and bars[-1].time == _vn_date(self._today):
                    last = bars[-1]
                    bars[-1] = OhlcvBar(time=last.time, open=last.open, high=max(last.high, live.price),
                                        low=min(last.low, live.price), close=live.price, volume=live.volume)
            else:
                raise ProviderError("UNKNOWN_SYMBOL", f"Không tìm thấy mã {sym}", status=404)
            if interval == "1W":
                bars = self._weekly(bars)
            bars = bars[-max(1, limit):]
        return envelope(OhlcvSeries(symbol=sym, interval=interval, bars=bars), source="demo", fetched_at=ts, demo=True)

    async def order_book(self, symbol: str) -> Envelope[OrderBook]:
        sym = symbol.strip().upper()
        if sym not in STOCK_BY_SYMBOL:
            raise ProviderError("UNKNOWN_SYMBOL", f"Không có sổ lệnh cho {sym}", status=404)
        stock = STOCK_BY_SYMBOL[sym]
        with self._lock:
            price = self._price[sym]
            ts = now_utc()
        ts_step = tick_size(price)
        rng = random.Random(_seed_for(self._seed, "book", sym, int(ts.timestamp()) // 3))
        bids = [PriceLevel(price=max(ts_step, price - ts_step * (i + 1)), volume=rng.randint(2, 60) * 1000) for i in range(3)]
        asks = [PriceLevel(price=price + ts_step * (i + 1), volume=rng.randint(2, 60) * 1000) for i in range(3)]
        book = OrderBook(
            symbol=sym,
            bids=bids,
            asks=asks,
            total_bid_volume=sum(b.volume for b in bids),
            total_ask_volume=sum(a.volume for a in asks),
        )
        return envelope(book, source="demo", fetched_at=ts, demo=True)

    async def financials(self, symbol: str) -> Envelope[Financials]:
        sym = symbol.strip().upper()
        if sym not in STOCK_BY_SYMBOL:
            raise ProviderError("UNKNOWN_SYMBOL", f"Không có dữ liệu cơ bản cho {sym}", status=404)
        stock = STOCK_BY_SYMBOL[sym]
        ts = now_utc()
        rng = random.Random(_seed_for(self._seed, "fundamentals", sym))
        price = self._price.get(sym, stock.base_price)
        pe = round(rng.uniform(8.0, 26.0), 2)
        pb = round(rng.uniform(0.8, 4.2), 2)
        roe = round(rng.uniform(8.0, 26.0), 2)
        roa = round(roe * rng.uniform(0.3, 0.55), 2)
        eps = round(price / pe, 0)
        revenue_growth = round(rng.uniform(-8.0, 32.0), 2)
        profit_growth = round(rng.uniform(-12.0, 42.0), 2)
        market_cap = round(price * stock.shares_m * 1_000_000, 0)
        metrics = FinancialMetrics(
            pe=pe, pb=pb, ps=round(rng.uniform(0.6, 4.5), 2), roe=roe, roa=roa, eps=eps,
            dividend_yield=round(rng.uniform(0.0, 5.0), 2),
            debt_to_equity=round(rng.uniform(0.2, 2.4), 2),
            gross_margin=round(rng.uniform(12.0, 48.0), 2),
            net_margin=round(rng.uniform(5.0, 24.0), 2),
            market_cap=market_cap,
            revenue_growth=revenue_growth,
            profit_growth=profit_growth,
            industry_pe=round(pe * rng.uniform(0.85, 1.25), 2),
            industry_pb=round(pb * rng.uniform(0.85, 1.2), 2),
        )
        history: list[FinancialPeriod] = []
        year = self._today.year - 1
        cur_eps = eps
        revenue = (market_cap / max(metrics.ps or 1.0, 0.1))
        for i in range(5):
            g = rng.uniform(-0.1, 0.3)
            prev_eps = cur_eps / (1 + profit_growth / 100.0) if i == 0 else cur_eps / (1 + g)
            history.append(FinancialPeriod(
                period=str(year - i),
                pe=round(price / cur_eps, 2) if cur_eps > 0 else None,
                pb=round(pb * rng.uniform(0.7, 1.1), 2),
                roe=round(roe * rng.uniform(0.75, 1.1), 2),
                roa=round(roa * rng.uniform(0.75, 1.1), 2),
                eps=round(cur_eps, 0),
                revenue=round(revenue * rng.uniform(0.8, 1.15), 0),
                net_profit=round(revenue * rng.uniform(0.05, 0.2), 0),
                revenue_growth=None if i == 4 else round((revenue / (revenue / (1 + rng.uniform(-0.05, 0.25))) - 1) * 100, 2),
                profit_growth=None if i == 4 else round(((cur_eps - prev_eps) / abs(prev_eps)) * 100, 2) if prev_eps else None,
            ))
            cur_eps = prev_eps
        if history and metrics.revenue_growth is not None:
            history[0].revenue_growth = metrics.revenue_growth
            history[0].profit_growth = metrics.profit_growth
        data = Financials(symbol=sym, period=str(self._today.year), metrics=metrics, history=history, updated_at=ts)
        return envelope(data, source="demo", fetched_at=ts, demo=True)

    async def news(self, symbol: str, limit: int) -> Envelope[list[NewsItem]]:
        sym = symbol.strip().upper()
        if sym not in STOCK_BY_SYMBOL:
            raise ProviderError("UNKNOWN_SYMBOL", f"Không có tin tức cho {sym}", status=404)
        ts = now_utc()
        rng = random.Random(_seed_for(self._seed, "news", sym, self._today.isoformat()))
        items: list[NewsItem] = []
        for i, (title, summary) in enumerate(_NEWS_TEMPLATES):
            published = ts - timedelta(hours=2 + i * 7 + rng.randint(0, 5), minutes=rng.randint(0, 59))
            items.append(NewsItem(
                id=f"{sym}-news-{i}", title=title, summary=summary, published_at=published,
                source="Demo News", url=None, kind="news", sentiment=None,
            ))
        for i, title in enumerate(_EVENT_TEMPLATES):
            published = ts + timedelta(days=i * 12 + 5)
            items.append(NewsItem(
                id=f"{sym}-event-{i}", title=title, summary=f"Sự kiện doanh nghiệp mô phỏng cho {sym} (demo).",
                published_at=published, source="Demo Events", url=None, kind="event", sentiment=None,
            ))
        items.sort(key=lambda n: n.published_at, reverse=True)
        return envelope(items[: max(1, limit)], source="demo", fetched_at=ts, demo=True)

    def _breadth_unlocked(self, ts: datetime) -> MarketBreadth:
        advance = decline = unchanged = ceiling = floor = 0
        for stock in STOCKS:
            _, chg = self._change(stock.symbol)
            ceil, _ = self._band_limits(stock)
            flr, _ = self._band_limits(stock)
            fl = round_tick(self._ref[stock.symbol] * (1 - stock.band))
            if chg > 0.05:
                advance += 1
            elif chg < -0.05:
                decline += 1
            else:
                unchanged += 1
            if self._price[stock.symbol] >= ceil - 0.001:
                ceiling += 1
            if self._price[stock.symbol] <= fl + 0.001:
                floor += 1
        return MarketBreadth(as_of=ts, advance=advance, decline=decline, unchanged=unchanged,
                             ceiling=ceiling, floor=floor, total=len(STOCKS))

    async def breadth(self) -> Envelope[MarketBreadth]:
        with self._lock:
            ts = now_utc()
            data = self._breadth_unlocked(ts)
        return envelope(data, source="demo", fetched_at=ts, demo=True)

    def _foreign_unlocked(self, ts: datetime) -> ForeignFlow:
        points: list[ForeignFlowPoint] = []
        buy_total = sell_total = 0.0
        for i in range(10):
            day = self._today - timedelta(days=9 - i)
            rng = random.Random(_seed_for(self._seed, "foreign", day.isoformat()))
            buy = round(rng.uniform(0.9e12, 2.6e12), -6)
            sell = round(rng.uniform(0.9e12, 2.6e12), -6)
            buy_total += buy
            sell_total += sell
            points.append(ForeignFlowPoint(time=day.isoformat(), buy_value=buy, sell_value=sell, net_value=buy - sell))
        scored: list[tuple[float, Stock]] = []
        for stock in STOCKS:
            rng = random.Random(_seed_for(self._seed, "foreign-sym", stock.symbol, self._today.isoformat()))
            cap_w = math.sqrt(stock.base_price * stock.shares_m)
            scored.append((rng.gauss(0, 1) * cap_w * 1.6e9, stock))
        scored.sort(key=lambda x: x[0], reverse=True)
        top_buy = [SymbolFlow(symbol=s.symbol, name=s.name, net_value=round(v, -6)) for v, s in scored[:5] if v > 0]
        top_sell = [SymbolFlow(symbol=s.symbol, name=s.name, net_value=round(v, -6)) for v, s in scored[-5:][::-1] if v < 0]
        return ForeignFlow(points=points, total_net_value=buy_total - sell_total, buy_value=buy_total,
                           sell_value=sell_total, top_buy=top_buy, top_sell=top_sell)

    async def foreign_flow(self) -> Envelope[ForeignFlow]:
        with self._lock:
            ts = now_utc()
            data = self._foreign_unlocked(ts)
        return envelope(data, source="demo", fetched_at=ts, demo=True)

    def _sectors_unlocked(self, ts: datetime) -> list[SectorPerf]:
        groups: dict[str, list[Stock]] = {}
        for stock in STOCKS:
            groups.setdefault(stock.sector, []).append(stock)
        total_cap = sum(self._price[s.symbol] * s.shares_m for s in STOCKS) or 1.0
        out: list[SectorPerf] = []
        for slug, members in groups.items():
            cap = sum(self._price[s.symbol] * s.shares_m for s in members) * 1_000_000
            value = sum(self._price[s.symbol] * self._volume[s.symbol] for s in members)
            w_chg = sum(self._change(s.symbol)[1] * self._price[s.symbol] * s.shares_m for s in members) / (cap / 1_000_000 or 1.0)
            adv = sum(1 for s in members if self._change(s.symbol)[1] > 0.05)
            dec = sum(1 for s in members if self._change(s.symbol)[1] < -0.05)
            out.append(SectorPerf(
                slug=slug, name=SECTORS.get(slug, slug), change_pct=round(w_chg, 2), market_cap=round(cap, 0),
                value=round(value, 0), weight=round(cap / 1_000_000 / total_cap, 4), constituents=len(members),
                advance=adv, decline=dec, unchanged=len(members) - adv - dec,
            ))
        out.sort(key=lambda s: s.market_cap, reverse=True)
        return out

    async def sectors(self) -> Envelope[list[SectorPerf]]:
        with self._lock:
            ts = now_utc()
            data = self._sectors_unlocked(ts)
        return envelope(data, source="demo", fetched_at=ts, demo=True)

    async def overview(self) -> Envelope[MarketOverview]:
        with self._lock:
            self._tick()
            ts = now_utc()
            indices = [self._index_quote(sym, ts) for sym in INDEX_SYMBOLS]
            breadth = self._breadth_unlocked(ts)
            foreign = self._foreign_unlocked(ts)
            sectors = self._sectors_unlocked(ts)
            stocks_quotes = [self._stock_quote(s, ts) for s in STOCKS]
            liquidity = Liquidity(
                total_value=round(sum(q.value or 0 for q in stocks_quotes), 0),
                total_volume=sum(q.volume for q in stocks_quotes),
            )
            ranked = sorted(stocks_quotes, key=lambda q: q.change_pct, reverse=True)
            top_gainers = ranked[:5]
            top_losers = sorted(stocks_quotes, key=lambda q: q.change_pct)[:5]
            data = MarketOverview(indices=indices, breadth=breadth, foreign=foreign, sectors=sectors,
                                  liquidity=liquidity, top_gainers=top_gainers, top_losers=top_losers)
        return envelope(data, source="demo", fetched_at=ts, demo=True)

    async def search_symbols(self, query: str) -> Envelope[list[SymbolInfo]]:
        ts = now_utc()
        q = _normalize(query.strip())
        universe: list[SymbolInfo] = [
            SymbolInfo(symbol=sym, name=INDEX_NAMES[sym], exchange=INDEX_REFS[sym][1], sector=None, is_index=True)
            for sym in INDEX_SYMBOLS
        ] + [
            SymbolInfo(symbol=s.symbol, name=s.name, exchange=s.exchange, sector=SECTORS.get(s.sector), is_index=False)
            for s in STOCKS
        ]
        if not q:
            results = universe[:20]
        else:
            scored: list[tuple[int, SymbolInfo]] = []
            for item in universe:
                sym = item.symbol.lower()
                name = _normalize(item.name)
                if sym.startswith(q):
                    scored.append((0, item))
                elif q in sym:
                    scored.append((1, item))
                elif name.startswith(q):
                    scored.append((2, item))
                elif q in name:
                    scored.append((3, item))
            scored.sort(key=lambda x: (x[0], x[1].symbol))
            results = [item for _, item in scored[:20]]
        return envelope(results, source="demo", fetched_at=ts, demo=True)
