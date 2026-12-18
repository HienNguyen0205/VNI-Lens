# VN Market Copilot

Ứng dụng desktop cục bộ để theo dõi và phân tích chứng khoán Việt Nam: bảng giá realtime, chi tiết mã với nến/chỉ báo kỹ thuật, tổng quan thị trường và trợ lý AI (OpenCode) có dẫn nguồn dữ liệu.

> **Miễn trừ trách nhiệm:** ứng dụng chỉ cung cấp thông tin và phân tích kỹ thuật mang tính tham khảo, **không phải khuyến nghị đầu tư**. Nội dung do AI tạo có thể sai sót. Dữ liệu ở chế độ Demo là dữ liệu mô phỏng. Ứng dụng không đặt lệnh và không kết nối tài khoản chứng khoán.

## Tính năng

- **Tổng quan thị trường**: VN-Index, VN30, HNX-Index, UPCoM-Index; độ rộng thị trường (tăng/giảm/đứng, trần/sàn); thanh khoản; khối ngoại (ròng theo phiên, top mua/bán ròng); bản đồ nhiệt ngành dạng treemap (squarified); top 5 tăng/giảm mạnh nhất. Các thẻ có thể kéo/thả, đổi kích thước và bố cục được lưu cục bộ (`layout_overview`).
- **Danh mục theo dõi**: giá, % thay đổi, khối lượng, sparkline, nhấp nháy xanh/đỏ theo tick, kéo để sắp xếp, tìm kiếm và thêm mã.
- **Chi tiết mã**: biểu đồ nến + khối lượng (TradingView Lightweight Charts) với SMA/EMA/Bollinger/VWAP, RSI, MACD; chỉ báo tính hoàn toàn trong Rust (SMA/EMA/RSI/MACD/Bollinger/ATR/VWAP/Volume Profile); sổ lệnh; tab Cơ bản; tab Tin tức & sự kiện; tab Chỉ báo.
- **Trợ lý AI (OpenCode)**: nút **“Phân tích mã này”** trả kết quả có cấu trúc (xu hướng, hỗ trợ/kháng cự, kịch bản tăng/cơ sở/giảm kèm điều kiện vô hiệu hoá, độ tin cậy, rủi ro, dữ liệu đã dùng/thiếu, thời điểm dữ liệu, miễn trừ trách nhiệm) dựa trên bối cảnh dữ liệu lấy sẵn và chỉ báo tính trong Rust; hội thoại theo ngữ cảnh mã; lịch sử phân tích lưu trong SQLite; ước tính chi phí mỗi lần chạy và ngân sách ngày. Dùng dịch vụ OpenCode cục bộ (model miễn phí mặc định `opencode/deepseek-v4.1-flash-free`), không cần khoá Anthropic API.
- **Nhận định & model local (tuỳ chọn)**: thẻ **Nhận định** ở trang mã và **Nhận định thị trường** ở Tổng quan mặc định do mẫu Rust sinh từ số liệu đã tính (điểm 0–100 minh bạch, nêu rõ dữ liệu thiếu, miễn trừ trách nhiệm). Khi bật trong Cài đặt, Ollama cục bộ có thể **viết lại cách diễn đạt** bằng model Qwen2.5 3B/7B Q4; số liệu, điểm và kết luận luôn giữ từ mẫu Rust và được kiểm tra để không thêm số mới. Có tự đo tốc độ (tok/s) lúc khởi động, tự tắt và quay về mẫu nếu dưới ngưỡng, hàng đợi tuần tự ưu tiên yêu cầu người dùng, cache theo `(phạm vi, mã băm dữ liệu)`, tạm dừng viết lại nền khi GPU quá nhiệt và hiển thị VRAM/RAM/tỉ lệ GPU-CPU trong Cài đặt.
- **Tiện ích**: bảng lệnh Ctrl+K, phím tắt Alt+1…4, Ctrl+Shift+T đổi sáng/tối; giao diện tối mặc định, hỗ trợ giao diện sáng; chuỗi giao diện tiếng Việt; trạng thái loading/empty/error/dữ liệu cũ.

## Kiến trúc

