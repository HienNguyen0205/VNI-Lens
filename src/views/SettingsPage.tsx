import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Check, Eye, EyeOff, KeyRound, RefreshCw, RotateCcw, Save, ShieldCheck, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { api, errorMessage } from "@/lib/api";
import { useApp } from "@/store/app";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle, CardSubtitle } from "@/components/ui/card";
import { Badge } from "@/components/ui/badge";
import { LocalModelCard } from "@/components/settings/LocalModelCard";
import { cn } from "@/lib/utils";

function KeyFieldRow({ env, label, configured }: { env: string; label: string; configured: boolean }) {
  const setKeys = useApp((s) => s.setKeys);
  const queryClient = useQueryClient();
  const [value, setValue] = useState("");
  const [show, setShow] = useState(false);
  const [busy, setBusy] = useState(false);

  const save = async () => {
    if (!value.trim()) {
      toast.info("Nhập giá trị khoá trước khi lưu.");
      return;
    }
    setBusy(true);
    try {
      const keys = await api.keys.save({ [env]: value.trim() });
      setKeys(keys);
      setValue("");
      void queryClient.invalidateQueries({ queryKey: ["ai-status"] });
      toast.success(`Đã lưu ${label} vào kho bảo mật hệ điều hành`);
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const clear = async () => {
    setBusy(true);
    try {
      const keys = await api.keys.clear(env);
      setKeys(keys);
      void queryClient.invalidateQueries({ queryKey: ["ai-status"] });
      toast.success(`Đã xoá ${label}`);
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-1.5">
      <div className="flex items-center justify-between gap-2">
        <label htmlFor={`key-${env}`} className="text-xs font-medium text-foreground/90">
          {label}
          <span className="ml-1.5 font-mono text-[10px] font-normal text-muted-foreground/70">{env}</span>
        </label>
        {configured ? (
          <Badge variant="up" className="normal-case">
            <Check className="size-3" /> Đã lưu
          </Badge>
        ) : (
          <Badge variant="outline" className="normal-case">
            Chưa cấu hình
          </Badge>
        )}
      </div>
      <div className="flex items-center gap-2">
        <div className="relative flex-1">
          <input
            id={`key-${env}`}
            type={show ? "text" : "password"}
            value={value}
            onChange={(e) => setValue(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") void save();
            }}
            autoComplete="off"
            spellCheck={false}
            placeholder={configured ? "•••••••••••• (đã lưu trong keychain — nhập để thay thế)" : "Dán khoá API vào đây"}
            className="h-9 w-full rounded-lg border border-border bg-background/60 pl-3 pr-9 font-mono text-xs text-foreground outline-none placeholder:font-sans placeholder:text-muted-foreground/60 focus:border-primary/60 focus:ring-2 focus:ring-ring"
          />
          <button
            type="button"
            onClick={() => setShow((s) => !s)}
            className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-1 text-muted-foreground hover:text-foreground"
            aria-label={show ? "Ẩn khoá" : "Hiện khoá"}
          >
            {show ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
          </button>
        </div>
        <Button size="sm" onClick={() => void save()} disabled={busy || !value.trim()}>
          <Save className="size-3.5" /> Lưu
        </Button>
        {configured ? (
          <Button size="sm" variant="outline" onClick={() => void clear()} disabled={busy} aria-label={`Xoá ${label}`}>
            <Trash2 className="size-3.5" />
          </Button>
        ) : null}
      </div>
    </div>
  );
}

export function SettingsPage() {
  const queryClient = useQueryClient();
  const keys = useApp((s) => s.keys);
  const settings = useApp((s) => s.settings);
  const sidecar = useApp((s) => s.sidecar);
  const version = useApp((s) => s.version);
  const setSettingLocal = useApp((s) => s.setSettingLocal);
  const setKeys = useApp((s) => s.setKeys);
  const applyTheme = useApp((s) => s.applyTheme);
  const theme = useApp((s) => s.theme);

  const dataSources = keys.filter((k) => k.kind === "data");

  const demoMode = settings.demo_mode ?? "auto";
  const [sourcesPrefs, setSourcesPrefs] = useState(settings.sources_prefs ?? "");
  const [budget, setBudget] = useState(settings.daily_budget_usd ?? "2");
  const [restarting, setRestarting] = useState(false);

  useEffect(() => {
    setSourcesPrefs(settings.sources_prefs ?? "");
  }, [settings.sources_prefs]);
  useEffect(() => {
    setBudget(settings.daily_budget_usd ?? "2");
  }, [settings.daily_budget_usd]);

  const saveSetting = async (key: string, value: string, okMessage?: string) => {
    try {
      await api.settings.set(key, value);
      setSettingLocal(key, value);
      if (okMessage) toast.success(okMessage);
    } catch (err) {
      toast.error(errorMessage(err));
    }
  };

  const changeDemoMode = async (mode: string) => {
    await saveSetting("demo_mode", mode, "Đã lưu chế độ dữ liệu — sidecar đang khởi động lại");
  };

  const saveSourcesPrefs = async () => {
    const normalized = sourcesPrefs
      .split(",")
      .map((s) => s.trim().toLowerCase())
      .filter((s) => ["fhsc", "ssi", "dnse", "tcbs"].includes(s));
    const unique = [...new Set(normalized)];
    const value = unique.join(",");
    setSourcesPrefs(value);
    await saveSetting("sources_prefs", value, value ? "Đã lưu thứ tự ưu tiên nguồn" : "Đã dùng thứ tự nguồn mặc định");
  };

  const saveBudget = async () => {
    const parsed = Number(budget.replace(",", "."));
    if (!Number.isFinite(parsed) || parsed < 0) {
      toast.error("Ngân sách phải là số không âm (USD).");
      return;
    }
    try {
      await api.ai.setBudget(parsed);
      setSettingLocal("daily_budget_usd", String(parsed));
      void queryClient.invalidateQueries({ queryKey: ["ai-status"] });
      toast.success("Đã lưu ngân sách AI hàng ngày");
    } catch (err) {
      toast.error(errorMessage(err));
    }
  };

  const refreshKeys = async () => {
    try {
      setKeys(await api.keys.status());
      toast.success("Đã làm mới trạng thái khoá");
    } catch (err) {
      toast.error(errorMessage(err));
    }
  };

  const restartSidecar = async () => {
    setRestarting(true);
    try {
      await api.sidecarRestart();
      toast.info("Đang khởi động lại sidecar…");
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      window.setTimeout(() => setRestarting(false), 1500);
    }
  };

  const resetLayout = async () => {
    await saveSetting("layout_overview", "", "Đã đặt lại bố cục tổng quan về mặc định");
  };

  const stateLabel =
    sidecar.state === "ready"
      ? sidecar.demo
        ? "Đang chạy · dữ liệu DEMO"
        : `Đang chạy · nguồn ${sidecar.health?.activeSource || "—"}`
      : sidecar.state === "failed"
        ? "Lỗi"
        : "Đang khởi động / khởi động lại";

  return (
    <div className="h-full overflow-y-auto">
      <div className="mx-auto max-w-4xl space-y-4 px-5 py-5">
        {/* Data sources */}
        <Card>
          <CardHeader>
            <div>
              <CardTitle>
                <KeyRound className="size-4 text-primary" /> Nguồn dữ liệu thị trường
              </CardTitle>
              <CardSubtitle className="mt-1">
                Khoá được lưu trong kho bảo mật của hệ điều hành (Windows Credential Manager / macOS Keychain / Linux Secret Service),
                chỉ truyền vào tiến trình sidecar cục bộ. Không có dữ liệu cá nhân nào được gửi ra ngoài.
              </CardSubtitle>
            </div>
            <Button variant="outline" size="icon-sm" onClick={() => void refreshKeys()} aria-label="Làm mới trạng thái khoá">
              <RefreshCw className="size-3.5" />
            </Button>
          </CardHeader>
          <CardContent className="space-y-4">
            <div className="flex items-start gap-2 rounded-lg border border-border bg-muted/40 px-3 py-2.5 text-[11.5px] leading-relaxed text-muted-foreground">
              <ShieldCheck className="mt-0.5 size-4 shrink-0 text-primary" />
              <p>
                vnstock v6 dùng khoá riêng cho từng nguồn: <span className="font-mono">FHSC_API_KEY</span> (ưu tiên),{" "}
                <span className="font-mono">SSI_API_KEY</span> + <span className="font-mono">SSI_API_SECRET</span>,{" "}
                <span className="font-mono">DNSE_API_KEY</span> + <span className="font-mono">DNSE_API_SECRET</span>,{" "}
                <span className="font-mono">TCBS_API_KEY</span>. Đăng ký khoá tại trang nhà cung cấp tương ứng; ứng dụng tự chuyển nguồn khi
                một nguồn lỗi.
              </p>
            </div>
            {dataSources.map((src) => (
              <div key={src.id} className="rounded-xl border border-border bg-background/30 p-3.5">
                <div className="mb-2.5 flex items-start justify-between gap-3">
                  <div>
                    <p className="text-[13px] font-semibold text-foreground">{src.label}</p>
                    <p className="mt-0.5 text-[11.5px] leading-snug text-muted-foreground">{src.hint}</p>
                  </div>
                  {src.configured ? (
                    <Badge variant="up" className="normal-case">
                      Sẵn sàng
                    </Badge>
                  ) : (
                    <Badge variant="outline" className="normal-case">
                      Chưa có khoá
                    </Badge>
                  )}
                </div>
                <div className="space-y-3">
                  {src.fields.map((f) => (
                    <KeyFieldRow key={f.env} env={f.env} label={f.label} configured={f.configured} />
                  ))}
                </div>
              </div>
            ))}
          </CardContent>
        </Card>

        {/* Data mode */}
        <Card>
          <CardHeader>
            <div>
              <CardTitle>Chế độ dữ liệu</CardTitle>
              <CardSubtitle className="mt-1">Demo dùng dữ liệu mô phỏng có gắn nhãn; dữ liệu thật cần ít nhất một khoá nguồn ở trên.</CardSubtitle>
            </div>
            <Badge variant={sidecar.state === "failed" ? "down" : sidecar.demo ? "demo" : "up"} className="normal-case">
              {stateLabel}
            </Badge>
          </CardHeader>
          <CardContent className="space-y-4">
            <div className="grid gap-2 sm:grid-cols-3" role="radiogroup" aria-label="Chế độ dữ liệu">
              {[
                { id: "auto", title: "Tự động", desc: "Dữ liệu thật khi có khoá, ngược lại dùng demo." },
                { id: "on", title: "Luôn Demo", desc: "Dùng dữ liệu mô phỏng để xem thử giao diện." },
                { id: "off", title: "Luôn dữ liệu thật", desc: "Bắt buộc dùng nguồn thật (cần khoá hợp lệ)." },
              ].map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  role="radio"
                  aria-checked={demoMode === opt.id}
                  onClick={() => void changeDemoMode(opt.id)}
                  className={cn(
                    "rounded-xl border px-3 py-2.5 text-left transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring",
                    demoMode === opt.id ? "border-primary/60 bg-accent" : "border-border bg-background/30 hover:bg-accent/40",
                  )}
                >
                  <p className="text-xs font-semibold text-foreground">{opt.title}</p>
                  <p className="mt-0.5 text-[11px] leading-snug text-muted-foreground">{opt.desc}</p>
                </button>
              ))}
            </div>

            <div className="grid gap-3 sm:grid-cols-[1fr_auto] sm:items-end">
              <div className="space-y-1.5">
                <label htmlFor="sources-prefs" className="text-xs font-medium text-foreground/90">
                  Thứ tự ưu tiên nguồn <span className="font-mono text-[10px] text-muted-foreground/70">VN_COPILOT_SOURCES</span>
                </label>
                <input
                  id="sources-prefs"
                  value={sourcesPrefs}
                  onChange={(e) => setSourcesPrefs(e.target.value.toLowerCase())}
                  placeholder="fhsc,ssi,dnse,tcbs"
                  spellCheck={false}
                  className="h-9 w-full rounded-lg border border-border bg-background/60 px-3 font-mono text-xs text-foreground outline-none placeholder:text-muted-foreground/50 focus:border-primary/60 focus:ring-2 focus:ring-ring"
                />
              </div>
              <Button variant="secondary" size="sm" onClick={() => void saveSourcesPrefs()}>
                <Save className="size-3.5" /> Lưu thứ tự nguồn
              </Button>
            </div>

            <div className="flex flex-wrap items-center gap-2 border-t border-border/70 pt-3">
              <Button variant="outline" size="sm" onClick={() => void restartSidecar()} disabled={restarting}>
                <RefreshCw className={cn("size-3.5", restarting && "animate-spin")} /> Khởi động lại sidecar
              </Button>
              <span className="text-[11px] text-muted-foreground">
                Sidecar chạy cục bộ tại <span className="num">127.0.0.1:{sidecar.port ?? "—"}</span>
                {sidecar.health?.notes?.length ? ` · ${sidecar.health.notes[0]}` : ""}
              </span>
            </div>
            {sidecar.error ? (
              <p className="rounded-lg border border-down/30 bg-down-soft px-3 py-2 text-xs text-down" role="alert">
                {sidecar.error}
              </p>
            ) : null}
          </CardContent>
        </Card>

        {/* AI assistant */}
        <Card>
          <CardHeader>
            <div>
              <CardTitle>Trợ lý AI (OpenCode)</CardTitle>
              <CardSubtitle className="mt-1">
                Dùng dịch vụ OpenCode đang chạy trên máy; không cần khoá Anthropic API. Mỗi phân tích hiển thị ước tính chi phí; ngân
                sách ngày chặn gọi vượt hạn mức.
              </CardSubtitle>
            </div>
          </CardHeader>
          <CardContent className="space-y-4">
            <div className="flex items-start gap-2 rounded-lg border border-border bg-muted/40 px-3 py-2.5 text-[11.5px] leading-relaxed text-muted-foreground">
              <ShieldCheck className="mt-0.5 size-4 shrink-0 text-primary" />
              <p>
                Cài đặt và mở OpenCode trên máy để bật trợ lý AI. Ứng dụng kết nối tới dịch vụ OpenCode cục bộ (thông tin kết nối trong
                thư mục trạng thái OpenCode), tạo phiên với toàn bộ công cụ bị chặn và chỉ gửi bối cảnh dữ liệu do ứng dụng lấy sẵn. Mô
                hình mặc định là <span className="font-mono">opencode/deepseek-v4.1-flash-free</span> (miễn phí), đổi trong{" "}
                <span className="font-mono">config/models.toml</span>. Hết hạn mức model miễn phí sẽ hiển thị thông báo rõ để thử lại
                sau hoặc đổi model.
              </p>
            </div>
            <div className="grid gap-3 sm:grid-cols-[1fr_auto] sm:items-end">
              <div className="space-y-1.5">
                <label htmlFor="daily-budget" className="text-xs font-medium text-foreground/90">
                  Ngân sách AI hàng ngày (USD)
                </label>
                <input
                  id="daily-budget"
                  value={budget}
                  onChange={(e) => setBudget(e.target.value)}
                  inputMode="decimal"
                  className="num h-9 w-full rounded-lg border border-border bg-background/60 px-3 text-xs text-foreground outline-none focus:border-primary/60 focus:ring-2 focus:ring-ring"
                />
                <p className="text-[11px] text-muted-foreground/80">Đặt 0 để chặn mọi yêu cầu AI. Chi phí ước tính theo bảng giá khai báo trong `config/models.toml` (model miễn phí có giá 0).</p>
              </div>
              <Button variant="secondary" size="sm" onClick={() => void saveBudget()}>
                <Save className="size-3.5" /> Lưu ngân sách
              </Button>
            </div>
          </CardContent>
        </Card>

        {/* Local model insights */}
        <LocalModelCard />

        {/* UI */}
        <Card>
          <CardHeader>
            <div>
              <CardTitle>Giao diện &amp; bố cục</CardTitle>
              <CardSubtitle className="mt-1">Giao diện tối là mặc định. Bố cục tổng quan được lưu cục bộ sau khi kéo/thả.</CardSubtitle>
            </div>
          </CardHeader>
          <CardContent className="flex flex-wrap items-center gap-2">
            <Button variant={theme === "dark" ? "default" : "outline"} size="sm" onClick={() => applyTheme("dark")}>
              Tối (mặc định)
            </Button>
            <Button variant={theme === "light" ? "default" : "outline"} size="sm" onClick={() => applyTheme("light")}>
              Sáng
            </Button>
            <span className="mx-1 h-5 w-px bg-border" />
            <Button variant="outline" size="sm" onClick={() => void resetLayout()}>
              <RotateCcw className="size-3.5" /> Đặt lại bố cục tổng quan
            </Button>
          </CardContent>
        </Card>

        {/* About */}
        <Card>
          <CardHeader>
            <div>
              <CardTitle>Giới thiệu &amp; miễn trừ</CardTitle>
            </div>
          </CardHeader>
          <CardContent className="space-y-2 text-xs leading-relaxed text-muted-foreground">
            <p>
              <strong className="text-foreground">VN Market Copilot</strong> v{version || "0.1.0"} — ứng dụng desktop cục bộ: Rust + Tauri, giao
              diện React, sidecar Python (vnstock) và dịch vụ OpenCode cục bộ cho trợ lý AI. Toàn bộ danh mục, cài đặt và lịch sử phân tích lưu trong SQLite trên máy bạn.
            </p>
            <p className="rounded-lg border border-warn/25 bg-warn-soft px-3 py-2 text-warn">
              Ứng dụng chỉ cung cấp thông tin và phân tích kỹ thuật mang tính tham khảo. Nội dung từ AI có thể sai sót và{" "}
              <strong>không phải là khuyến nghị đầu tư</strong>. Dữ liệu chế độ Demo là dữ liệu mô phỏng.
            </p>
            <p className="text-[11px] text-muted-foreground/70">
              Phím tắt: Ctrl+K bảng lệnh · Alt+1…4 chuyển trang · Ctrl+Shift+T đổi giao diện sáng/tối.
            </p>
          </CardContent>
        </Card>
      </div>
    </div>
  );
}
