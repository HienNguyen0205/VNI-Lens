"""Live data through vnstock 6.x (per-source Open API keys, community edition).

vnstock 6 is imported lazily. Each logical route has an ordered list of supporting
sources; the configured sources (keys present in the process environment, injected by the
Tauri keychain layer) are tried in preference order. Missing keys or failing sources fall
through to the next one and the skipped sources are recorded in ``meta.note``.

Notes on vnstock 6 (Dec 2026):
- v5 (KBS, single community key) was retired 2026-11-10; KBS is not a v6 source.
- No news route exists in v6; corporate events are returned as ``kind="event"`` items.
- All calls use ``compat="v6"``: unified column names, equity prices in thousand VND,
  percentage points in percent columns. We convert equity prices to VND here so the
  frontend only ever deals with VND for stocks and index points for indices.
"""

from __future__ import annotations

import asyncio
import importlib.metadata
import math
import os
import threading
import time
import unicodedata
from datetime import date, datetime, timedelta, timezone
from typing import Any, Callable, Iterable, Optional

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
from .base import INDEX_NAMES, INDEX_SYMBOLS, MarketDataProvider, ProviderError, now_utc

SOURCE_KEY_ENV: dict[str, tuple[str, ...]] = {
    "fhsc": ("FHSC_API_KEY",),
    "ssi": ("SSI_API_KEY", "SSI_API_SECRET"),
    "dnse": ("DNSE_API_KEY", "DNSE_API_SECRET"),
    "tcbs": ("TCBS_API_KEY",),
}

ROUTE_SOURCES: dict[str, tuple[str, ...]] = {
    "equity_quote": ("fhsc", "tcbs"),
    "index_quote": ("fhsc", "ssi", "dnse"),
    "ohlcv": ("fhsc", "ssi", "dnse", "tcbs"),
    "order_book": ("fhsc", "dnse", "tcbs"),
    "breadth": ("fhsc",),
    "index_foreign_flow": ("fhsc", "ssi"),
    "screener": ("fhsc",),
    "summary": ("fhsc",),
    "ratio": ("fhsc",),
    "events": ("fhsc", "ssi"),
    "equity_list": ("ssi", "dnse"),
}

KEY_ERROR_CODES = ("AUTH_KEY_INVALID", "KEY_POLICY_BLOCKED")

SECTOR_NAMES: dict[str, str] = {
    "banks": "Ngân hàng",
    "securities": "Chứng khoán",
    "real_estate": "Bất động sản",
    "real-estate": "Bất động sản",
    "technology": "Công nghệ",
    "consumer": "Tiêu dùng",
    "materials": "Thép & VLXD",
    "energy": "Năng lượng",
    "healthcare": "Y tế",
    "logistics": "Hàng không & Logistics",
    "agri": "Thủy sản & Nông nghiệp",
    "food": "Thực phẩm",
    "utilities": "Tiện ích",
    "financials": "Tài chính",
    "industrials": "Công nghiệp",
    "telecom": "Viễn thông",
}

OHLCV_INTERVALS = {"1D", "1W", "1M", "1H", "15m", "5m", "30m", "1m"}


# --------------------------------------------------------------------------- value helpers
def _num(value: Any) -> Optional[float]:
    if value is None:
        return None
    try:
        f = float(value)
    except (TypeError, ValueError):
        return None
    if math.isnan(f) or math.isinf(f):
        return None
    return f


def _int(value: Any, default: int = 0) -> int:
    f = _num(value)
    return default if f is None else int(round(f))


def _clean_str(value: Any) -> Optional[str]:
    if value is None:
        return None
    if isinstance(value, float) and math.isnan(value):
        return None
    s = str(value).strip()
    return s or None


def _to_datetime(value: Any) -> Optional[datetime]:
    if value is None:
        return None
    if isinstance(value, datetime):
        dt = value
    elif isinstance(value, date):
        dt = datetime(value.year, value.month, value.day, tzinfo=timezone.utc)
    elif hasattr(value, "to_pydatetime"):
        try:
            dt = value.to_pydatetime()
        except Exception:
            return None
    else:
        s = str(value).strip()
        if not s:
            return None
        try:
            dt = datetime.fromisoformat(s.replace("Z", "+00:00"))
        except ValueError:
            return None
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=timezone.utc)
    return dt.astimezone(timezone.utc)


def _to_unix(value: Any) -> Optional[int]:
    dt = _to_datetime(value)
    return int(dt.timestamp()) if dt else None


def _normalize(text: str) -> str:
    text = unicodedata.normalize("NFD", text.lower())
    return "".join(ch for ch in text if unicodedata.category(ch) != "Mn")


