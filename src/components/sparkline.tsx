import { sparklinePoints, sparklineTrend } from "@/lib/sparkline";
import { cn } from "@/lib/utils";

export function Sparkline({
  closes,
  width = 96,
  height = 28,
  className,
}: {
  closes: number[] | undefined;
  width?: number;
  height?: number;
  className?: string;
}) {
  const points = closes ? sparklinePoints(closes, width, height, 2.5) : "";
  if (!points) {
    return <span className={cn("inline-block text-center text-[11px] text-muted-foreground/50", className)} style={{ width, height, lineHeight: `${height}px` }}>—</span>;
  }
  const trend = sparklineTrend(closes ?? []);
  const stroke = trend === "up" ? "var(--up)" : trend === "down" ? "var(--down)" : "var(--flat)";
  const last = points.split(" ").pop()?.split(",") ?? ["0", "0"];
  return (
    <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} className={cn("inline-block shrink-0 overflow-visible", className)} aria-hidden="true">
      <polyline points={points} fill="none" stroke={stroke} strokeWidth="1.5" strokeLinejoin="round" strokeLinecap="round" opacity="0.9" />
      <circle cx={last[0]} cy={last[1]} r="1.8" fill={stroke} />
    </svg>
  );
}
