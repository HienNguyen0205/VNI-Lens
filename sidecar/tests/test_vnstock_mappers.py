"""Pure mapper tests for the vnstock provider. No network, no vnstock calls."""
from __future__ import annotations

import asyncio
from datetime import datetime, timezone

import pytest

from app.models import ForeignFlow, envelope
from app.providers.base import ProviderError, now_utc
from app.providers.vnstock_provider import (
    VnstockProvider,
    bars_from_df,
    breadth_from_df,
    events_to_news,
    financials_from_frames,
    foreign_points_from_df,
    order_book_from_df,
    quote_from_row,
    screener_quotes,
    sectors_from_screener,
    symbol_flows_from_screener,
)

TS = datetime(2026, 12, 18, 3, 0, tzinfo=timezone.utc)


class Frame:
    """Minimal stand-in for a pandas DataFrame."""

    def __init__(self, rows: list[dict]):
        self.rows = rows
        self.empty = not rows

    def to_dict(self, orient: str = "records"):
        assert orient == "records"
        return [dict(r) for r in self.rows]


def test_equity_quote_converts_thousand_vnd_to_vnd() -> None:
    row = {
        "symbol": "VCB", "exchange": "HOSE", "time": "2026-12-18T10:00:00+07:00",
        "reference_price": 92.0, "ceiling_price": 98.4, "floor_price": 85.6,
        "open": 92.5, "high": 93.5, "low": 91.8, "close": 93.2,
        "price_change": 1.2, "price_change_percent": 1.304, "total_volume": 1_234_500,
        "total_value": 114_000_000_000,
    }
    q = quote_from_row(row, "VCB", is_index=False, ts=TS)
    assert q is not None
    assert q.symbol == "VCB" and not q.is_index
    assert q.price == 93_200
    assert q.reference_price == 92_000
    assert q.ceiling == 98_400 and q.floor == 85_600
    assert q.change == 1_200
    assert q.change_pct == pytest.approx(1.304)
    assert q.volume == 1_234_500
    assert q.updated_at.astimezone(timezone.utc).hour == 3  # 10:00+07:00


def test_quote_falls_back_when_change_missing() -> None:
    row = {"symbol": "HPG", "reference_price": 27.6, "close": 28.1}
    q = quote_from_row(row, "HPG", is_index=False, ts=TS)
    assert q is not None
    assert q.price == 28_100
    assert q.change == 500
    assert q.change_pct == pytest.approx(500 / 27_600 * 100, abs=1e-3)
    assert q.updated_at == TS


def test_index_quote_keeps_points_and_breadth_counts() -> None:
    row = {
        "symbol": "VNINDEX", "time": "2026-12-18T14:45:00+07:00", "reference_price": 1285.6,
        "high": 1290.1, "low": 1281.2, "close": 1288.4, "price_change": 2.8,
        "price_change_percent": 0.218, "matched_volume": 650_000_000, "matched_value": 18.2e12,
        "advance_count": 210, "decline_count": 120, "unchanged_count": 45,
    }
    q = quote_from_row(row, "VNINDEX", is_index=True, ts=TS)
    assert q is not None and q.is_index
    assert q.price == 1288.4  # index points are not multiplied by 1000
    assert q.change == 2.8
    assert q.advance == 210 and q.decline == 120 and q.unchanged == 45
    assert q.volume == 650_000_000


def test_quote_without_price_returns_none() -> None:
    assert quote_from_row({"symbol": "VCB"}, "VCB", is_index=False, ts=TS) is None
    assert quote_from_row({}, "VNINDEX", is_index=True, ts=TS) is None


def test_bars_from_df_scales_equity_only_and_sorts() -> None:
    rows = [
        {"time": "2026-12-18T07:00:00+07:00", "open": 93.0, "high": 94.0, "low": 92.5, "close": 93.5, "volume": 100},
        {"time": "2026-12-17T07:00:00+07:00", "open": 92.0, "high": 93.0, "low": 91.5, "close": 93.0, "volume": 90},
    ]
    bars = bars_from_df(Frame(rows), is_index=False)
    assert [b.time for b in bars] == sorted(b.time for b in bars)
    assert bars[-1].close == 93_500 and bars[-1].open == 93_000
    assert bars[-1].time == int(datetime(2026, 12, 18, 0, 0, tzinfo=timezone.utc).timestamp())
    idx_bars = bars_from_df(Frame(rows), is_index=True)
    assert idx_bars[-1].close == 93.5
    assert bars_from_df(Frame([{"time": None, "open": 1, "high": 1, "low": 1, "close": 1}]), is_index=False) == []


