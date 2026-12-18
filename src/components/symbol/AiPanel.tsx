import { useState, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, Bot, Check, KeyRound, Send, Sparkles, Trash2, X } from "lucide-react";
import { toast } from "sonner";
import { api, errorMessage } from "@/lib/api";
import { fmtDateTime, fmtDecimal, fmtPrice, fmtUsd } from "@/lib/format";
import type { AnalysisRecord, AnalysisResult, AnalysisScenario } from "@/lib/types";
import { useAiHistory, useAiStatusQuery } from "@/hooks/queries";
import { useApp, useSidecarReady, type ChatEntry } from "@/store/app";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Card, CardContent, CardHeader, CardTitle, CardSubtitle } from "@/components/ui/card";
import { ErrorState, Spinner } from "@/components/ui/states";
import { cn } from "@/lib/utils";

const DISCLAIMER = "Thông tin mang tính tham khảo, không phải khuyến nghị đầu tư.";
const MAX_CHAT_CHARS = 8000;
const MAX_CHAT_MESSAGES = 24;
const EMPTY_CHAT: ChatEntry[] = [];

const TOOL_LABELS: Record<string, string> = {
  get_quote: "Báo giá",
  get_ohlcv: "Nến giá",
  get_indicators: "Chỉ báo",
  get_financials: "Cơ bản",
  get_news: "Tin/sự kiện",
  get_market_breadth: "Độ rộng",
  get_foreign_flow: "Khối ngoại",
  get_overview: "Tổng quan",
  quote: "Báo giá",
  ohlcv_1D: "Nến ngày",
  indicators_1D: "Chỉ báo 1D",
  financials: "Cơ bản",
  news: "Tin/sự kiện",
  breadth: "Độ rộng",
  foreign: "Khối ngoại",
  overview: "Tổng quan",
};

interface ToolEvent {
  name: string;
  summary: string;
  ok: boolean;
}

function toolLabel(name: string): string {
  return TOOL_LABELS[name] ?? name;
}

function ToolChips({ tools, className }: { tools: ToolEvent[]; className?: string }) {
  if (tools.length === 0) return null;
  return (
    <div className={cn("flex flex-wrap gap-1.5", className)}>
      {tools.map((t, i) => (
        <span
          key={`${t.name}-${i}`}
          title={t.summary}
          className={cn(
            "inline-flex max-w-full items-center gap-1 rounded-md border px-1.5 py-0.5 text-[10.5px]",
            t.ok ? "border-border bg-muted/60 text-muted-foreground" : "border-down/30 bg-down-soft text-down",
          )}
        >
          {t.ok ? <Check className="size-3 shrink-0" /> : <X className="size-3 shrink-0" />}
          <span className="font-medium text-foreground/80">{toolLabel(t.name)}</span>
          <span className="truncate">{t.summary}</span>
        </span>
      ))}
    </div>
  );
}

function parseAnalysis(record: AnalysisRecord): AnalysisResult | null {
  const raw = record.resultJson as Partial<AnalysisResult> | null | undefined;
  if (!raw || typeof raw !== "object") return null;
  if (!raw.trend || typeof raw.trend !== "object") return null;
  if (!raw.support_resistance || typeof raw.support_resistance !== "object") return null;
  if (!raw.scenarios || typeof raw.scenarios !== "object") return null;
  return raw as AnalysisResult;
}

function fmtLevel(value: number): string {
  if (!Number.isFinite(value)) return "—";
  return Number.isInteger(value) ? fmtDecimal(value, 0) : fmtPrice(value, true);
}

