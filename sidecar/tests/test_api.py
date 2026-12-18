from __future__ import annotations

import pytest
from fastapi.testclient import TestClient

from app.main import create_app
from app.providers.base import ProviderError
from app.providers.demo import DemoProvider, round_tick, tick_size

TOKEN = "test-token"


@pytest.fixture()
def client() -> TestClient:
    return TestClient(create_app(provider=DemoProvider(seed=7), token=TOKEN))


def auth() -> dict[str, str]:
    return {"X-Sidecar-Token": TOKEN}


def test_health_is_public_and_reports_demo(client: TestClient) -> None:
    r = client.get("/health")
    assert r.status_code == 200
    body = r.json()
    assert body["status"] == "ok"
    assert body["demo"] is True
    assert body["activeSource"] == "demo"
    assert "serverTime" in body


def test_data_routes_require_token(client: TestClient) -> None:
    missing = client.get("/quote?symbols=VCB")
    assert missing.status_code == 401
    assert missing.json()["error"]["code"] == "UNAUTHORIZED"
    wrong = client.get("/quote?symbols=VCB", headers={"X-Sidecar-Token": "wrong"})
    assert wrong.status_code == 401
    assert client.get("/quote?symbols=VCB", headers=auth()).status_code == 200


def test_quote_envelope_and_shape(client: TestClient) -> None:
    r = client.get("/quote?symbols=vcb,VNINDEX", headers=auth())
    assert r.status_code == 200
    body = r.json()
    assert body["meta"]["source"] == "demo"
    assert body["meta"]["demo"] is True
    assert body["meta"]["fetchedAt"]
    syms = [q["symbol"] for q in body["data"]]
    assert syms == ["VCB", "VNINDEX"]
    vcb, vnindex = body["data"]
    assert vcb["price"] > 0
    assert vcb["isIndex"] is False
    assert vcb["ceiling"] >= vcb["price"] >= vcb["floor"]
    assert vnindex["isIndex"] is True
    assert vnindex["advance"] + vnindex["decline"] + vnindex["unchanged"] > 0


def test_quote_unknown_symbol_404(client: TestClient) -> None:
    r = client.get("/quote?symbols=NOPE", headers=auth())
    assert r.status_code == 404
    assert r.json()["error"]["code"] == "UNKNOWN_SYMBOL"


def test_quote_batch_skips_unknown_symbols(client: TestClient) -> None:
    r = client.get("/quote?symbols=VCB,NOPE", headers=auth())
    assert r.status_code == 200
    body = r.json()
    assert [q["symbol"] for q in body["data"]] == ["VCB"]
    assert "NOPE" in (body["meta"]["note"] or "")


def test_quote_limits(client: TestClient) -> None:
    r = client.get("/quote?symbols=" + ",".join(["VCB"] * 31), headers=auth())
    assert r.status_code == 400
    assert r.json()["error"]["code"] == "TOO_MANY_SYMBOLS"
    r = client.get("/quote?symbols=,,", headers=auth())
    assert r.status_code in (400, 422)


def test_ohlcv_daily_and_weekly(client: TestClient) -> None:
    r = client.get("/ohlcv?symbol=VCB&interval=1D&limit=60", headers=auth())
    assert r.status_code == 200
    body = r.json()
    bars = body["data"]["bars"]
    assert len(bars) == 60
    assert body["data"]["interval"] == "1D"
    # ascending, valid OHLC, high >= max(open, close), low <= min(open, close)
    for prev, cur in zip(bars, bars[1:]):
        assert prev["time"] < cur["time"]
    for b in bars:
        assert b["high"] >= max(b["open"], b["close"])
        assert b["low"] <= min(b["open"], b["close"])
        assert b["volume"] > 0
    # daily bars are aligned to 00:00 UTC (07:00 Asia/Ho_Chi_Minh)
    assert all(b["time"] % 86400 == 0 for b in bars)

    w = client.get("/ohlcv?symbol=VCB&interval=1W&limit=30", headers=auth())
    assert w.status_code == 200
    weekly = w.json()["data"]["bars"]
    assert len(weekly) == 30
    for prev, cur in zip(weekly, weekly[1:]):
        assert prev["time"] < cur["time"] and (cur["time"] - prev["time"]) % (7 * 86400) == 0