```
React + TypeScript + Tailwind + shadcn/ui (Tauri WebView)
        │  invoke() / Tauri Channel (stream AI) / event sidecar-status
        ▼
crates/app   Tauri 2: commands, giám sát sidecar, keychain, cấu hình mô hình
   ├── crates/data ───► sidecar FastAPI (127.0.0.1, X-Sidecar-Token) ──► vnstock 6.x
   │     rate limiter 60 req/phút dùng chung, cache TTL, coalescing, SQLite (sqlx)
   ├── crates/ai ─────► OpenCode service cục bộ (phiên tạm, model + bối cảnh dữ liệu lấy sẵn)
   │                    └─► Ollama 127.0.0.1:11434 (tuỳ chọn: viết lại mục Nhận định)
   ├── crates/indicators  SMA, EMA, RSI, MACD, Bollinger, ATR, VWAP, Volume Profile
   └── crates/core    domain models, trait MarketDataProvider, lỗi chuẩn hoá
```

- **Rust core/data/app**: trait `MarketDataProvider` cho phép đổi nguồn dữ liệu; `ResilientProvider` bọc `SidecarClient` bằng token bucket 60 req/phút toàn ứng dụng, ưu tiên (mã đang mở > watchlist > nền), coalescing request trùng, cache TTL theo loại dữ liệu, thử lại/backoff khi bị giới hạn và trả dữ liệu cũ (stale) khi nguồn lỗi.
- **Sidecar Python** (`sidecar/`): FastAPI + vnstock, chỉ nghe `127.0.0.1`, xác thực bằng token ngẫu nhiên mỗi lần khởi động (trừ `/health`). Tauri spawn, health-check và tự khởi động lại với backoff khi lỗi.
- **SQLite**: lưu `watchlist`, `settings` (gồm `local_model_enabled`, `local_benchmarks`), `analyses`, `insights` (cache nhận định), `candles`, `llm_usage` trong thư mục app data của hệ điều hành.

### Điểm khác biệt của vnstock v6 (quan trọng)

vnstock v5 (nguồn `KBS`, một khoá community 60 rpm) đã bị gỡ bỏ cuối năm 2026; bản v6 dùng **khoá Open API riêng cho từng nguồn** và không còn nguồn KBS:

| Nguồn | Biến môi trường | Ghi chú |
| --- | --- | --- |
| FHSC (ưu tiên) | `FHSC_API_KEY` | Bảng giá, độ rộng, ngành, cơ bản |
| SSI | `SSI_API_KEY`, `SSI_API_SECRET` | Nến, chỉ số, danh sách mã, khối ngoại |
| DNSE | `DNSE_API_KEY`, `DNSE_API_SECRET` | Nến, chỉ số, sổ lệnh, khối ngoại |
| TCBS | `TCBS_API_KEY` | Bảng giá, nến |

- Thứ tự ưu tiên mặc định `fhsc,ssi,dnse,tcbs`, đổi được bằng `VN_COPILOT_SOURCES` hoặc trong Cài đặt; ứng dụng tự chuyển nguồn khi một nguồn lỗi.
- vnstock v6 không có route tin tức; ở chế độ dữ liệu thật, tab “Tin tức & sự kiện” dùng sự kiện doanh nghiệp làm nguồn thay thế (được gắn nhãn loại sự kiện).
- Chế độ **Demo** (`VN_COPILOT_DEMO=1` hoặc khi chưa có khoá nguồn) sinh dữ liệu mô phỏng xác định, mọi envelope mang `meta.demo = true`, `source = "demo"` và UI hiển thị nhãn Demo. Demo chỉ hỗ trợ khung `1D`/`1W`.

## Yêu cầu hệ thống

- Node.js 22+ và npm
- Rust stable (edition 2021) với `rustfmt`, `clippy`; trên Windows cần MSVC Build Tools (hoặc toolchain GNU + MinGW như môi trường phát triển gốc)
- Python 3.12+ (cho sidecar ở chế độ phát triển)
- Linux: gói hệ thống cho Tauri (`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libsoup-3.0-dev`, `libappindicator3-dev`, `librsvg2-dev`, `patchelf`)