function ScenarioCard({
  title,
  scenario,
  tone,
}: {
  title: string;
  scenario: AnalysisScenario | undefined;
  tone: "up" | "down" | "flat";
}) {
  if (!scenario) return null;
  const prob = scenario.probability;
  return (
    <div
      className={cn(
        "rounded-xl border p-3",
        tone === "up" ? "border-up/25 bg-up-soft/40" : tone === "down" ? "border-down/25 bg-down-soft/40" : "border-border bg-muted/40",
      )}
    >
      <div className="flex items-center justify-between gap-2">
        <p className={cn("text-xs font-semibold", tone === "up" ? "text-up" : tone === "down" ? "text-down" : "text-foreground")}>
          {title}
          {scenario.name ? ` · ${scenario.name}` : ""}
        </p>
        {prob != null && Number.isFinite(prob) ? (
          <span className="num text-[10.5px] text-muted-foreground">{fmtDecimal(prob, Number.isInteger(prob) ? 0 : 1)}%</span>
        ) : null}
      </div>
      <p className="mt-1.5 text-[11.5px] leading-relaxed text-foreground/85">{scenario.thesis || "—"}</p>
      <dl className="mt-2 space-y-1 text-[11px]">
        <div className="flex gap-1.5">
          <dt className="shrink-0 text-muted-foreground">Mục tiêu:</dt>
          <dd className="num text-foreground/90">{scenario.target || "—"}</dd>
        </div>
        <div className="flex gap-1.5">
          <dt className="shrink-0 text-muted-foreground">Vô hiệu hoá:</dt>
          <dd className="text-foreground/90">{scenario.invalidation || "—"}</dd>
        </div>
      </dl>
    </div>
  );
}