def test_order_book_from_row() -> None:
    row = {
        "bid_price_1": 93.0, "bid_volume_1": 1000, "bid_price_2": 92.9, "bid_volume_2": 2000,
        "bid_price_3": 0, "bid_volume_3": 0,
        "ask_price_1": 93.1, "ask_volume_1": 1500, "ask_price_2": 93.2, "ask_volume_2": 2500,
        "ask_price_3": 93.3, "ask_volume_3": 3000,
        "total_bid_volume": 3000, "total_ask_volume": 7000,
    }
    book = order_book_from_df(Frame([row]), "VCB")
    assert [b.price for b in book.bids] == [93_000, 92_900]
    assert [a.price for a in book.asks] == [93_100, 93_200, 93_300]
    assert book.total_bid_volume == 3000 and book.total_ask_volume == 7000
    empty = order_book_from_df(Frame([]), "VCB")
    assert empty.bids == [] and empty.asks == []


def test_financials_merge_summary_and_ratio_history() -> None:
    summary = Frame([{
        "symbol": "HPG", "eps": 1850.0, "pe": 15.1, "pb": 1.4, "roe": 12.5, "roa": 5.8,
        "dividend_yield": 1.2, "gross_margin": 14.0, "industry_pe": 18.2, "industry_pb": 1.6,
    }])
    ratio = Frame([
        {"year": 2025, "quarter": 0, "pe": 14.0, "pb": 1.3, "ps": 0.9, "roe": 11.8, "roa": 5.2, "eps": 1500.0},
        {"year": 2024, "quarter": 0, "pe": 12.0, "pb": 1.1, "ps": 0.8, "roe": 10.0, "roa": 4.5, "eps": 1300.0,
         "liabilities_to_equity": 0.85},
        {"year": 2026, "quarter": 0, "pe": 15.0, "pb": 1.4, "ps": 1.0, "roe": 12.0, "roa": 5.5, "eps": 1850.0},
    ])
    fin = financials_from_frames("HPG", summary, ratio, TS)
    m = fin.metrics
    assert m.pe == 15.1 and m.pb == 1.4 and m.roe == 12.5 and m.roa == 5.8
    assert m.eps == 1850.0 and m.ps == 1.0
    assert m.industry_pe == 18.2 and m.industry_pb == 1.6
    assert m.debt_to_equity == 0.85
    assert [p.period for p in fin.history] == ["2024", "2025", "2026"]
    assert fin.history[-1].profit_growth == pytest.approx((1850 / 1500 - 1) * 100, abs=0.01)
    assert fin.history[0].profit_growth is None
    assert fin.period == "2026"
    assert m.profit_growth == pytest.approx((1850 / 1500 - 1) * 100, abs=0.01)


def test_financials_with_only_ratio_frame() -> None:
    ratio = Frame([{"year": 2025, "quarter": 3, "pe": 10.0, "pb": 1.0, "eps": 2000.0}])
    fin = financials_from_frames("VCB", Frame([]), ratio, TS)
    assert fin.metrics.pe == 10.0
    assert fin.metrics.eps == 2000.0
    assert fin.history[0].period == "2025-Q3"


def test_events_to_news() -> None:
    df = Frame([
        {"symbol": "VCB", "event_type": "DIVIDEND", "event_title": "Trả cổ tức tiền mặt 2025",
         "ex_right_date": "2026-11-20", "ratio_text": "10% tiền mặt"},
        {"symbol": "VCB", "event_type": "AGM", "event_title": "Đại hội cổ đông 2026",
         "record_date": "2026-12-30", "ratio_text": None},
    ])
    items = events_to_news("VCB", df, TS, limit=10)
    assert len(items) == 2
    assert all(i.kind == "event" for i in items)
    assert items[0].title == "Đại hội cổ đông 2026"  # sorted newest first
    assert items[0].published_at.date().isoformat() == "2026-12-30"


