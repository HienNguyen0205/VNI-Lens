import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Cpu, RefreshCw } from "lucide-react";
import { toast } from "sonner";
import { api, errorMessage } from "@/lib/api";
import type { LocalStatus } from "@/lib/types";
import { fmtDateTime, fmtDecimal } from "@/lib/format";
import { useLocalStatusQuery } from "@/hooks/queries";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Switch } from "@/components/ui/switch";
import { Card, CardContent, CardHeader, CardTitle, CardSubtitle } from "@/components/ui/card";

function mb(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(value)) return "—";
  return value >= 1024 ? `${fmtDecimal(value / 1024, 2)} GB` : `${fmtDecimal(value, 0)} MB`;
}

function Stat({ label, value, hint }: { label: string; value: string; hint?: string }) {
  return (
    <div className="rounded-lg border border-border bg-background/40 px-2.5 py-2">
      <p className="text-[9.5px] uppercase tracking-wider text-muted-foreground">{label}</p>
      <p className="num mt-0.5 truncate text-[12px] font-medium text-foreground" title={value}>
        {value}
      </p>
      {hint ? <p className="mt-0.5 truncate text-[10px] text-muted-foreground">{hint}</p> : null}
    </div>
  );
}

function statusBadge(status: LocalStatus): { label: string; variant: "up" | "warn" | "outline" | "down" } {
  if (!status.enabled) return { label: "Đang tắt — dùng mẫu Rust", variant: "outline" };
  if (status.ollamaAvailable === false) return { label: "Không kết nối Ollama — dùng mẫu", variant: "warn" };
  if (status.fallbackReason) return { label: "Đang dùng mẫu dự phòng", variant: "warn" };
  if (status.pausedForThermal) return { label: "Tạm dừng nền do nhiệt độ", variant: "warn" };
  return { label: "Sẵn sàng viết lại", variant: "up" };
}

