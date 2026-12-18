"""FastAPI entrypoint for the VN Market Copilot sidecar.

The sidecar only listens on 127.0.0.1 and requires the per-launch
``X-Sidecar-Token`` header (except ``GET /health``). It is launched and supervised by
the Tauri app, but can be run standalone for development:

    uvicorn app.main:create_app --factory --port 8765
    VN_COPILOT_DEMO=1 python -m app.main --port 8765
"""

from __future__ import annotations

import argparse
import hmac
import logging
import os
import secrets
import sys
from contextlib import asynccontextmanager
from datetime import datetime, timezone
from typing import Any, Optional

from fastapi import Depends, FastAPI, Header, Query, Request
from fastapi.exceptions import RequestValidationError
from fastapi.responses import JSONResponse

from . import __version__
from .models import Health
from .providers.base import MarketDataProvider, ProviderError

log = logging.getLogger("vn_copilot.sidecar")

MAX_SYMBOLS = 30


def _create_provider() -> MarketDataProvider:
    demo_flag = os.getenv("VN_COPILOT_DEMO", "").strip().lower()
    if demo_flag in ("1", "true", "yes", "on"):
        from .providers.demo import DemoProvider

        return DemoProvider()
    from .providers.vnstock_provider import VnstockProvider

    try:
        return VnstockProvider()
    except Exception as exc:  # vnstock missing/broken -> demo? No: fail loudly but keep health up
        log.exception("Không khởi tạo được vnstock provider: %s", exc)

        class _Unavailable(MarketDataProvider):
            name = "unavailable"
            demo = False

            def _fail(self) -> ProviderError:
                return ProviderError(
                    "VNSTOCK_UNAVAILABLE",
                    f"Không import được vnstock ({exc}). Cài sidecar bằng PyInstaller hoặc pip install vnstock.",
                    status=503,
                )

            async def health(self) -> Health:
                return Health(status="degraded", version=__version__, demo=False, active_source="none",
                              sources=[], vnstock_version=None,
                              notes=[f"vnstock không khả dụng: {exc}"])

            async def quotes(self, symbols): raise self._fail()
            async def ohlcv(self, symbol, interval, limit): raise self._fail()
            async def order_book(self, symbol): raise self._fail()
            async def financials(self, symbol): raise self._fail()
            async def news(self, symbol, limit): raise self._fail()
            async def breadth(self): raise self._fail()
            async def foreign_flow(self): raise self._fail()
            async def sectors(self): raise self._fail()
            async def overview(self): raise self._fail()
            async def search_symbols(self, query): raise self._fail()

        return _Unavailable()


