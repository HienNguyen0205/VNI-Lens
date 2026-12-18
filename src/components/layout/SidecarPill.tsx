import { useState } from "react";
import { RefreshCw, Server } from "lucide-react";
import { toast } from "sonner";
import { api, errorMessage } from "@/lib/api";
import { useApp } from "@/store/app";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

export function SidecarPill() {
  const sidecar = useApp((s) => s.sidecar);
  const [busy, setBusy] = useState(false);

  const state = sidecar.state;
  const demo = sidecar.demo;
  const label =
    state === "ready"
      ? demo
        ? "Demo"
        : "Trực tiếp"
      : state === "starting"
        ? "Đang khởi động…"
        : state === "restarting"
          ? "Đang khởi động lại…"
          : "Sidecar lỗi";
  const dotClass =
    state === "ready"
      ? demo
        ? "bg-warn"
        : "bg-up"
      : state === "failed"
        ? "bg-down"
        : "bg-warn animate-pulse";

  const health = sidecar.health;
  const restart = async () => {
    setBusy(true);
    try {
      await api.sidecarRestart();
      toast.info("Đang khởi động lại sidecar…");
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          className={cn(
            "inline-flex h-8 items-center gap-2 rounded-lg border border-border bg-card px-2.5 text-xs font-medium transition-colors hover:bg-accent outline-none focus-visible:ring-2 focus-visible:ring-ring",
            state === "failed" && "border-down/40 text-down",
          )}
          aria-label={`Trạng thái sidecar: ${label}`}
        >
          <span className={cn("status-dot", dotClass)} />
          <span>{label}</span>
        </button>
      </TooltipTrigger>
      <TooltipContent side="bottom" className="w-72 space-y-2">
        <div className="flex items-center gap-2 font-medium">
          <Server className="size-3.5 text-primary" />
          Sidecar dữ liệu {state === "ready" ? "đang chạy" : state === "failed" ? "gặp lỗi" : "đang chuẩn bị"}
        </div>
        {state === "ready" && health ? (
          <div className="space-y-1 text-muted-foreground">
            <p>
              Nguồn: <span className="text-foreground">{health.demo ? "Demo (dữ liệu mô phỏng)" : health.activeSource || "chưa có"}</span>
            </p>
            <p>
              Cổng nội bộ: <span className="num text-foreground">{sidecar.port ?? "—"}</span> · v{health.version}
            </p>
            {health.vnstockVersion ? <p>vnstock {health.vnstockVersion}</p> : null}
            {health.notes.slice(0, 2).map((n) => (
              <p key={n} className="text-[11px] leading-snug">
                {n}
              </p>
            ))}
          </div>
        ) : null}
        {sidecar.error ? <p className="text-[11px] leading-snug text-down">{sidecar.error}</p> : null}
        {state !== "starting" ? (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              void restart();
            }}
            disabled={busy}
            className="inline-flex items-center gap-1.5 rounded-md border border-border px-2 py-1 text-[11px] text-foreground hover:bg-accent disabled:opacity-50"
          >
            <RefreshCw className={cn("size-3", busy && "animate-spin")} /> Khởi động lại sidecar
          </button>
        ) : null}
      </TooltipContent>
    </Tooltip>
  );
}
