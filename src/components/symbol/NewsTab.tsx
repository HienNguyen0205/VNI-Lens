import { CalendarClock, ExternalLink, Newspaper } from "lucide-react";
import { useNews } from "@/hooks/queries";
import { fmtDateTime, timeAgo } from "@/lib/format";
import { Badge } from "@/components/ui/badge";
import { EmptyState, ErrorState, MetaBadges, Skeleton } from "@/components/ui/states";

export function NewsTab({ symbol }: { symbol: string }) {
  const query = useNews(symbol);
  if (query.isPending) {
    return (
      <div className="space-y-3">
        {Array.from({ length: 4 }).map((_, i) => (
          <div key={i} className="space-y-1.5">
            <Skeleton className="h-4 w-2/3" />
            <Skeleton className="h-3 w-full" />
            <Skeleton className="h-3 w-1/3" />
          </div>
        ))}
      </div>
    );
  }
  if (query.isError) return <ErrorState compact error={query.error} onRetry={() => void query.refetch()} />;
  const env = query.data;
  const items = env?.data ?? [];
  if (items.length === 0) {
    return <EmptyState icon={<Newspaper className="size-5" />} title="Chưa có tin tức & sự kiện" description="Nguồn dữ liệu hiện tại không trả về tin tức hoặc sự kiện doanh nghiệp cho mã này." className="py-8" />;
  }
  const eventsOnly = items.every((i) => i.kind === "event");
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-[11px] text-muted-foreground">{items.length} mục</span>
        <MetaBadges meta={env?.meta} />
      </div>
      {eventsOnly ? (
        <p className="flex items-start gap-2 rounded-lg border border-border bg-muted/40 px-3 py-2 text-[11px] leading-snug text-muted-foreground">
          <CalendarClock className="mt-0.5 size-3.5 shrink-0 text-primary" />
          Nguồn hiện tại chỉ cung cấp <strong className="mx-1 font-medium text-foreground">sự kiện doanh nghiệp</strong> (cổ tức, đại hội, chốt danh sách…), chưa có bản tin đầy đủ.
        </p>
      ) : null}
      <ul className="divide-y divide-border/60">
        {items.map((item) => (
          <li key={item.id} className="group py-3 first:pt-0 last:pb-0">
            <div className="flex items-start justify-between gap-3">
              <div className="min-w-0 space-y-1">
                <div className="flex flex-wrap items-center gap-1.5">
                  <Badge variant={item.kind === "event" ? "warn" : "default"} className="normal-case">
                    {item.kind === "event" ? "Sự kiện" : "Tin tức"}
                  </Badge>
                  {item.sentiment ? (
                    <Badge variant={item.sentiment === "positive" ? "up" : item.sentiment === "negative" ? "down" : "outline"} className="normal-case">
                      {item.sentiment === "positive" ? "Tích cực" : item.sentiment === "negative" ? "Tiêu cực" : "Trung tính"}
                    </Badge>
                  ) : null}
                  <h4 className="text-[13px] font-semibold leading-snug text-foreground">{item.title}</h4>
                </div>
                {item.summary ? <p className="text-xs leading-relaxed text-muted-foreground">{item.summary}</p> : null}
                <p className="flex items-center gap-2 text-[10.5px] text-muted-foreground/80">
                  <span>{item.source}</span>
                  <span>·</span>
                  <span title={fmtDateTime(item.publishedAt)}>{timeAgo(item.publishedAt)}</span>
                  <span>·</span>
                  <span className="num">{fmtDateTime(item.publishedAt)}</span>
                </p>
              </div>
              {item.url ? (
                <a
                  href={item.url}
                  target="_blank"
                  rel="noreferrer noopener"
                  className="mt-0.5 inline-flex shrink-0 items-center gap-1 rounded-md border border-border px-2 py-1 text-[11px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                >
                  Đọc <ExternalLink className="size-3" />
                </a>
              ) : null}
            </div>
          </li>
        ))}
      </ul>
    </div>
  );
}