def create_app(provider: Optional[MarketDataProvider] = None, token: Optional[str] = None) -> FastAPI:
    state = {
        "provider": provider if provider is not None else _create_provider(),
        "token": token if token is not None else os.getenv("VN_COPILOT_TOKEN", ""),
    }

    @asynccontextmanager
    async def lifespan(app: FastAPI):
        prov = state["provider"]
        log.info("sidecar %s ready: provider=%s demo=%s", __version__, prov.name, prov.demo)
        yield

    app = FastAPI(title="VN Market Copilot Sidecar", version=__version__, lifespan=lifespan)

    def provider() -> MarketDataProvider:
        return state["provider"]

    def require_token(x_sidecar_token: Optional[str] = Header(default=None, alias="X-Sidecar-Token")) -> None:
        expected = state["token"]
        if not expected:
            return
        if not x_sidecar_token or not hmac.compare_digest(x_sidecar_token, expected):
            raise ProviderError("UNAUTHORIZED", "Thiếu hoặc sai X-Sidecar-Token", status=401)

    @app.exception_handler(ProviderError)
    async def _provider_error(_: Request, exc: ProviderError) -> JSONResponse:
        body: dict[str, Any] = {
            "error": {"code": exc.code, "message": exc.message, "retryable": exc.retryable},
        }
        headers = {"Retry-After": str(exc.retry_after)} if exc.retry_after else None
        return JSONResponse(status_code=exc.status, content=body, headers=headers)

    @app.exception_handler(RequestValidationError)
    async def _validation_error(_: Request, exc: RequestValidationError) -> JSONResponse:
        return JSONResponse(
            status_code=422,
            content={"error": {"code": "BAD_REQUEST", "message": "Tham số không hợp lệ", "detail": exc.errors()[:5],
                               "retryable": False}},
        )

    @app.exception_handler(Exception)
    async def _unhandled(_: Request, exc: Exception) -> JSONResponse:
        log.exception("unhandled sidecar error")
        return JSONResponse(
            status_code=500,
            content={"error": {"code": "INTERNAL", "message": f"Lỗi nội bộ sidecar: {type(exc).__name__}", "retryable": False}},
        )

    @app.get("/health")
    async def health() -> dict[str, Any]:
        h = await provider().health()
        data = h.model_dump(by_alias=True, mode="json")
        data["serverTime"] = datetime.now(timezone.utc).isoformat()
        return data

    @app.get("/quote", dependencies=[Depends(require_token)])
    async def quote(symbols: str = Query(..., description="Danh sách mã, phân tách bởi dấu phẩy")) -> dict[str, Any]:
        wanted = [s.strip().upper() for s in symbols.split(",") if s.strip()]
        if not wanted:
            raise ProviderError("EMPTY_SYMBOLS", "Cần ít nhất một mã", status=400)
        if len(wanted) > MAX_SYMBOLS:
            raise ProviderError("TOO_MANY_SYMBOLS", f"Tối đa {MAX_SYMBOLS} mã mỗi lần", status=400)
        env = await provider().quotes(wanted)
        return env.model_dump(by_alias=True, mode="json")

    @app.get("/ohlcv", dependencies=[Depends(require_token)])
    async def ohlcv(
        symbol: str = Query(...),
        interval: str = Query("1D"),
        limit: int = Query(200, ge=1, le=2000),
    ) -> dict[str, Any]:
        if not symbol.strip():
            raise ProviderError("EMPTY_SYMBOL", "Thiếu mã", status=400)
        env = await provider().ohlcv(symbol, interval, limit)
        return env.model_dump(by_alias=True, mode="json")

    @app.get("/orderbook", dependencies=[Depends(require_token)])
    async def orderbook(symbol: str = Query(...)) -> dict[str, Any]:
        if not symbol.strip():
            raise ProviderError("EMPTY_SYMBOL", "Thiếu mã", status=400)
        env = await provider().order_book(symbol)
        return env.model_dump(by_alias=True, mode="json")

    @app.get("/financials", dependencies=[Depends(require_token)])
    async def financials(symbol: str = Query(...)) -> dict[str, Any]:
        if not symbol.strip():
            raise ProviderError("EMPTY_SYMBOL", "Thiếu mã", status=400)
        env = await provider().financials(symbol)
        return env.model_dump(by_alias=True, mode="json")

    @app.get("/news", dependencies=[Depends(require_token)])
    async def news(symbol: str = Query(...), limit: int = Query(12, ge=1, le=50)) -> dict[str, Any]:
        if not symbol.strip():
            raise ProviderError("EMPTY_SYMBOL", "Thiếu mã", status=400)
        env = await provider().news(symbol, limit)
        return env.model_dump(by_alias=True, mode="json")

    @app.get("/market/breadth", dependencies=[Depends(require_token)])
    async def market_breadth() -> dict[str, Any]:
        env = await provider().breadth()
        return env.model_dump(by_alias=True, mode="json")

    @app.get("/market/foreign-flow", dependencies=[Depends(require_token)])
    async def market_foreign_flow() -> dict[str, Any]:
        env = await provider().foreign_flow()
        return env.model_dump(by_alias=True, mode="json")

    @app.get("/market/sectors", dependencies=[Depends(require_token)])
    async def market_sectors() -> dict[str, Any]:
        env = await provider().sectors()
        return env.model_dump(by_alias=True, mode="json")

    @app.get("/market/overview", dependencies=[Depends(require_token)])
    async def market_overview() -> dict[str, Any]:
        env = await provider().overview()
        return env.model_dump(by_alias=True, mode="json")

    @app.get("/symbols", dependencies=[Depends(require_token)])
    async def symbols(q: str = Query("")) -> dict[str, Any]:
        env = await provider().search_symbols(q)
        return env.model_dump(by_alias=True, mode="json")

    return app


def main(argv: Optional[list[str]] = None) -> int:
    parser = argparse.ArgumentParser(description="VN Market Copilot sidecar")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=int(os.getenv("VN_COPILOT_PORT", "8765")))
    parser.add_argument("--demo", action="store_true", help="Dùng dữ liệu mô phỏng")
    parser.add_argument("--print-token", action="store_true", help="In token ra stdout để supervisor đọc")
    args = parser.parse_args(argv)

    logging.basicConfig(level=os.getenv("VN_COPILOT_LOG_LEVEL", "INFO"), format="%(asctime)s %(levelname)s %(name)s: %(message)s")
    if args.host not in ("127.0.0.1", "localhost", "::1"):
        parser.error("Sidecar chỉ được phép lắng nghe trên localhost")
    if args.demo:
        os.environ["VN_COPILOT_DEMO"] = "1"
    if not os.getenv("VN_COPILOT_TOKEN"):
        os.environ["VN_COPILOT_TOKEN"] = secrets.token_hex(24)
    if args.print_token:
        print(f"VN_COPILOT_READY port={args.port}", flush=True)

    import uvicorn

    uvicorn.run(create_app(), host=args.host, port=args.port, log_level="warning")
    return 0


if __name__ == "__main__":
    sys.exit(main())