## Chạy nhanh (chế độ Demo)

```powershell
# 1. Cài phụ thuộc frontend
npm install

# 2. Tạo venv cho sidecar và cài phụ thuộc
python -m venv sidecar\.venv
sidecar\.venv\Scripts\python.exe -m pip install -r sidecar\requirements-dev.txt
# macOS/Linux:
# python3 -m venv sidecar/.venv && sidecar/.venv/bin/pip install -r sidecar/requirements-dev.txt

# 3. Chạy ứng dụng (Vite + Tauri; Tauri tự chạy sidecar bằng Python trong sidecar/.venv)
npm run tauri dev
```

Nếu chưa có khoá nguồn dữ liệu nào, ứng dụng tự dùng **Demo**. Có thể ép chế độ trong **Cài đặt → Chế độ dữ liệu** hoặc biến môi trường `VN_COPILOT_DEMO=1` (demo) / `0` (bắt buộc dữ liệu thật).

Chạy sidecar thủ công để kiểm tra:

```powershell
cd sidecar
..\sidecar\.venv\Scripts\python.exe -m app.main --port 8765 --demo --print-token
# gọi thử: curl -H "X-Sidecar-Token: <token>" "http://127.0.0.1:8765/market/overview?..." (token lấy từ biến VN_COPILOT_TOKEN)
```

## Dữ liệu thật với vnstock v6

1. Cài vnstock 6.x vào venv sidecar (vnstock nằm trên index riêng, không có trên PyPI):

   ```powershell
   sidecar\.venv\Scripts\python.exe -m pip install --extra-index-url https://vnstocks.com/api/packages "vnstock>=6,<7"
   ```