function AnalysisView({ record }: { record: AnalysisRecord }) {
  const result = parseAnalysis(record);
  if (!result) {
    return (
      <div className="rounded-xl border border-border bg-muted/40 p-3 text-xs text-muted-foreground">
        Không đọc được kết quả phân tích đã lưu (có thể từ phiên bản dữ liệu cũ).
      </div>
    );
  }
  const confidence = Math.max(0, Math.min(1, Number.isFinite(result.confidence) ? result.confidence : 0));
  const supports = result.support_resistance?.supports ?? [];
  const resistances = result.support_resistance?.resistances ?? [];
  const risks = result.key_risks ?? [];
  const used = result.data_used ?? [];
  const missing = result.missing_data ?? [];
  const timestamps = result.data_timestamps ? Object.entries(result.data_timestamps) : [];

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[10.5px] text-muted-foreground">
        <span>Phân tích lúc {fmtDateTime(record.createdAt)}</span>
        <Badge variant="outline" className="normal-case">
          {record.model}
        </Badge>
        <span className="num">~{fmtUsd(record.costUsd)}</span>
        <span className="num">
          {record.inputTokens.toLocaleString("vi-VN")} token vào / {record.outputTokens.toLocaleString("vi-VN")} token ra
        </span>
      </div>

      <div className="rounded-xl border border-border bg-background/40 p-3">
        <p className="text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">Xu hướng</p>
        <p className="mt-1 text-xs leading-relaxed text-foreground/90">{result.trend.summary || "—"}</p>
        <div className="mt-2 grid gap-1.5 text-[11.5px] sm:grid-cols-2">
          <p>
            <span className="text-muted-foreground">Ngắn hạn: </span>
            <span className="text-foreground/90">{result.trend.short_term || "—"}</span>
          </p>
          <p>
            <span className="text-muted-foreground">Trung hạn: </span>
            <span className="text-foreground/90">{result.trend.medium_term || "—"}</span>
          </p>
        </div>
      </div>

      <div className="grid gap-3 sm:grid-cols-2">
        <div className="rounded-xl border border-border bg-background/40 p-3">
          <div className="flex items-center justify-between">
            <p className="text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">Độ tin cậy</p>
            <span className="num text-xs font-semibold text-foreground">{Math.round(confidence * 100)}%</span>
          </div>
          <div className="mt-2 h-1.5 overflow-hidden rounded-full bg-muted">
            <div className="h-full rounded-full bg-primary" style={{ width: `${confidence * 100}%` }} />
          </div>
        </div>
        <div className="rounded-xl border border-border bg-background/40 p-3">
          <p className="text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">Hỗ trợ / Kháng cự</p>
          <div className="mt-1.5 space-y-1.5 text-[11.5px]">
            <p className="flex flex-wrap items-center gap-1.5">
              <span className="text-up">Hỗ trợ:</span>
              {supports.length > 0 ? (
                supports.map((v, i) => (
                  <span key={i} className="num rounded bg-up-soft px-1.5 py-0.5 text-up">
                    {fmtLevel(v)}
                  </span>
                ))
              ) : (
                <span className="text-muted-foreground">—</span>
              )}
            </p>
            <p className="flex flex-wrap items-center gap-1.5">
              <span className="text-down">Kháng cự:</span>
              {resistances.length > 0 ? (
                resistances.map((v, i) => (
                  <span key={i} className="num rounded bg-down-soft px-1.5 py-0.5 text-down">
                    {fmtLevel(v)}
                  </span>
                ))
              ) : (
                <span className="text-muted-foreground">—</span>
              )}
            </p>
          </div>
        </div>
      </div>

      <div className="grid gap-3 md:grid-cols-3">
        <ScenarioCard title="Kịch bản tăng" scenario={result.scenarios.bull} tone="up" />
        <ScenarioCard title="Kịch bản cơ sở" scenario={result.scenarios.base} tone="flat" />
        <ScenarioCard title="Kịch bản giảm" scenario={result.scenarios.bear} tone="down" />
      </div>

      {risks.length > 0 ? (
        <div className="rounded-xl border border-warn/25 bg-warn-soft/50 p-3">
          <p className="text-[10.5px] font-semibold uppercase tracking-wider text-warn">Rủi ro chính</p>
          <ul className="mt-1 list-disc space-y-0.5 pl-4 text-[11.5px] leading-relaxed text-foreground/85">
            {risks.map((risk, i) => (
              <li key={i}>{risk}</li>
            ))}
          </ul>
        </div>
      ) : null}

      <div className="space-y-1.5 text-[10.5px] text-muted-foreground">
        {used.length > 0 ? (
          <p className="flex flex-wrap items-center gap-1">
            <span className="font-medium text-foreground/70">Dữ liệu đã dùng:</span>
            {used.map((u) => (
              <span key={u} className="rounded border border-border bg-muted/50 px-1.5 py-0.5 font-mono text-[10px]" title={u}>
                {toolLabel(u)}
              </span>
            ))}
          </p>
        ) : null}
        {missing.length > 0 ? <p className="text-warn">Thiếu dữ liệu: {missing.join("; ")}</p> : null}
        {timestamps.length > 0 ? (
          <details className="rounded-lg border border-border/70 bg-muted/30 px-2.5 py-1.5">
            <summary className="cursor-pointer select-none">Thời điểm dữ liệu ({timestamps.length})</summary>
            <dl className="mt-1.5 grid gap-0.5 sm:grid-cols-2">
              {timestamps.map(([key, value]) => (
                <div key={key} className="flex justify-between gap-2">
                  <dt className="font-mono text-[10px]" title={key}>
                    {toolLabel(key)}
                  </dt>
                  <dd className="num">{fmtDateTime(value)}</dd>
                </div>
              ))}
            </dl>
          </details>
        ) : null}
      </div>

      <p className="rounded-lg border border-warn/25 bg-warn-soft px-3 py-2 text-[11px] leading-relaxed text-warn">
        {result.disclaimer || DISCLAIMER}
      </p>
    </div>
  );
}