def test_screener_quotes_and_sectors() -> None:
    rows = [
        {"symbol": "VCB", "name": "VCB bank", "exchange": "HOSE", "sector_slug": "banks", "close": 93.0,
         "price_change_percent": 1.304, "market_cap": 520e12, "total_volume": 1_000_000, "total_value": 9.3e10,
         "foreign_net_value": 25e9},
        {"symbol": "BID", "name": "BID bank", "exchange": "HOSE", "sector_slug": "banks", "close": 46.8,
         "price_change_percent": -0.5, "market_cap": 280e12, "total_volume": 500_000, "total_value": 2.3e10,
         "foreign_net_value": -10e9},
        {"symbol": "FPT", "name": "FPT tech", "exchange": "HOSE", "sector_slug": "technology", "close": 132.0,
         "price_change_percent": 2.0, "market_cap": 200e12, "total_volume": 800_000, "total_value": 1.05e11,
         "foreign_net_value": 40e9},
    ]
    df = Frame(rows)
    quotes = screener_quotes(df, TS)
    assert [q.symbol for q in quotes] == ["VCB", "BID", "FPT"]
    assert quotes[0].price == 93_000
    assert quotes[0].change == pytest.approx(93_000 * 1.304 / 101.304, abs=1.0)

    sectors = sectors_from_screener(df)
    assert sectors[0].slug == "banks" and sectors[0].constituents == 2
    assert sectors[0].advance == 1 and sectors[0].decline == 1
    expected = (1.304 * 520e12 + -0.5 * 280e12) / 800e12
    assert sectors[0].change_pct == pytest.approx(expected, abs=1e-3)
    assert sectors[0].weight == pytest.approx(800e12 / 1000e12, abs=1e-3)
    assert sectors[1].name == "Công nghệ" or sectors[1].name == "technology"
    assert sum(s.weight for s in sectors) == pytest.approx(1.0, abs=1e-3)

    buys, sells = symbol_flows_from_screener(df)
    assert [s.symbol for s in buys] == ["FPT", "VCB"]
    assert [s.symbol for s in sells] == ["BID"]


def test_foreign_points_and_breadth() -> None:
    ff = Frame([
        {"time": "2026-12-17T07:00:00+07:00", "foreign_buy_value": 1.5e12, "foreign_sell_value": 1.2e12,
         "foreign_net_value": 0.3e12},
        {"time": "2026-12-18T07:00:00+07:00", "foreign_buy_value": 1.0e12, "foreign_sell_value": 1.4e12},
    ])
    pts = foreign_points_from_df(ff)
    assert [p.time for p in pts] == ["2026-12-17", "2026-12-18"]
    assert pts[1].net_value == pytest.approx(-0.4e12)

    b = breadth_from_df(Frame([{"advance_count": 210, "decline_count": 120, "unchanged_count": 45,
                                "limit_up_count": 12, "limit_down_count": 3, "constituent_count": 380,
                                "time": "2026-12-18T10:00:00+07:00"}]), TS)
    assert b is not None
    assert (b.advance, b.decline, b.unchanged, b.ceiling, b.floor, b.total) == (210, 120, 45, 12, 3, 380)
    assert breadth_from_df(Frame([]), TS) is None


def _bare_provider(configured: list[str], prefs: list[str]) -> VnstockProvider:
    p = object.__new__(VnstockProvider)
    p._prefs = prefs
    p._configured = configured
    p._lock = None
    p._screener_cache = None
    return p


def test_candidates_respects_route_support_and_order() -> None:
    p = _bare_provider(["fhsc", "ssi", "dnse", "tcbs"], ["fhsc", "ssi", "dnse", "tcbs"])
    assert p._candidates("breadth") == ["fhsc"]
    assert p._candidates("equity_quote") == ["fhsc", "tcbs"]
    assert p._candidates("order_book") == ["fhsc", "dnse", "tcbs"]
    p2 = _bare_provider(["ssi"], ["fhsc", "ssi", "dnse", "tcbs"])
    assert p2._candidates("ohlcv") == ["ssi"]
    with pytest.raises(ProviderError) as exc:
        p2._candidates("breadth")
    assert exc.value.code == "NO_SOURCE_KEYS" and exc.value.status == 503


def test_run_falls_back_to_next_source_and_reports_skips() -> None:
    p = _bare_provider(["fhsc", "ssi"], ["fhsc", "ssi"])

    class RateLimitError(Exception):
        pass

    calls: list[str] = []

    def fn(source: str):
        calls.append(source)
        if source == "fhsc":
            raise RateLimitError("429")
        return f"ok-{source}"

    result, source, note = p._run("ohlcv", fn)
    assert result == "ok-ssi" and source == "ssi"
    assert calls == ["fhsc", "ssi"]
    assert "fhsc(rate_limit)" in note