def test_ohlcv_index_and_errors(client: TestClient) -> None:
    r = client.get("/ohlcv?symbol=VNINDEX&interval=1D&limit=20", headers=auth())
    assert r.status_code == 200
    assert len(r.json()["data"]["bars"]) == 20
    assert client.get("/ohlcv?symbol=VCB&interval=3m", headers=auth()).status_code == 400
    assert client.get("/ohlcv?symbol=ZZZ", headers=auth()).status_code == 404


def test_order_book_shape(client: TestClient) -> None:
    r = client.get("/orderbook?symbol=VCB", headers=auth())
    assert r.status_code == 200
    book = r.json()["data"]
    assert [b["volume"] for b in book["bids"]] and len(book["bids"]) == 3 and len(book["asks"]) == 3
    assert book["bids"][0]["price"] < book["asks"][0]["price"]
    assert book["totalBidVolume"] == sum(b["volume"] for b in book["bids"])


def test_financials(client: TestClient) -> None:
    r = client.get("/financials?symbol=HPG", headers=auth())
    assert r.status_code == 200
    data = r.json()["data"]
    m = data["metrics"]
    for key in ("pe", "pb", "roe", "roa", "eps", "revenueGrowth", "profitGrowth", "industryPe"):
        assert m[key] is not None
    assert len(data["history"]) >= 3
    assert all(p["period"] for p in data["history"])


def test_news_marks_news_and_events(client: TestClient) -> None:
    r = client.get("/news?symbol=VCB&limit=10", headers=auth())
    assert r.status_code == 200
    items = r.json()["data"]
    assert items and any(i["kind"] == "news" for i in items)
    assert all("Mô phỏng" in i["title"] for i in items)


def test_market_endpoints(client: TestClient) -> None:
    b = client.get("/market/breadth", headers=auth()).json()["data"]
    assert b["advance"] + b["decline"] + b["unchanged"] == b["total"] > 0

    ff = client.get("/market/foreign-flow", headers=auth()).json()["data"]
    assert len(ff["points"]) == 10
    assert abs(sum(p["netValue"] for p in ff["points"]) - ff["totalNetValue"]) < 1e3

    sectors = client.get("/market/sectors", headers=auth()).json()["data"]
    assert len(sectors) >= 8
    assert abs(sum(s["weight"] for s in sectors) - 1.0) < 0.02
    assert all(s["constituents"] > 0 for s in sectors)

    ov = client.get("/market/overview", headers=auth()).json()["data"]
    assert [i["symbol"] for i in ov["indices"]] == ["VNINDEX", "VN30", "HNXINDEX", "UPCOMINDEX"]
    assert ov["breadth"]["total"] > 0
    assert len(ov["sectors"]) >= 8
    assert len(ov["topGainers"]) == 5 and len(ov["topLosers"]) == 5
    gains = [q["changePct"] for q in ov["topGainers"]]
    assert gains == sorted(gains, reverse=True)
    assert ov["liquidity"]["totalValue"] > 0


def test_symbol_search(client: TestClient) -> None:
    r = client.get("/symbols?q=ngan hang", headers=auth())
    assert r.status_code == 200
    items = r.json()["data"]
    assert any(i["symbol"] == "VCB" for i in items)
    r2 = client.get("/symbols?q=vn", headers=auth())
    assert r2.json()["data"][0]["isIndex"] is True


def test_tick_rounding() -> None:
    assert tick_size(5_000) == 10
    assert tick_size(20_000) == 50
    assert tick_size(80_000) == 100
    assert round_tick(92_449) == 92_400
    assert round_tick(92_450) == 92_500


def test_provider_error_is_mapped_to_json() -> None:
    class Failing(DemoProvider):
        async def quotes(self, symbols):
            raise ProviderError("NO_SOURCE_KEYS", "thiếu khoá", status=503, retryable=True, retry_after=5)

    c = TestClient(create_app(provider=Failing(), token=TOKEN))
    r = c.get("/quote?symbols=VCB", headers=auth())
    assert r.status_code == 503
    assert r.headers.get("retry-after") == "5"
    body = r.json()["error"]
    assert body["code"] == "NO_SOURCE_KEYS" and body["retryable"] is True


def test_no_token_configured_allows_local_dev() -> None:
    c = TestClient(create_app(provider=DemoProvider(seed=1), token=""))
    assert c.get("/market/breadth").status_code == 200