function ChatBubble({ entry }: { entry: ChatEntry }) {
  const isUser = entry.role === "user";
  return (
    <div className={cn("flex", isUser ? "justify-end" : "justify-start")}>
      <div
        className={cn(
          "max-w-[92%] space-y-1.5 rounded-xl border px-3 py-2 text-xs leading-relaxed",
          isUser
            ? "border-primary/30 bg-primary/10 text-foreground"
            : entry.isError
              ? "border-down/30 bg-down-soft text-down"
              : "border-border bg-background/40 text-foreground/90",
        )}
      >
        <p className="whitespace-pre-wrap break-words">{entry.content}</p>
        {entry.toolCalls && entry.toolCalls.length > 0 ? <ToolChips tools={entry.toolCalls} /> : null}
        {!isUser && entry.meta ? (
          <p className="num text-[10px] text-muted-foreground">
            {entry.meta.model} · ~{fmtUsd(entry.meta.costUsd)}
          </p>
        ) : null}
      </div>
    </div>
  );
}

export function AiPanel({ symbol }: { symbol: string }) {
  const ready = useSidecarReady();
  const chats = useApp((s) => s.chats);
  const setChat = useApp((s) => s.setChat);
  const chat = chats[symbol] ?? EMPTY_CHAT;
  const queryClient = useQueryClient();

  const statusQuery = useAiStatusQuery();
  const status = statusQuery.data;
  const historyQuery = useAiHistory(symbol, 8);
  const history = historyQuery.data ?? [];

  const [running, setRunning] = useState(false);
  const [streamText, setStreamText] = useState("");
  const [streamTools, setStreamTools] = useState<ToolEvent[]>([]);
  const [result, setResult] = useState<AnalysisRecord | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [chatBusy, setChatBusy] = useState(false);
  const [chatInput, setChatInput] = useState("");
  const [pendingText, setPendingText] = useState("");
  const [pendingTools, setPendingTools] = useState<ToolEvent[]>([]);

  const selected = result ?? history.find((r) => r.id === selectedId) ?? history[0] ?? null;
  const limit = status?.budget.dailyLimitUsd ?? 0;
  const spent = status?.budget.spentTodayUsd ?? 0;
  const remaining = status?.budget.remainingUsd ?? 0;
  const budgetBlocked = !!status && (limit <= 0 || remaining <= 0);
  const pct = limit > 0 ? Math.min(100, (spent / limit) * 100) : 0;
  const analysisModel = status?.models.find((m) => m.task === "analysis");
  const chatModel = status?.models.find((m) => m.task === "chat");
  const canRun = !!status?.configured && ready && !running && !budgetBlocked;
  const canChat = !!status?.configured && ready && !chatBusy && !budgetBlocked;

  const runAnalysis = async () => {
    if (!canRun) return;
    setRunning(true);
    setStreamText("");
    setStreamTools([]);
    setSelectedId(null);
    setResult(null);
    try {
      const record = await api.ai.analyze(symbol, (ev) => {
        if (ev.kind === "text") setStreamText((p) => p + ev.text);
        else setStreamTools((p) => [...p, { name: ev.name, summary: ev.summary, ok: ev.ok }]);
      });
      setResult(record);
      void queryClient.invalidateQueries({ queryKey: ["ai-history", symbol] });
      toast.success(`Đã phân tích ${symbol}`);
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      void queryClient.invalidateQueries({ queryKey: ["ai-status"] });
      setStreamText("");
      setStreamTools([]);
      setRunning(false);
    }
  };

  const sendChat = async (e?: FormEvent) => {
    e?.preventDefault();
    const text = chatInput.trim();
    if (!text || !canChat) return;
    const userEntry: ChatEntry = { role: "user", content: text };
    const messages = [...chat, userEntry]
      .filter((m) => !m.isError)
      .map((m) => ({ role: m.role, content: m.content.slice(0, MAX_CHAT_CHARS) }))
      .slice(-MAX_CHAT_MESSAGES);
    setChat(symbol, (prev) => [...prev, userEntry]);
    setChatInput("");
    setChatBusy(true);
    setPendingText("");
    setPendingTools([]);
    try {
      const resp = await api.ai.chat(symbol, messages, (ev) => {
        if (ev.kind === "text") setPendingText((p) => p + ev.text);
        else setPendingTools((p) => [...p, { name: ev.name, summary: ev.summary, ok: ev.ok }]);
      });
      setChat(symbol, (prev) => [
        ...prev,
        {
          role: "assistant",
          content: resp.reply,
          toolCalls: resp.toolCalls,
          meta: { model: resp.meta.model, costUsd: resp.meta.costUsd },
        },
      ]);
    } catch (err) {
      setChat(symbol, (prev) => [...prev, { role: "assistant", content: errorMessage(err), isError: true }]);
    } finally {
      void queryClient.invalidateQueries({ queryKey: ["ai-status"] });
      setPendingText("");
      setPendingTools([]);
      setChatBusy(false);
    }
  };

  return (
    <Card>
      <CardHeader className="flex-wrap">
        <div>
          <CardTitle>
            <Bot className="size-4 text-primary" /> Trợ lý AI (OpenCode)
            <span className="num text-[11px] font-normal text-muted-foreground">· {symbol}</span>
          </CardTitle>
          <CardSubtitle className="mt-1">
            Phân tích có cấu trúc và trò chuyện dựa trên dữ liệu thị trường của {symbol}. Câu trả lời chỉ mang tính tham khảo.
          </CardSubtitle>
        </div>
        <div className="flex items-center gap-2">
          {status ? (
            <Badge variant={status.configured ? "up" : "outline"} className="normal-case">
              {status.configured ? "Sẵn sàng" : "Chưa kết nối OpenCode"}
            </Badge>
          ) : null}
          <Button size="sm" onClick={() => void runAnalysis()} disabled={!canRun}>
            {running ? <Spinner className="size-3.5" /> : <Sparkles className="size-3.5" />}
            {running ? "Đang phân tích…" : "Phân tích mã này"}
          </Button>
        </div>
      </CardHeader>
      <CardContent className="space-y-4">
        {statusQuery.isPending ? (
          <div className="flex items-center gap-2 text-xs text-muted-foreground">
            <Spinner className="size-3.5" /> Đang tải trạng thái trợ lý AI…
          </div>
        ) : statusQuery.isError ? (
          <ErrorState compact error={statusQuery.error} onRetry={() => void statusQuery.refetch()} />
        ) : status ? (
          <div className="space-y-2.5">
            <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 text-[11px] text-muted-foreground">
              <span>
                Hôm nay <span className="num font-medium text-foreground/90">{fmtUsd(spent)}</span> /{" "}
                <span className="num">{fmtUsd(limit)}</span>
              </span>
              <span>
                Còn lại <span className="num text-foreground/90">{fmtUsd(remaining)}</span>
              </span>
              <span className="num">{status.budget.usage.requests} yêu cầu</span>
              {analysisModel ? (
                <span>
                  Phân tích: <span className="font-mono text-[10.5px]">{analysisModel.model}</span> ·{" "}
                  <span className="num">
                    {fmtUsd(analysisModel.inputPerMTok)}/{fmtUsd(analysisModel.outputPerMTok)}
                  </span>{" "}
                  mỗi 1M token
                </span>
              ) : null}
              {chatModel && chatModel.model !== analysisModel?.model ? (
                <span>
                  Trò chuyện: <span className="font-mono text-[10.5px]">{chatModel.model}</span>
                </span>
              ) : null}
            </div>
            <div className="h-1.5 overflow-hidden rounded-full bg-muted">
              <div
                className={cn("h-full rounded-full", pct >= 100 ? "bg-down" : pct >= 80 ? "bg-warn" : "bg-primary")}
                style={{ width: `${pct}%` }}
              />
            </div>
            {budgetBlocked ? (
              <p className="flex items-center gap-2 rounded-lg border border-down/25 bg-down-soft/60 px-3 py-2 text-xs text-down">
                <AlertTriangle className="size-3.5 shrink-0" />
                {limit <= 0
                  ? "Ngân sách AI hàng ngày đang đặt 0 — mọi yêu cầu AI đang bị chặn."
                  : "Đã dùng hết ngân sách AI hôm nay. Tăng ngân sách trong Cài đặt hoặc thử lại vào ngày mai."}
              </p>
            ) : null}
            {status.configError ? (
              <p className="rounded-lg border border-warn/25 bg-warn-soft px-3 py-2 text-xs text-warn">
                Lỗi cấu hình mô hình: {status.configError}
              </p>
            ) : null}
            {status.providerError ? (
              <p className="rounded-lg border border-warn/25 bg-warn-soft px-3 py-2 text-xs text-warn">
                Lỗi trợ lý AI: {status.providerError}
              </p>
            ) : null}
            {!status.configured ? (
              <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-muted/40 px-3 py-2.5">
                <p className="flex items-center gap-2 text-xs text-muted-foreground">
                  <KeyRound className="size-3.5 shrink-0 text-primary" /> Chưa kết nối được OpenCode service. Hãy cài đặt và mở OpenCode
                  trên máy (hoặc chạy <span className="font-mono">opencode serve --service</span>) rồi thử lại.
                </p>
                <Button size="sm" variant="outline" onClick={() => void statusQuery.refetch()}>
                  Thử lại
                </Button>
              </div>
            ) : null}
            {status.configured && !ready ? (
              <p className="text-[11px] text-muted-foreground">Cần sidecar dữ liệu sẵn sàng để phân tích và trò chuyện với dữ liệu thị trường.</p>
            ) : null}
          </div>
        ) : null}

        {running ? (
          <div className="space-y-2 rounded-xl border border-primary/25 bg-primary/5 p-3" aria-live="polite">
            <div className="flex items-center gap-2 text-[11px] font-medium text-foreground/80">
              <Spinner className="size-3.5" /> OpenCode đang phân tích {symbol}…
            </div>
            <ToolChips tools={streamTools} />
            {streamText ? (
              <p className="max-h-40 overflow-y-auto whitespace-pre-wrap break-words text-[11.5px] leading-relaxed text-muted-foreground">
                {streamText}
              </p>
            ) : null}
          </div>
        ) : null}

        {selected ? (
          <div className="space-y-2">
            <div className="flex items-center justify-between gap-2">
              <p className="text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
                Kết quả phân tích {selected.symbol}
              </p>
              {history.length > 1 && selected.id !== result?.id ? (
                <span className="text-[10.5px] text-muted-foreground">Đang xem bản đã lưu</span>
              ) : null}
            </div>
            <AnalysisView record={selected} />
          </div>
        ) : !running && historyQuery.isPending ? (
          <div className="flex items-center gap-2 text-xs text-muted-foreground">
            <Spinner className="size-3.5" /> Đang tải lịch sử phân tích…
          </div>
        ) : !running ? (
          <div className="rounded-xl border border-dashed border-border bg-muted/20 px-3 py-6 text-center text-xs leading-relaxed text-muted-foreground">
            Chưa có phân tích nào cho {symbol}. Bấm <span className="font-medium text-foreground">“Phân tích mã này”</span> để trợ lý AI tổng
            hợp xu hướng, hỗ trợ/kháng cự và các kịch bản kèm điều kiện vô hiệu hoá.
          </div>
        ) : null}

        {history.length > 0 ? (
          <div className="space-y-1.5">
            <p className="text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
              Lịch sử phân tích ({history.length})
            </p>
            <div className="flex flex-wrap gap-1.5">
              {history.map((rec) => (
                <button
                  key={rec.id}
                  type="button"
                  onClick={() => {
                    setResult(null);
                    setSelectedId(rec.id);
                  }}
                  aria-pressed={selected?.id === rec.id}
                  className={cn(
                    "inline-flex items-center gap-2 rounded-lg border px-2 py-1 text-[10.5px] transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring",
                    selected?.id === rec.id
                      ? "border-primary/50 bg-accent text-foreground"
                      : "border-border bg-background/30 text-muted-foreground hover:bg-accent/50",
                  )}
                >
                  <span className="num">{fmtDateTime(rec.createdAt)}</span>
                  <span className="font-mono text-[10px]">{rec.model}</span>
                  <span className="num">~{fmtUsd(rec.costUsd)}</span>
                </button>
              ))}
            </div>
          </div>
        ) : null}

        <div className="space-y-2.5 border-t border-border/70 pt-3.5">
          <div className="flex items-center justify-between gap-2">
            <p className="text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">Hỏi đáp về {symbol}</p>
            {chat.length > 0 ? (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setChat(symbol, () => [])}
                disabled={chatBusy}
                className="h-6 px-2 text-[11px]"
              >
                <Trash2 className="size-3" /> Xoá hội thoại
              </Button>
            ) : null}
          </div>

          {chat.length === 0 && !chatBusy ? (
            <p className="text-[11.5px] leading-relaxed text-muted-foreground">
              Đặt câu hỏi về {symbol} hoặc bối cảnh thị trường — trợ lý trả lời dựa trên dữ liệu đã lấy sẵn (báo giá, nến, chỉ báo, cơ
              bản, tin tức/sự kiện của mã; tổng quan thị trường khi không chọn mã). Hội thoại được lưu trong phiên làm việc này.
            </p>
          ) : (
            <div className="max-h-80 space-y-2 overflow-y-auto pr-1">
              {chat.map((entry, i) => (
                <ChatBubble key={i} entry={entry} />
              ))}
              {chatBusy ? (
                <div className="flex justify-start">
                  <div className="max-w-[92%] space-y-1.5 rounded-xl border border-border bg-background/40 px-3 py-2 text-xs leading-relaxed text-foreground/90">
                    {pendingText ? (
                      <p className="whitespace-pre-wrap break-words">{pendingText}</p>
                    ) : (
                      <span className="inline-flex items-center gap-2 text-muted-foreground">
                        <Spinner className="size-3.5" /> OpenCode đang trả lời…
                      </span>
                    )}
                    <ToolChips tools={pendingTools} />
                  </div>
                </div>
              ) : null}
            </div>
          )}

          <form onSubmit={(e) => void sendChat(e)} className="flex items-end gap-2">
            <textarea
              value={chatInput}
              onChange={(e) => setChatInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  void sendChat();
                }
              }}
              maxLength={MAX_CHAT_CHARS}
              rows={2}
              disabled={!status?.configured || !ready || chatBusy}
              placeholder={
                !status?.configured
                  ? "Cần kết nối OpenCode service trên máy…"
                  : !ready
                    ? "Đang chờ sidecar dữ liệu…"
                    : `Hỏi về ${symbol}… (Enter để gửi, Shift+Enter xuống dòng)`
              }
              aria-label={`Câu hỏi cho trợ lý AI về ${symbol}`}
              className="min-h-[40px] flex-1 resize-none rounded-lg border border-border bg-background/60 px-3 py-2 text-xs leading-relaxed text-foreground outline-none placeholder:text-muted-foreground/60 focus:border-primary/60 focus:ring-2 focus:ring-ring disabled:opacity-60"
            />
            <Button type="submit" size="sm" disabled={!canChat || !chatInput.trim()} aria-label="Gửi câu hỏi">
              {chatBusy ? <Spinner className="size-3.5" /> : <Send className="size-3.5" />} Gửi
            </Button>
          </form>
          {status?.configured && ready ? (
            <p className="text-[10.5px] text-muted-foreground/80">
              Chi phí ước tính theo bảng giá trong <span className="font-mono">config/models.toml</span>; ngân sách ngày chặn yêu cầu vượt
              hạn mức. OpenCode service nhận bối cảnh dữ liệu của mã để trả lời; model miễn phí có thể gặp hạn mức theo giờ. Nội dung AI
              có thể sai sót và không phải khuyến nghị đầu tư.
            </p>
          ) : null}
        </div>
      </CardContent>
    </Card>
  );
}