def test_run_classifies_input_errors_without_fallback() -> None:
    p = _bare_provider(["fhsc", "ssi"], ["fhsc", "ssi"])

    class InputError(Exception):
        code = "VNSTOCK_INPUT_INVALID"

    def fn(source: str):
        raise InputError("bad symbol")

    with pytest.raises(ProviderError) as exc:
        p._run("ohlcv", fn)
    assert exc.value.code == "UPSTREAM_BAD_REQUEST" and exc.value.status == 400
    assert p._classify(InputError("x")) == "input"


def test_classify_error_names() -> None:
    class CredentialError(Exception):
        pass

    class RateLimitedError(Exception):
        pass

    class NetworkError(Exception):
        pass

    assert VnstockProvider._classify(CredentialError()) == "credential"
    assert VnstockProvider._classify(RateLimitedError()) == "rate_limit"
    assert VnstockProvider._classify(NetworkError()) == "other"


def test_classify_policy_and_auth_errors() -> None:
    class PolicyError(Exception):
        code = "VNSTOCK_OAPI_POLICY"
        kind = "policy"

    class AuthError(Exception):
        kind = "auth"

    class SourceError(Exception):
        code = "VNSTOCK_SOURCE_ERROR"
        context = {"source_code": "AUTH_KEY_INVALID", "http_status": 401}

    assert VnstockProvider._classify(PolicyError("x")) == "policy"
    assert VnstockProvider._classify(AuthError("x")) == "credential"
    assert VnstockProvider._classify(SourceError("x")) == "credential"


def test_run_maps_policy_error_to_actionable_key_message() -> None:
    p = _bare_provider(["fhsc"], ["fhsc"])

    class PolicyError(Exception):
        code = "VNSTOCK_OAPI_POLICY"
        kind = "policy"

    def fn(_source: str):
        raise PolicyError("Request không được nhắc tên thư viện hay dự án (code=VNSTOCK_OAPI_POLICY)")

    with pytest.raises(ProviderError) as exc:
        p._run("ohlcv", fn)
    assert exc.value.code == "KEY_POLICY_BLOCKED"
    assert exc.value.status == 400 and not exc.value.retryable
    assert "vnstocks.com" in exc.value.message
    assert "invest.fhsc.com.vn" in exc.value.message


def test_run_maps_auth_error_and_falls_back() -> None:
    p = _bare_provider(["fhsc", "ssi"], ["fhsc", "ssi"])

    class SourceError(Exception):
        code = "VNSTOCK_SOURCE_ERROR"
        context = {"source_code": "AUTH_KEY_INVALID", "http_status": 401}

    calls: list[str] = []

    def mixed(source: str):
        calls.append(source)
        if source == "fhsc":
            raise SourceError("fhsc báo lỗi AUTH_KEY_INVALID: API key is not valid.")
        return "ok"

    assert p._run("ohlcv", mixed)[0] == "ok"
    assert calls == ["fhsc", "ssi"]

    with pytest.raises(ProviderError) as exc:
        p._run("ohlcv", lambda _s: (_ for _ in ()).throw(SourceError("AUTH_KEY_INVALID")))
    assert exc.value.code == "AUTH_KEY_INVALID"
    assert exc.value.status == 401 and not exc.value.retryable
    assert "fhsc" in exc.value.message and "ssi" in exc.value.message


def test_key_errors_are_not_masked_in_overview_or_financials() -> None:
    p = _bare_provider(["fhsc"], ["fhsc"])
    err = ProviderError("AUTH_KEY_INVALID", "bad key", status=401)

    async def fail(*_args: object, **_kwargs: object):
        raise err

    async def empty_foreign():
        return envelope(ForeignFlow(), source="vnstock", fetched_at=now_utc())

    p.quotes = fail
    p.breadth = fail
    p._screener = fail
    p.foreign_flow = empty_foreign
    with pytest.raises(ProviderError) as exc:
        asyncio.run(p.overview())
    assert exc.value.code == "AUTH_KEY_INVALID"

    async def fail_run(*_args: object, **_kwargs: object):
        raise ProviderError("KEY_POLICY_BLOCKED", "bad key", status=400)

    p._arun = fail_run
    with pytest.raises(ProviderError) as exc:
        asyncio.run(p.financials("FPT"))
    assert exc.value.code == "KEY_POLICY_BLOCKED"