def _px_to_vnd(value: Any) -> Optional[float]:
    v = _num(value)
    return None if v is None else v * 1000.0


def _dig(row: dict[str, Any], *names: str) -> Any:
    for n in names:
        if n in row and row[n] is not None:
            v = row[n]
            if isinstance(v, float) and math.isnan(v):
                continue
            return v
    return None


def _records(df: Any) -> list[dict[str, Any]]:
    if df is None:
        return []
    if isinstance(df, list):
        return df
    try:
        if getattr(df, "empty", False):
            return []
        return df.to_dict(orient="records")
    except Exception:
        return []


# --------------------------------------------------------------------------- mappers (pure)
def quote_from_row(row: dict[str, Any], symbol: str, *, is_index: bool, ts: datetime) -> Optional[Quote]:
    sym = (_clean_str(row.get("symbol")) or symbol).upper()
    if is_index:
        ref = _num(_dig(row, "reference_price"))
        price = _num(_dig(row, "close", "price"))
        if price is None:
            price = ref
        if price is None:
            return None
        change = _num(_dig(row, "price_change"))
        if change is None:
            change = (price - ref) if ref is not None else 0.0
        change_pct = _num(_dig(row, "price_change_percent"))
        if change_pct is None:
            change_pct = (change / ref * 100.0) if ref else 0.0
        updated = _to_datetime(row.get("time")) or ts
        return Quote(
            symbol=sym,
            name=INDEX_NAMES.get(sym, sym),
            exchange=_clean_str(row.get("exchange")) or "HOSE",
            price=round(price, 2),
            change=round(change, 2),
            change_pct=round(change_pct, 3),
            volume=_int(_dig(row, "total_volume", "matched_volume", "volume")),
            value=_num(_dig(row, "matched_value", "total_value", "block_value")),
            open=None,
            high=_num(row.get("high")),
            low=_num(row.get("low")),
            reference_price=ref,
            ceiling=None,
            floor=None,
            updated_at=updated,
            is_index=True,
            advance=_int(row.get("advance_count"), 0),
            decline=_int(row.get("decline_count"), 0),
            unchanged=_int(row.get("unchanged_count"), 0),
        )
    ref = _px_to_vnd(_dig(row, "reference_price"))
    price = _px_to_vnd(_dig(row, "close", "price", "last_price"))
    if price is None:
        price = ref
    if price is None:
        return None
    change = _px_to_vnd(row.get("price_change"))
    if change is None:
        change = (price - ref) if ref is not None else 0.0
    change_pct = _num(row.get("price_change_percent"))
    if change_pct is None:
        change_pct = (change / ref * 100.0) if ref else 0.0
    updated = _to_datetime(row.get("time")) or ts
    return Quote(
        symbol=sym,
        name=None,
        exchange=_clean_str(row.get("exchange")),
        price=round(price, 2),
        change=round(change, 2),
        change_pct=round(change_pct, 3),
        volume=_int(_dig(row, "total_volume", "volume")),
        value=_num(_dig(row, "total_value", "value")),
        open=_px_to_vnd(row.get("open")),
        high=_px_to_vnd(row.get("high")),
        low=_px_to_vnd(row.get("low")),
        reference_price=ref,
        ceiling=_px_to_vnd(row.get("ceiling_price")),
        floor=_px_to_vnd(row.get("floor_price")),
        updated_at=updated,
        is_index=False,
    )


def bars_from_df(df: Any, *, is_index: bool) -> list[OhlcvBar]:
    bars: list[OhlcvBar] = []
    for row in _records(df):
        t = _to_unix(row.get("time"))
        o = _num(row.get("open"))
        h = _num(row.get("high"))
        l = _num(row.get("low"))
        c = _num(row.get("close"))
        if t is None or None in (o, h, l, c):
            continue
        mult = 1.0 if is_index else 1000.0
        bars.append(OhlcvBar(
            time=t,
            open=round(o * mult, 2),
            high=round(h * mult, 2),
            low=round(l * mult, 2),
            close=round(c * mult, 2),
            volume=_int(row.get("volume")),
        ))
    bars.sort(key=lambda b: b.time)
    return bars


