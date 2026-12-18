import * as React from "react";
import { AlertTriangle, Inbox, Loader2, RefreshCw, WifiOff } from "lucide-react";
import { Badge } from "./badge";
import { Button } from "./button";
import { cn } from "@/lib/utils";
import { ApiErr, errorMessage } from "@/lib/api";
import type { Meta } from "@/lib/types";

export function Skeleton({ className, ...props }: React.HTMLAttributes<HTMLDivElement>) {
  return <div className={cn("skeleton h-4 w-full", className)} {...props} />;
}

export function Spinner({ className }: { className?: string }) {
  return <Loader2 className={cn("size-4 animate-spin text-muted-foreground", className)} />;
}

export function LoadingBlock({ label = "Đang tải…", className }: { label?: string; className?: string }) {
  return (
    <div className={cn("flex items-center justify-center gap-2 py-10 text-sm text-muted-foreground", className)}>
      <Spinner />
      <span>{label}</span>
    </div>
  );
}

export function EmptyState({
  title,
  description,
  icon,
  action,
  className,
}: {
  title: string;
  description?: string;
  icon?: React.ReactNode;
  action?: React.ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex flex-col items-center justify-center gap-2 px-4 py-10 text-center", className)}>
      <div className="mb-1 grid size-10 place-items-center rounded-xl border border-border bg-muted/60 text-muted-foreground">
        {icon ?? <Inbox className="size-5" />}
      </div>
      <p className="text-sm font-medium text-foreground">{title}</p>
      {description ? <p className="max-w-sm text-xs leading-relaxed text-muted-foreground">{description}</p> : null}
      {action ? <div className="mt-2">{action}</div> : null}
    </div>
  );
}

export function ErrorState({
  error,
  onRetry,
  compact,
  className,
}: {
  error: unknown;
  onRetry?: () => void;
  compact?: boolean;
  className?: string;
}) {
  const apiErr = ApiErr.from(error);
  const offline = apiErr.code === "SIDECAR_UNAVAILABLE" || apiErr.code === "TIMEOUT";
  return (
    <div
      role="alert"
      className={cn(
        "flex flex-col items-center justify-center gap-2 text-center",
        compact ? "px-3 py-4" : "px-4 py-8",
        className,
      )}
    >
      <div className="grid size-9 place-items-center rounded-xl border border-down/25 bg-down-soft text-down">
        {offline ? <WifiOff className="size-4" /> : <AlertTriangle className="size-4" />}
      </div>
      <p className="text-sm font-medium text-foreground">{apiErr.userMessage}</p>
      {apiErr.code && apiErr.code !== "INTERNAL" ? (
        <code className="text-[10.5px] text-muted-foreground/80">{apiErr.code}</code>
      ) : null}
      {onRetry ? (
        <Button variant="outline" size="sm" className="mt-1" onClick={onRetry}>
          <RefreshCw className="size-3.5" /> Thử lại
        </Button>
      ) : null}
    </div>
  );
}

export function InlineError({ error }: { error: unknown }) {
  return <p className="text-xs text-down">{errorMessage(error)}</p>;
}

/** Small "stale / demo" marker for an envelope meta. Stale data stays visible. */
export function MetaBadges({ meta, className }: { meta?: Meta | null; className?: string }) {
  if (!meta) return null;
  const stale = meta.stale;
  const demo = meta.demo;
  if (!stale && !demo) return null;
  return (
    <span className={cn("inline-flex items-center gap-1.5", className)}>
      {demo ? <Badge variant="demo">Demo</Badge> : null}
      {stale ? (
        <Badge variant="warn" title="Dữ liệu cũ, đang chờ làm mới">
          Dữ liệu cũ
        </Badge>
      ) : null}
    </span>
  );
}