export function LocalModelCard() {
  const queryClient = useQueryClient();
  const query = useLocalStatusQuery();
  const status = query.data;
  const [busy, setBusy] = useState(false);

  const applyStatus = (next: LocalStatus) => {
    queryClient.setQueryData(["local-status"], next);
    void queryClient.invalidateQueries({ queryKey: ["insight"] });
  };

  const setEnabled = async (next: boolean) => {
    setBusy(true);
    try {
      const res = await api.local.setEnabled(next);
      applyStatus(res);
      toast.success(
        next
          ? "Đã bật model local — đang tự kiểm tra tốc độ từng hồ sơ"
          : "Đã tắt model local — nhận định dùng mẫu Rust",
      );
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const recheck = async () => {
    setBusy(true);
    try {
      const res = await api.local.recheck();
      applyStatus(res);
      if (res.fallbackReason) toast.warning(res.fallbackReason);
      else toast.success("Đã kiểm tra lại Ollama và tốc độ model local");
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const badge = status ? statusBadge(status) : null;

  return (
    <Card>
      <CardHeader className="items-start">
        <div>
          <CardTitle>
            <Cpu className="size-4 text-primary" /> Model local cho nhận định (Ollama)
          </CardTitle>
          <CardSubtitle className="mt-1">
            Mặc định “Nhận định” do mẫu Rust tính từ số liệu đã có (nhanh, chính xác). Khi bật, model local chỉ viết lại cách diễn đạt;
            số liệu, điểm và kết luận giữ nguyên từ mẫu. Model tối đa 8B Q4, chạy tuần tự một model mỗi lúc.
          </CardSubtitle>
        </div>
        <div className="flex shrink-0 items-center gap-2">
          <label htmlFor="local-model-toggle" className="text-[11px] text-muted-foreground">
            Bật model local
          </label>
          <Switch
            id="local-model-toggle"
            checked={status?.enabled ?? false}
            disabled={busy || !status}
            onCheckedChange={(v) => void setEnabled(v)}
            aria-label="Bật model local"
          />
        </div>
      </CardHeader>
      <CardContent className="space-y-3.5">
        {!status ? (
          <p className="text-xs text-muted-foreground">{query.isError ? errorMessage(query.error) : "Đang đọc trạng thái model local…"}</p>
        ) : (
          <>
            <div className="flex flex-wrap items-center gap-2">
              {badge ? (
                <Badge variant={badge.variant} className="normal-case">
                  {badge.label}
                </Badge>
              ) : null}
              <Button variant="outline" size="sm" onClick={() => void recheck()} disabled={busy}>
                <RefreshCw className={busy ? "size-3.5 animate-spin" : "size-3.5"} /> Kiểm tra lại (Ollama + tốc độ)
              </Button>
              <span className="text-[11px] text-muted-foreground">
                Ollama: <span className="num">{status.baseUrl}</span>
                {status.ollamaAvailable === true ? ` · v${status.ollamaVersion ?? "?"}` : status.ollamaAvailable === false ? " · không phản hồi" : ""}
              </span>
            </div>

            {status.configError ? (
              <p className="rounded-lg border border-down/30 bg-down-soft px-3 py-2 text-xs text-down" role="alert">
                Lỗi cấu hình model: {status.configError}
              </p>
            ) : null}
            {status.fallbackReason ? (
              <p className="rounded-lg border border-warn/30 bg-warn-soft px-3 py-2 text-xs text-warn" role="status">
                {status.fallbackReason}
              </p>
            ) : null}

            <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
              <Stat
                label="Hồ sơ hoạt động"
                value={status.activeProfile ? `${status.activeProfile}` : "—"}
                hint={status.activeModel ?? "chưa gọi model"}
              />
              <Stat
                label="Model đang nạp"
                value={status.loadedModel ?? "Chưa nạp"}
                hint={status.gpuRatioPct != null ? `${fmtDecimal(status.gpuRatioPct, 0)}% GPU / ${fmtDecimal(100 - status.gpuRatioPct, 0)}% CPU` : "chưa có tỉ lệ GPU/CPU"}
              />
              <Stat
                label="VRAM đang dùng"
                value={mb(status.vramUsedMb)}
                hint={`RAM ${mb(status.ramUsedMb)} / ${mb(status.ramTotalMb)}`}
              />
              <Stat
                label="Nhiệt độ GPU"
                value={status.gpuTempC != null ? `${fmtDecimal(status.gpuTempC, 0)}°C` : "—"}
                hint={`Tải GPU ${status.gpuUtilPct != null ? `${fmtDecimal(status.gpuUtilPct, 0)}%` : "—"}${status.pausedForThermal ? " · tạm dừng nền" : ""}`}
              />
              <Stat
                label="Hàng đợi"
                value={`${status.queueLen} tác vụ`}
                hint={status.backgroundBusy ? "đang viết lại nền" : "rảnh"}
              />
              <Stat
                label="Viết lại nền"
                value={`≥ ${fmtDecimal(status.minRefreshSecs / 60, 1)} phút · lệch điểm ≥ ${fmtDecimal(status.scoreDeltaThreshold, 0)}`}
                hint={status.lastRewriteAt ? `lần cuối ${fmtDateTime(status.lastRewriteAt)}` : "chưa viết lại"}
              />
              <Stat
                label="Mô hình"
                value="≤ 8B Q4"
                hint="OLLAMA_NUM_PARALLEL=1 · MAX_LOADED_MODELS=1"
              />
              <Stat
                label="Quyền ưu tiên"
                value="Yêu cầu người dùng trước"
                hint="nền tạm dừng khi bạn bấm viết lại"
              />
            </div>

            <div className="space-y-2">
              {status.profiles.map((p) => (
                <div key={p.name} className="rounded-xl border border-border bg-background/30 px-3 py-2.5">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="min-w-0">
                      <p className="text-xs font-semibold text-foreground">
                        {p.label} <span className="font-mono text-[10px] font-normal text-muted-foreground">· {p.name}</span>
                      </p>
                      <p className="mt-0.5 truncate font-mono text-[10.5px] text-muted-foreground">{p.model}</p>
                    </div>
                    <div className="flex items-center gap-2">
                      <span className="num text-[11px] text-muted-foreground">
                        {p.benchmarkTps != null ? `${fmtDecimal(p.benchmarkTps, 1)} tok/s` : "chưa đo"} / ngưỡng {fmtDecimal(p.minTokensPerSec, 1)}
                      </span>
                      <Badge variant={p.benchmarkOk ? "up" : p.status === "not_benchmarked" ? "outline" : "warn"} className="normal-case">
                        {p.benchmarkOk ? "Đạt tốc độ" : p.status === "not_benchmarked" ? "Chưa kiểm tra" : p.status === "missing" ? "Thiếu model" : "Không đạt"}
                      </Badge>
                    </div>
                  </div>
                  <p className="mt-1 text-[10.5px] text-muted-foreground">
                    {fmtDecimal(p.paramsB, 1)}B · ctx {p.numCtx} · tối đa {p.maxOutputTokens} token trả lời
                    {p.benchmarkAt ? ` · đo lúc ${fmtDateTime(p.benchmarkAt)}` : ""}
                  </p>
                  {p.detail ? <p className="mt-1 text-[10.5px] leading-snug text-warn">{p.detail}</p> : null}
                </div>
              ))}
            </div>

            {status.ollamaInstallHint ? (
              <div className="rounded-lg border border-border bg-muted/40 px-3 py-2.5 text-[11px] leading-relaxed text-muted-foreground">
                <p>{status.ollamaInstallHint}</p>
                <p className="mt-1">
                  Khi chạy Ollama, đặt biến môi trường{" "}
                  <span className="font-mono">OLLAMA_NUM_PARALLEL=1</span> và{" "}
                  <span className="font-mono">OLLAMA_MAX_LOADED_MODELS=1</span> để giới hạn một model tuần tự trên GPU 4GB.
                </p>
              </div>
            ) : null}

            <p className="text-[11px] leading-relaxed text-muted-foreground/80">
              Model chạy hoàn toàn trên máy qua Ollama (<span className="font-mono">127.0.0.1</span>), không gửi dữ liệu ra ngoài. Nếu tốc
              độ đo dưới ngưỡng, model tự tắt và nhận định quay về mẫu Rust. Ngưỡng và model sửa trong{" "}
              <span className="font-mono">config/models.toml</span>. Nhiệt độ GPU chạm ngưỡng sẽ tạm dừng viết lại nền, không chặn yêu cầu
              của bạn.
            </p>
          </>
        )}
      </CardContent>
    </Card>
  );
}