def order_book_from_df(df: Any, symbol: str) -> OrderBook:
    rows = _records(df)
    if not rows:
        return OrderBook(symbol=symbol)
    row = rows[0]
    bids: list[PriceLevel] = []
    asks: list[PriceLevel] = []
    for i in (1, 2, 3):
        bp = _px_to_vnd(row.get(f"bid_price_{i}"))
        bv = _int(row.get(f"bid_volume_{i}"))
        if bp is not None and bp > 0:
            bids.append(PriceLevel(price=bp, volume=bv))
        ap = _px_to_vnd(row.get(f"ask_price_{i}"))
        av = _int(row.get(f"ask_volume_{i}"))
        if ap is not None and ap > 0:
            asks.append(PriceLevel(price=ap, volume=av))
    total_bid = _int(row.get("total_bid_volume"), sum(b.volume for b in bids))
    total_ask = _int(row.get("total_ask_volume"), sum(a.volume for a in asks))
    return OrderBook(symbol=symbol, bids=bids, asks=asks, total_bid_volume=total_bid, total_ask_volume=total_ask)


def financials_from_frames(symbol: str, summary_df: Any, ratio_df: Any, ts: datetime) -> Financials:
    summary_rows = _records(summary_df)
    summary = summary_rows[0] if summary_rows else {}
    ratio_rows = _records(ratio_df)

    def _period_key(r: dict[str, Any]) -> tuple[int, int]:
        return (_int(r.get("year")), _int(r.get("quarter")))

    history: list[FinancialPeriod] = []
    ratio_rows_sorted = sorted([r for r in ratio_rows if _num(r.get("year")) is not None], key=_period_key)
    eps_by_period: dict[tuple[int, int], float] = {}
    for r in ratio_rows_sorted:
        eps = _num(r.get("eps"))
        if eps is not None:
            eps_by_period[_period_key(r)] = eps
    for r in ratio_rows_sorted[-8:]:
        year, quarter = _period_key(r)
        period = f"{year}" if quarter in (0, 4) else f"{year}-Q{quarter}"
        eps = _num(r.get("eps"))
        prior = eps_by_period.get((year - 1, quarter))
        profit_growth = round((eps / prior - 1.0) * 100.0, 2) if eps is not None and prior not in (None, 0) else None
        history.append(FinancialPeriod(
            period=period,
            pe=_num(r.get("pe")),
            pb=_num(r.get("pb")),
            roe=_num(r.get("roe")),
            roa=_num(r.get("roa")),
            eps=eps,
            revenue=None,
            net_profit=None,
            revenue_growth=None,
            profit_growth=profit_growth,
        ))
    def latest_ratio(key: str) -> Optional[float]:
        for r in reversed(ratio_rows_sorted):
            v = _num(r.get(key))
            if v is not None:
                return v
        return None

    def pick(key: str) -> Optional[float]:
        v = _num(summary.get(key))
        return v if v is not None else latest_ratio(key)

    metrics = FinancialMetrics(
        pe=pick("pe"),
        pb=pick("pb"),
        ps=latest_ratio("ps") if latest_ratio("ps") is not None else _num(summary.get("ps")),
        roe=pick("roe"),
        roa=pick("roa"),
        eps=pick("eps"),
        dividend_yield=_num(summary.get("dividend_yield")),
        debt_to_equity=latest_ratio("liabilities_to_equity"),
        gross_margin=_num(summary.get("gross_margin")),
        net_margin=_num(summary.get("net_margin")),
        market_cap=pick("market_cap"),
        revenue_growth=None,
        profit_growth=history[-1].profit_growth if history else None,
        industry_pe=_num(summary.get("industry_pe")),
        industry_pb=_num(summary.get("industry_pb")),
    )
    period = history[-1].period if history else None
    return Financials(symbol=symbol, period=period, metrics=metrics, history=history, updated_at=ts)


def events_to_news(symbol: str, df: Any, ts: datetime, *, limit: int = 12) -> list[NewsItem]:
    items: list[NewsItem] = []
    for i, row in enumerate(_records(df)):
        title = _clean_str(_dig(row, "event_title", "event_type"))
        if not title:
            continue
        summary = _clean_str(_dig(row, "ratio_text", "event_type")) or ""
        published = (_to_datetime(_dig(row, "issue_date", "ex_right_date", "record_date", "payment_date"))) or ts
        items.append(NewsItem(
            id=f"{symbol}-event-{i}",
            title=title,
            summary=summary,
            published_at=published,
            source="Sự kiện doanh nghiệp",
            url=None,
            kind="event",
            sentiment=None,
        ))
    items.sort(key=lambda n: n.published_at, reverse=True)
    return items[:limit]


def screener_quotes(df: Any, ts: datetime) -> list[Quote]:
    out: list[Quote] = []
    for row in _records(df):
        sym = _clean_str(row.get("symbol"))
        price = _px_to_vnd(_dig(row, "close", "price"))
        if not sym or price is None:
            continue
        change_pct = _num(row.get("price_change_percent")) or 0.0
        change = price * change_pct / (100.0 + change_pct) if change_pct != -100 else 0.0
        out.append(Quote(
            symbol=sym.upper(),
            name=_clean_str(row.get("name")),
            exchange=_clean_str(row.get("exchange")),
            price=round(price, 2),
            change=round(change, 2),
            change_pct=round(change_pct, 3),
            volume=_int(row.get("total_volume")),
            value=_num(row.get("total_value")),
            updated_at=ts,
            is_index=False,
        ))
    return out