2. Đăng ký khoá Open API tại trang nhà cung cấp của từng nguồn bạn muốn dùng: FHSC ([invest.fhsc.com.vn/quan-ly-api](https://invest.fhsc.com.vn/quan-ly-api)), SSI ([developers.ssi.com.vn](https://developers.ssi.com.vn)), DNSE ([entradex.dnse.com.vn](https://entradex.dnse.com.vn/thong-tin-ca-nhan/light-speed)), TCBS ([developers.tcbs.com.vn](https://developers.tcbs.com.vn)). Khoá tài khoản vnstocks.com (dạng `vnstock_...`) chỉ là khoá tài khoản vnstock, **không dùng** làm khoá nguồn dữ liệu.
3. Mở ứng dụng → **Cài đặt → Nguồn dữ liệu thị trường**, dán khoá và bấm Lưu. Khoá được lưu trong **kho bảo mật của hệ điều hành** (Windows Credential Manager / macOS Keychain / Linux Secret Service) và chỉ truyền vào tiến trình sidecar qua biến môi trường. Thay đổi khoá hoặc chế độ dữ liệu sẽ tự khởi động lại sidecar.
   - Khi phát triển, có thể đặt khoá bằng biến môi trường thay cho keychain (`FHSC_API_KEY`, `SSI_API_KEY`, `SSI_API_SECRET`, `DNSE_API_KEY`, `DNSE_API_SECRET`, `TCBS_API_KEY`).

## Cấu hình trợ lý AI (OpenCode)

1. Cài đặt **OpenCode** và mở nó trên máy (hoặc chạy `opencode serve --service`). Ứng dụng đọc thông tin kết nối dịch vụ cục bộ từ `~/.local/state/opencode/service.json` (Windows: `%USERPROFILE%\.local\state\opencode\service.json`).
2. Không cần khoá Anthropic API hay nhập khoá trong Cài đặt. Mô hình mặc định là model miễn phí `opencode/deepseek-v4.1-flash-free`; có thể đổi model và bảng giá theo tác vụ trong [`config/models.toml`](config/models.toml):
   - `analysis` (phân tích có cấu trúc), `chat` (hỏi đáp) và `quick` (tác vụ nhanh) — mỗi tác vụ có `model` dạng `provider/model` của OpenCode, `max_tokens`; giá `input_per_mtok`, `output_per_mtok`, `cache_read_per_mtok`, `cache_write_per_mtok` (USD/1M token; model miễn phí đặt 0).
   - `default_daily_budget_usd` (mặc định 2.0 USD) và ngân sách ngày có thể chỉnh trong Cài đặt; đặt 0 để chặn mọi yêu cầu AI. Ngày được tính theo múi giờ Việt Nam (UTC+7). Khi dùng bản đóng gói, file này được bundle làm resource; có thể ghi đè đường dẫn bằng `VN_COPILOT_MODELS_CONFIG`.
   - Giá trong file chỉ dùng để ước tính chi phí và áp ngân sách; model miễn phí có giá 0 nên chi phí ước tính bằng 0.
3. Cách hoạt động: mỗi lần phân tích/trò chuyện, `crates/ai` tạo một phiên OpenCode tạm với **toàn bộ công cụ bị chặn** (`permissions: deny *`), gửi prompt gồm hướng dẫn hệ thống + khối bối cảnh dữ liệu đã lấy sẵn (báo giá, nến, chỉ báo tính bằng Rust, cơ bản, tin tức/sự kiện hoặc tổng quan thị trường), chờ phiên xong rồi đọc câu trả lời và token usage, sau đó xoá phiên. Phân tích yêu cầu JSON có cấu trúc, được kiểm tra và thử lại 1 lần nếu sai; chat trả lời text dựa trên bối cảnh + lịch sử. Usage lưu trong SQLite; phân tích lưu trong SQLite; hội thoại lưu trong bộ nhớ phiên làm việc.
4. Hạn mức miễn phí: OpenCode có thể trả lỗi `provider.free-limit` (HTTP 429 kèm thời gian thử lại). Ứng dụng hiển thị rõ thông báo hết hạn mức và gợi ý thử lại sau hoặc đổi sang model khác trong `config/models.toml`.

## Cấu hình nhận định & model local (Ollama, tuỳ chọn)

Mặc định ứng dụng **không cần Ollama**: mục “Nhận định” (trang mã và thẻ “Nhận định thị trường” ở Tổng quan) do mẫu Rust tạo từ báo giá, chỉ báo và dữ liệu cơ bản đã có — nhanh, ổn định và không tốn tài nguyên. Model local chỉ dùng để **viết lại văn phong** khi bạn bật trong **Cài đặt → Model local cho nhận định**.

1. Cài **Ollama** (Windows: `winget install Ollama.Ollama` hoặc tải từ ollama.com) và tải hai model Qwen2.5 Q4:
   ```powershell
   ollama pull qwen2.5:3b-instruct-q4_K_M   # hồ sơ "fast" ~1.9 GB, hợp GPU 4GB
   ollama pull qwen2.5:7b-instruct-q4_K_M   # hồ sơ "quality" ~4.7 GB, offload GPU/CPU
   ```
2. Chạy Ollama với **một model, một yêu cầu mỗi lúc** cho GPU 4GB (đặt biến môi trường trước khi khởi động Ollama):
   ```powershell
   $env:OLLAMA_NUM_PARALLEL="1"; $env:OLLAMA_MAX_LOADED_MODELS="1"; ollama serve
   ```
3. Cấu hình trong [`config/models.toml`](config/models.toml) mục `[local]` và `[local.profiles.fast|quality]`:
   - `enabled` (mặc định `false`), `base_url` (`http://127.0.0.1:11434`), `keep_alive` (giữ model trong bộ nhớ giữa các lần chạy), `max_input_tokens = 1500`.
   - Giới hạn cứng được kiểm tra lúc chạy: model ≤ 8B tham số, `num_ctx` 2048–4096, trả lời ≤ 200 token, prompt đầu vào ≤ ~1500 token (ước lượng theo ký tự).
   - `min_refresh_secs` 120–300 và `score_delta_threshold`: nền chỉ viết lại khi điểm mẫu thay đổi đủ ngưỡng **và** đủ thời gian kể từ lần trước.
   - `thermal_limit_c` (mặc định 85°C) / `thermal_resume_c` (80°C): chạm ngưỡng thì **tạm dừng việc viết lại nền** (không chặn yêu cầu bạn bấm), hạ nhiệt rồi tự chạy lại.
4. Cách hoạt động:
   - **Mẫu Rust trước**: mọi yêu cầu `local_insight` dựng mẫu + điểm 0–100 + mã băm dữ liệu; cache SQLite theo `(phạm vi, mã băm)` và chỉ trả bản đã viết lại nếu có, nếu không trả mẫu.
   - **Hàng đợi tuần tự**: mọi thao tác Ollama đi qua một khóa; yêu cầu người dùng luôn được ưu tiên trước viết lại nền; `keep_alive` giữ model đã nạp; trước mỗi lần gọi ứng dụng gọi `/api/ps` và tự gỡ model khác để chỉ còn một model.
   - **Tự đo tốc độ (self-benchmark)**: lúc bật/khởi động/“Kiểm tra lại”, ứng dụng đo tok/s cho từng hồ sơ và lưu lại; hồ sơ dưới ngưỡng `min_tokens_per_sec` tự tắt, quay về mẫu và hiển thị lý do. Hồ sơ `quality` dùng cho yêu cầu của người dùng (nút **“Viết lại bằng model local”**); hồ sơ `fast` dùng cho việc viết lại nền (watchlist + thị trường). Lỗi/không đạt ngưỡng đều fallback về mẫu, không bao giờ chặn tính năng.
   - **Kiểm tra nội dung**: phản hồi model phải đúng JSON schema (`summary`, 1–4 `bullets`), giới hạn ký tự và **không được chứa bất kỳ số nào không có trong mẫu**; sai thì bỏ và dùng mẫu.
   - **Theo dõi máy**: `sysinfo` cho CPU/RAM, `nvidia-smi` (nếu có) cho nhiệt độ/tải/VRAM GPU; Cài đặt hiển thị VRAM/RAM đang dùng, tỉ lệ GPU/CPU của model đang nạp, tok/s từng hồ sơ so với ngưỡng, hồ sơ hoạt động, hàng đợi và trạng thái fallback.
5. Riêng tư: model local chạy qua Ollama tại `127.0.0.1`, dữ liệu không rời khỏi máy. Nếu Ollama chưa cài/chưa chạy, ứng dụng vẫn dùng mẫu và hiển thị gợi ý cài đặt.

## Đóng gói

```powershell
# 1. (Tuỳ chọn) Đóng gói sidecar thành 1 file thực thi bằng PyInstaller
sidecar\.venv\Scripts\python.exe -m pip install pyinstaller
sidecar\.venv\Scripts\python.exe scripts\build_sidecar.py
# → sidecar\dist\vn-copilot-sidecar.exe (macOS/Linux: sidecar/dist/vn-copilot-sidecar)

# 2. Build ứng dụng desktop
npm run tauri build
```

- Cài vnstock vào venv **trước khi** chạy `build_sidecar.py` nếu muốn bản đóng gói phục vụ dữ liệu thật; bản không có vnstock vẫn chạy được ở chế độ Demo.
- Ứng dụng tìm sidecar theo thứ tự: biến môi trường `VN_COPILOT_SIDECAR_BIN` → file `vn-copilot-sidecar(.exe)` cạnh executable hoặc trong thư mục resource → chế độ phát triển dùng `sidecar/app/main.py` với Python trong `sidecar/.venv` (hoặc `VN_COPILOT_PYTHON`).
- Khi chưa có sidecar đóng gói trong bundle, sao chép `sidecar/dist/vn-copilot-sidecar(.exe)` cạnh executable của ứng dụng (hoặc đặt `VN_COPILOT_SIDECAR_BIN`).

## Kiểm thử & chất lượng

```powershell
npm run typecheck          # TypeScript strict
npm test                   # Vitest: format, sparkline, treemap, lưu bố cục tổng quan
npm run build              # Vite production build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace     # core, data (unit + mock sidecar), indicators, ai (mock OpenCode/Ollama HTTP), app
# Kiểm tra thật với Ollama cục bộ + hai model Qwen2.5 đã pull (không chạy trong CI):
cargo test -p vni-copilot-ai real_ollama -- --ignored --nocapture

cd sidecar
..\sidecar\.venv\Scripts\python.exe -m pytest -q   # API FastAPI + mapper vnstock (mock)
```

CI ở [`.github/workflows/ci.yml`](.github/workflows/ci.yml) chạy: frontend (typecheck/test/build), sidecar (pytest) và ma trận Rust trên Ubuntu / Windows / macOS (fmt, clippy `-D warnings`, test, build app với `--features custom-protocol`).

## Bảo mật & quyền riêng tư

- Khoá API chỉ nằm trong kho bảo mật hệ điều hành (hoặc biến môi trường khi phát triển); không ghi log, không gửi về webview (chỉ trả trạng thái đã cấu hình).
- Sidecar chỉ bind `127.0.0.1` và yêu cầu header `X-Sidecar-Token` ngẫu nhiên mỗi lần khởi động.
- Ứng dụng không gửi dữ liệu cá nhân ra ngoài. Khi bạn chạy phân tích/trò chuyện AI, bối cảnh dữ liệu thị trường của mã được gửi tới dịch vụ OpenCode cục bộ (và nhà cung cấp model mà OpenCode cấu hình) để sinh câu trả lời; truy vấn thị trường được gửi tới nguồn vnstock bạn chọn. Riêng tính năng viết lại nhận định bằng model local chạy qua Ollama tại `127.0.0.1` và không gửi dữ liệu ra ngoài.
- Bộ nhớ cục bộ: SQLite trong thư mục app data (`vn-market-copilot.db`), giao diện lưu trong localStorage/`settings`.

## Phím tắt

| Phím | Hành động |
| --- | --- |
| `Ctrl/Cmd + K` | Mở bảng lệnh nhanh (tìm mã, chuyển trang, đổi giao diện, làm mới, khởi động lại sidecar) |
| `Alt + 1…4` | Tổng quan / Danh mục / Chi tiết mã / Cài đặt |
| `Ctrl/Cmd + Shift + T` | Đổi giao diện tối/sáng |

Bố cục trang Tổng quan: kéo **tiêu đề thẻ** để sắp xếp, kéo **góc dưới bên phải** để đổi kích thước; bố cục tự lưu. Nút **Đặt lại bố cục tổng quan** nằm trong Cài đặt.

## Cấu trúc thư mục

```
crates/
  core/        kiểu dữ liệu domain, trait MarketDataProvider, CoreError
  data/        SidecarClient, rate limiter, cache TTL, coalescing, SQLite Store
  indicators/  SMA, EMA, RSI, MACD, Bollinger, ATR, VWAP, Volume Profile
  ai/          OpenCode client, JSON analysis + retry, ngân sách, chat; mẫu nhận định, Ollama client + giám sát máy
  app/         Tauri 2: main, commands, ai_commands, supervisor, keychain, state
src/           React + TypeScript: views, components, hooks, store, lib
sidecar/       FastAPI + vnstock v6 provider + demo provider + pytest
config/        models.toml (mô hình, giá, ngân sách mặc định)
scripts/       build_sidecar.py (PyInstaller), gen_icons.py
docs/PLAN.md   kế hoạch & quyết định thiết kế
```

## Giới hạn đã biết

- Chưa kiểm thử trực tiếp với khoá nguồn vnstock thật trong quá trình phát triển này; các luồng dữ liệu được kiểm thử bằng mock/wiremock (sidecar FastAPI test client) và chế độ Demo. Kết nối OpenCode được kiểm thử bằng wiremock; model miễn phí của OpenCode có hạn mức sử dụng riêng và có thể trả lỗi 429 (ứng dụng hiển thị thông báo rõ).
- Model local (Ollama) là tuỳ chọn và có thể tự tắt nếu máy chậm hoặc Ollama không chạy; khi đó Nhận định vẫn hoạt động bằng mẫu Rust. Kiểm tra thật trên GPU 4GB cần chạy lệnh `real_ollama` ở trên với Ollama đang chạy và đã pull hai model; kết quả tok/s phụ thuộc driver/CUDA và tải máy.
- Ứng dụng không đặt lệnh, không có tài khoản người dùng, không telemetry, không đồng bộ đám mây.