def sectors_from_screener(df: Any) -> list[SectorPerf]:
    groups: dict[str, list[dict[str, Any]]] = {}
    for row in _records(df):
        slug = _clean_str(row.get("sector_slug")) or "other"
        groups.setdefault(slug, []).append(row)
    total_cap = 0.0
    cap_by_group: dict[str, float] = {}
    for slug, rows in groups.items():
        cap = sum(_num(r.get("market_cap")) or 0.0 for r in rows)
        cap_by_group[slug] = cap
        total_cap += cap
    out: list[SectorPerf] = []
    for slug, rows in groups.items():
        cap = cap_by_group[slug]
        adv = dec = unch = 0
        weighted = 0.0
        for r in rows:
            chg = _num(r.get("price_change_percent")) or 0.0
            rcap = _num(r.get("market_cap")) or 0.0
            weighted += chg * rcap
            if chg > 0.05:
                adv += 1
            elif chg < -0.05:
                dec += 1
            else:
                unch += 1
        out.append(SectorPerf(
            slug=slug,
            name=SECTOR_NAMES.get(slug, slug.replace("_", " ").replace("-", " ").title()),
            change_pct=round(weighted / cap, 3) if cap else 0.0,
            market_cap=round(cap, 0),
            value=round(sum(_num(r.get("total_value")) or 0.0 for r in rows), 0),
            weight=round(cap / total_cap, 4) if total_cap else 0.0,
            constituents=len(rows),
            advance=adv,
            decline=dec,
            unchanged=unch,
        ))
    out.sort(key=lambda s: s.market_cap, reverse=True)
    return out


def symbol_flows_from_screener(df: Any) -> tuple[list[SymbolFlow], list[SymbolFlow]]:
    rows = [r for r in _records(df) if _num(r.get("foreign_net_value")) is not None]
    ranked = sorted(rows, key=lambda r: float(r.get("foreign_net_value") or 0.0), reverse=True)
    top_buy = [SymbolFlow(symbol=str(r.get("symbol", "")).upper(), name=_clean_str(r.get("name")),
                          net_value=float(r.get("foreign_net_value") or 0.0)) for r in ranked[:5]]
    top_sell = [SymbolFlow(symbol=str(r.get("symbol", "")).upper(), name=_clean_str(r.get("name")),
                           net_value=float(r.get("foreign_net_value") or 0.0)) for r in reversed(ranked[-5:])]
    return [s for s in top_buy if s.net_value > 0], [s for s in top_sell if s.net_value < 0]


def foreign_points_from_df(df: Any) -> list[ForeignFlowPoint]:
    points: list[ForeignFlowPoint] = []
    for row in _records(df):
        dt = _to_datetime(row.get("time"))
        if dt is None:
            continue
        buy = _num(row.get("foreign_buy_value")) or 0.0
        sell = _num(row.get("foreign_sell_value")) or 0.0
        net = _num(row.get("foreign_net_value"))
        if net is None:
            net = buy - sell
        points.append(ForeignFlowPoint(time=dt.date().isoformat(), buy_value=buy, sell_value=sell, net_value=net))
    points.sort(key=lambda p: p.time)
    return points


def breadth_from_df(df: Any, ts: datetime) -> Optional[MarketBreadth]:
    rows = _records(df)
    if not rows:
        return None
    r = rows[0]
    adv = _int(r.get("advance_count"))
    dec = _int(r.get("decline_count"))
    unch = _int(r.get("unchanged_count"))
    total = _int(r.get("constituent_count"), adv + dec + unch) or (adv + dec + unch)
    return MarketBreadth(
        as_of=_to_datetime(r.get("time")) or ts,
        advance=adv,
        decline=dec,
        unchanged=unch,
        ceiling=_int(r.get("limit_up_count")),
        floor=_int(r.get("limit_down_count")),
        total=total,
    )


# --------------------------------------------------------------------------- provider
class VnstockProvider(MarketDataProvider):
    name = "vnstock"
    demo = False

    def __init__(self, prefs: Optional[Iterable[str]] = None) -> None:
        import vnstock  # lazy: only needed in real mode

        self._vn = vnstock
        try:
            self._version = importlib.metadata.version("vnstock")
        except Exception:
            self._version = getattr(vnstock, "__version__", None)
        raw_prefs = prefs if prefs is not None else os.getenv("VN_COPILOT_SOURCES", "fhsc,ssi,dnse,tcbs").split(",")
        self._prefs = [s.strip().lower() for s in raw_prefs if s.strip() and s.strip().lower() in SOURCE_KEY_ENV]
        self._configured = [s for s in self._prefs if all(os.getenv(k) for k in SOURCE_KEY_ENV[s])]
        self._lock = threading.Lock()
        self._screener_cache: Optional[tuple[float, Any, str, str]] = None  # (expires, df, source, note)

    # ------------------------------------------------------------------ health / routing
    def _source_status(self) -> list[SourceStatus]:
        pref_set = set(self._prefs)
        return [SourceStatus(id=s, configured=s in self._configured, preferred=s in pref_set) for s in ("fhsc", "ssi", "dnse", "tcbs")]

    async def health(self) -> Health:
        notes: list[str] = []
        if not self._configured:
            notes.append(
                "Chưa cấu hình khoá Open API nguồn dữ liệu (FHSC_API_KEY, SSI_API_KEY/SSI_API_SECRET, "
                "DNSE_API_KEY/DNSE_API_SECRET hoặc TCBS_API_KEY). Mở Cài đặt để thêm khoá hoặc bật chế độ demo."
            )
        notes.append("vnstock 6 không còn nguồn KBS và chưa có API tin tức; tab Tin tức hiển thị sự kiện doanh nghiệp.")
        return Health(
            status="ok",
            version=__version__,
            demo=False,
            active_source=self._configured[0] if self._configured else "none",
            sources=self._source_status(),
            vnstock_version=self._version,
            notes=notes,
        )

    def _candidates(self, route: str) -> list[str]:
        allowed = ROUTE_SOURCES[route]
        ordered = [s for s in self._prefs if s in allowed and s in self._configured]
        if not ordered:
            raise ProviderError(
                "NO_SOURCE_KEYS",
                f"Chưa có nguồn khả dụng cho {route}. Cần khoá Open API của một trong: {', '.join(allowed)}.",
                status=503,
            )
        return ordered

    @staticmethod
    def _classify(exc: Exception) -> str:
        name = type(exc).__name__.lower()
        code = str(getattr(exc, "code", "") or "").upper()
        kind = str(getattr(exc, "kind", "") or "").lower()
        context = getattr(exc, "context", None)
        context = context if isinstance(context, dict) else {}
        source_code = str(context.get("source_code", "") or "").upper()
        status = context.get("http_status")
        if kind == "policy" or "policy" in name or "POLICY" in code:
            return "policy"
        if (
            kind == "auth"
            or "auth" in name
            or "credential" in name
            or "credential" in code
            or "AUTH" in source_code
            or status in (401, 403)
        ):
            return "credential"
        if kind == "rate_limit" or "ratelimit" in name or "rate_limit" in code:
            return "rate_limit"
        if kind == "input" or "input" in name or code.startswith("VNSTOCK_INPUT"):
            return "input"
        return "other"

    def _run(self, route: str, fn: Callable[[str], Any]) -> tuple[Any, str, str]:
        """Run ``fn(source)`` over candidate sources. Returns (result, source, note)."""
        skipped: list[str] = []
        failed_sources: list[str] = []
        last_err: Optional[Exception] = None
        last_kind = "other"
        for source in self._candidates(route):
            try:
                result = fn(source)
                note = f"nguồn: {source}" + (f"; bỏ qua: {', '.join(skipped)}" if skipped else "")
                return result, source, note
            except ProviderError:
                raise
            except Exception as exc:  # noqa: BLE001 - upstream errors are mapped below
                kind = self._classify(exc)
                if kind == "input":
                    raise ProviderError("UPSTREAM_BAD_REQUEST", str(exc)[:300], status=400) from exc
                skipped.append(f"{source}({kind})")
                failed_sources.append(source)
                last_err, last_kind = exc, kind
        detail = str(last_err)[:250] if last_err else "không rõ"
        names = ", ".join(failed_sources) or "nguồn dữ liệu"
        if last_kind == "policy":
            raise ProviderError(
                "KEY_POLICY_BLOCKED",
                f"Khoá hoặc request của nguồn {names} bị vnstock từ chối theo chính sách ({detail}). "
                "Khoá tài khoản vnstocks.com (dạng vnstock_...) không dùng được làm khoá nguồn dữ liệu; "
                "hãy tạo khoá Open API riêng của nguồn (với FHSC: invest.fhsc.com.vn/quan-ly-api) "
                "rồi lưu lại trong Cài đặt.",
                status=400,
            )
        if last_kind == "credential":
            raise ProviderError(
                "AUTH_KEY_INVALID",
                f"Nguồn {names} từ chối khoá hoặc khoá không hợp lệ ({detail}). "
                "Kiểm tra lại khoá trong Cài đặt (với FHSC: tạo API Key tại invest.fhsc.com.vn/quan-ly-api).",
                status=401,
            )
        raise ProviderError(
            "UPSTREAM_ERROR",
            f"Tất cả nguồn lỗi cho {route}: {detail}",
            status=502,
            retryable=True,
        )

    async def _arun(self, route: str, fn: Callable[[str], Any]) -> tuple[Any, str, str]:
        return await asyncio.to_thread(self._run, route, fn)

    def _market(self, source: str) -> Any:
        return self._vn.Market(source)

    # ------------------------------------------------------------------ endpoints
    async def quotes(self, symbols: list[str]) -> Envelope[list[Quote]]:
        wanted = [s.strip().upper() for s in symbols if s.strip()]
        if not wanted:
            raise ProviderError("EMPTY_SYMBOLS", "Cần ít nhất một mã", status=400)
        ts = now_utc()
        quotes: list[Quote] = []
        sources_used: set[str] = set()
        skipped: list[str] = []
        last_err: Optional[ProviderError] = None
        index_syms = [s for s in wanted if s in INDEX_NAMES]
        equity_syms = [s for s in wanted if s not in INDEX_NAMES]
        # One stale/unknown ticker must not blank the whole watchlist: skip failures when
        # other symbols succeed, and only raise if nothing could be fetched.
        for sym in equity_syms:
            try:
                df, src, _ = await self._arun("equity_quote", lambda s, sym=sym: self._market(s).equity(sym).quote(compat="v6"))
                rows = _records(df)
                # pick the row of the requested symbol when the source returns several
                row = next((r for r in rows if str(r.get("symbol", "")).upper() == sym), rows[0] if rows else None)
                q = quote_from_row(row, sym, is_index=False, ts=ts) if row is not None else None
                if q is None:
                    raise ProviderError("NOT_FOUND", f"Không có dữ liệu bảng giá cho {sym}", status=404)
            except ProviderError as exc:
                skipped.append(sym)
                last_err = exc
                continue
            quotes.append(q)
            sources_used.add(src)
        for idx in index_syms:
            try:
                df, src, _ = await self._arun("index_quote", lambda s, idx=idx: self._market(s).index(idx).quote(compat="v6"))
                rows = _records(df)
                if not rows:
                    continue
                row = next((r for r in rows if str(r.get("symbol", "")).upper() in (idx, idx.replace("INDEX", ""))), rows[0])
                q = quote_from_row(row, idx, is_index=True, ts=ts)
            except ProviderError as exc:
                skipped.append(idx)
                last_err = exc
                continue
            if q is not None:
                quotes.append(q)
                sources_used.add(src)
        if not quotes:
            if last_err is not None:
                raise last_err
            raise ProviderError("NOT_FOUND", "Không có dữ liệu cho các mã đã yêu cầu", status=404)
        # preserve request order
        order = {s: i for i, s in enumerate(wanted)}
        quotes.sort(key=lambda q: order.get(q.symbol, 999))
        note = "giá cổ phiếu đã quy đổi sang VND"
        if skipped:
            note += f"; bỏ qua: {', '.join(skipped)}"
        return envelope(quotes, source="+".join(sorted(sources_used)) or "vnstock", fetched_at=ts, note=note)

    async def ohlcv(self, symbol: str, interval: str, limit: int) -> Envelope[OhlcvSeries]:
        sym = symbol.strip().upper()
        iv = interval
        if iv.upper() in ("1D", "1W", "1M", "1H") and iv not in OHLCV_INTERVALS:
            iv = iv.upper()
        if iv not in OHLCV_INTERVALS:
            raise ProviderError("UNSUPPORTED_INTERVAL", f"Khung thời gian không hỗ trợ: {interval}", status=400)
        limit = max(1, min(limit, 2000))
        is_index = sym in INDEX_NAMES
        ts = now_utc()

        def call(source: str) -> Any:
            asset = self._market(source).index(sym) if is_index else self._market(source).equity(sym)
            return asset.ohlcv(interval=iv, length=f"{limit}b", compat="v6")

        df, src, _ = await self._arun("ohlcv", call)
        bars = bars_from_df(df, is_index=is_index)
        if not bars:
            raise ProviderError("NOT_FOUND", f"Không có dữ liệu nến cho {sym}", status=404)
        bars = bars[-limit:]
        return envelope(OhlcvSeries(symbol=sym, interval=iv, bars=bars), source=src, fetched_at=ts,
                        note="giá cổ phiếu tính bằng VND; nến ngày đã điều chỉnh sự kiện quyền")

    async def order_book(self, symbol: str) -> Envelope[OrderBook]:
        sym = symbol.strip().upper()
        ts = now_utc()
        df, src, _ = await self._arun("order_book", lambda s: self._market(s).equity(sym).order_book(compat="v6"))
        return envelope(order_book_from_df(df, sym), source=src, fetched_at=ts)

    async def financials(self, symbol: str) -> Envelope[Financials]:
        sym = symbol.strip().upper()
        ts = now_utc()
        notes: list[str] = []
        summary_df = None
        ratio_df = None
        key_err: Optional[ProviderError] = None
        try:
            summary_df, src, _ = await self._arun("summary", lambda s: self._market(s).equity(sym).summary(compat="v6"))
        except ProviderError as exc:
            notes.append(f"summary: {exc.code}")
            if exc.code in KEY_ERROR_CODES:
                key_err = exc
        try:
            ratio_df, src, _ = await self._arun("ratio", lambda s: self._vn.Fundamental(s).equity(sym).ratio(compat="v6"))
        except ProviderError as exc:
            notes.append(f"ratio: {exc.code}")
            if exc.code in KEY_ERROR_CODES and key_err is None:
                key_err = exc
        if summary_df is None and ratio_df is None:
            if key_err is not None:
                raise key_err
            raise ProviderError("NO_SOURCE_KEYS", "Không lấy được dữ liệu cơ bản (cần nguồn fhsc).", status=503)
        data = financials_from_frames(sym, summary_df, ratio_df, ts)
        if data.metrics.revenue_growth is None:
            notes.append("tăng trưởng doanh thu không có trong nguồn; tăng trưởng LN ước tính từ EPS")
        return envelope(data, source="fhsc", fetched_at=ts, note="; ".join(notes) or None)

    async def news(self, symbol: str, limit: int) -> Envelope[list[NewsItem]]:
        sym = symbol.strip().upper()
        ts = now_utc()
        try:
            df, src, _ = await self._arun(
                "events",
                lambda s: self._vn.Reference(s).company(sym).events(compat="v6"),
            )
            items = events_to_news(sym, df, ts, limit=max(1, limit))
            note = "vnstock 6 chưa có API tin tức; hiển thị sự kiện doanh nghiệp (nguồn " + src + ")"
            return envelope(items, source=src, fetched_at=ts, note=note)
        except ProviderError as exc:
            if exc.code in ("UPSTREAM_BAD_REQUEST", *KEY_ERROR_CODES):
                raise
            return envelope([], source="vnstock", fetched_at=ts,
                            note="vnstock 6 chưa có API tin tức và không lấy được sự kiện doanh nghiệp")

    async def breadth(self) -> Envelope[MarketBreadth]:
        ts = now_utc()
        df, src, _ = await self._arun("breadth", lambda s: self._market(s).index("VNINDEX").breadth(compat="v6"))
        data = breadth_from_df(df, ts)
        if data is None:
            raise ProviderError("NOT_FOUND", "Không có dữ liệu độ rộng thị trường", status=404)
        return envelope(data, source=src, fetched_at=ts)

    async def _screener(self) -> tuple[Any, str, str]:
        with self._lock:
            cached = self._screener_cache
            if cached and cached[0] > time.monotonic():
                return cached[1], cached[2], cached[3]
        df, src, note = await self._arun("screener", lambda s: self._market(s).equity.screener(compat="v6"))
        with self._lock:
            self._screener_cache = (time.monotonic() + 30.0, df, src, note)
        return df, src, note

    async def foreign_flow(self) -> Envelope[ForeignFlow]:
        ts = now_utc()
        notes: list[str] = []
        points: list[ForeignFlowPoint] = []
        src_used = "vnstock"
        key_err: Optional[ProviderError] = None
        try:
            df, src, _ = await self._arun(
                "index_foreign_flow",
                lambda s: self._market(s).index("VNINDEX").foreign_flow(limit=10, compat="v6"),
            )
            points = foreign_points_from_df(df)
            src_used = src
        except ProviderError as exc:
            notes.append(f"khối ngoại chỉ số: {exc.code}")
            if exc.code in KEY_ERROR_CODES:
                key_err = exc
        top_buy: list[SymbolFlow] = []
        top_sell: list[SymbolFlow] = []
        try:
            sdf, ssrc, _ = await self._screener()
            top_buy, top_sell = symbol_flows_from_screener(sdf)
            src_used = src_used if src_used != "vnstock" else ssrc
        except ProviderError as exc:
            notes.append(f"top khối ngoại: {exc.code}")
            if exc.code in KEY_ERROR_CODES and key_err is None:
                key_err = exc
        if not points and not top_buy and not top_sell and key_err is not None:
            raise key_err
        buy = sum(p.buy_value for p in points)
        sell = sum(p.sell_value for p in points)
        net = sum(p.net_value for p in points)
        data = ForeignFlow(points=points, total_net_value=net, buy_value=buy, sell_value=sell,
                           top_buy=top_buy, top_sell=top_sell)
        return envelope(data, source=src_used, fetched_at=ts, note="; ".join(notes) or None)

    async def sectors(self) -> Envelope[list[SectorPerf]]:
        ts = now_utc()
        df, src, _ = await self._screener()
        return envelope(sectors_from_screener(df), source=src, fetched_at=ts)

    async def overview(self) -> Envelope[MarketOverview]:
        ts = now_utc()
        notes: list[str] = []
        indices: list[Quote] = []
        key_err: Optional[ProviderError] = None
        try:
            env = await self.quotes(list(INDEX_SYMBOLS))
            indices = env.data
        except ProviderError as exc:
            notes.append(f"chỉ số: {exc.code}")
            if exc.code in KEY_ERROR_CODES:
                key_err = exc
        try:
            breadth_env = await self.breadth()
            breadth = breadth_env.data
        except ProviderError as exc:
            notes.append(f"độ rộng: {exc.code}")
            if exc.code in KEY_ERROR_CODES and key_err is None:
                key_err = exc
            breadth = MarketBreadth(as_of=ts)
        foreign_env = await self.foreign_flow()
        screener_df = None
        src = "vnstock"
        try:
            screener_df, src, _ = await self._screener()
        except ProviderError as exc:
            notes.append(f"screener: {exc.code}")
            if exc.code in KEY_ERROR_CODES and key_err is None:
                key_err = exc
        sectors = sectors_from_screener(screener_df) if screener_df is not None else []
        quotes_all = screener_quotes(screener_df, ts) if screener_df is not None else []
        liquidity = Liquidity(
            total_value=sum(q.value or 0.0 for q in quotes_all),
            total_volume=sum(q.volume for q in quotes_all),
        )
        ranked = sorted(quotes_all, key=lambda q: q.change_pct, reverse=True)
        data = MarketOverview(
            indices=indices,
            breadth=breadth,
            foreign=foreign_env.data,
            sectors=sectors,
            liquidity=liquidity,
            top_gainers=ranked[:5],
            top_losers=sorted(quotes_all, key=lambda q: q.change_pct)[:5],
        )
        if breadth.total == 0 and not quotes_all:
            if key_err is not None:
                raise key_err
            raise ProviderError("NO_SOURCE_KEYS", "Chưa có nguồn dữ liệu khả dụng cho tổng quan thị trường.", status=503)
        if foreign_env.meta.note:
            notes.append(foreign_env.meta.note)
        return envelope(data, source=src, fetched_at=ts, note="; ".join(n for n in notes if n) or None)

    async def search_symbols(self, query: str) -> Envelope[list[SymbolInfo]]:
        ts = now_utc()
        universe: list[SymbolInfo] = [
            SymbolInfo(symbol=sym, name=INDEX_NAMES[sym], exchange="HOSE", sector=None, is_index=True)
            for sym in INDEX_SYMBOLS
        ]
        try:
            df, _, _ = await self._screener()
            for r in _records(df):
                sym = _clean_str(r.get("symbol"))
                if not sym:
                    continue
                slug = _clean_str(r.get("sector_slug"))
                universe.append(SymbolInfo(
                    symbol=sym.upper(),
                    name=_clean_str(r.get("name")) or sym.upper(),
                    exchange=_clean_str(r.get("exchange")),
                    sector=SECTOR_NAMES.get(slug or "", slug),
                    is_index=False,
                ))
        except ProviderError as exc:
            try:
                df, _, _ = await self._arun("equity_list", lambda s: self._vn.Reference(s).equity.list(compat="v6"))
                for r in _records(df):
                    sym = _clean_str(r.get("symbol"))
                    if sym:
                        universe.append(SymbolInfo(symbol=sym.upper(), name=_clean_str(r.get("name")) or sym.upper(),
                                                   exchange=_clean_str(r.get("exchange")), sector=None, is_index=False))
            except ProviderError as fallback_exc:
                if fallback_exc.code in KEY_ERROR_CODES:
                    raise
                if exc.code in KEY_ERROR_CODES:
                    raise exc from None
        q = _normalize(query.strip())
        if not q:
            return envelope(universe[:20], source="vnstock", fetched_at=ts)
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
        return envelope([item for _, item in scored[:20]], source="vnstock", fetched_at=ts)
