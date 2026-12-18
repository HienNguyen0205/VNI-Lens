import { useEffect, useRef } from "react";
import {
  CandlestickSeries,
  ColorType,
  CrosshairMode,
  HistogramSeries,
  LineSeries,
  LineStyle,
  createChart,
  type DeepPartial,
  type ChartOptions,
  type IChartApi,
  type ISeriesApi,
  type SeriesType,
  type UTCTimestamp,
} from "lightweight-charts";
import type { OhlcvBar } from "@/lib/types";
import type { IndicatorsResponse } from "@/lib/types";
import type { Theme } from "@/store/app";

export interface OverlayToggles {
  sma20: boolean;
  sma50: boolean;
  ema20: boolean;
  bollinger: boolean;
  vwap: boolean;
}

export interface SubToggles {
  rsi: boolean;
  macd: boolean;
}

interface Props {
  bars: OhlcvBar[];
  indicators?: IndicatorsResponse | null;
  overlays: OverlayToggles;
  sub: SubToggles;
  theme: Theme;
  height?: number;
}

function withAlpha(color: string, alphaHex: string): string {
  const c = color.trim();
  return /^#[0-9a-fA-F]{6}$/.test(c) ? `${c}${alphaHex}` : c;
}

function cssVar(styles: CSSStyleDeclaration, name: string, fallback: string): string {
  const value = styles.getPropertyValue(name).trim();
  return value || fallback;
}

function lineData(points: { time: number; value: number }[] | undefined) {
  return (points ?? []).map((p) => ({ time: p.time as UTCTimestamp, value: p.value }));
}

export function PriceChart({ bars, indicators, overlays, sub, theme, height = 560 }: Props) {
  const containerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const container = containerRef.current;
    if (!container || bars.length === 0) return;
    const styles = getComputedStyle(document.documentElement);
    const up = cssVar(styles, "--up", "#34d399");
    const down = cssVar(styles, "--down", "#fb7185");
    const textColor = cssVar(styles, "--muted-foreground", "#8ea0ba");
    const border = cssVar(styles, "--border", "#1c2a42");
    const borderStrong = cssVar(styles, "--border-strong", "#2a3c5a");
    const grid = cssVar(styles, "--chart-grid", "rgba(148,163,184,0.08)");
    const amber = "#f59e0b";
    const blue = "#60a5fa";
    const purple = "#c084fc";
    const teal = "#2dd4bf";
    const slate = "#94a3b8";

    const options: DeepPartial<ChartOptions> = {
      autoSize: true,
      layout: {
        background: { type: ColorType.Solid, color: "transparent" },
        textColor,
        fontFamily: "'JetBrains Mono Variable', ui-monospace, SFMono-Regular, Menlo, monospace",
        fontSize: 11,
        panes: { separatorColor: border, separatorHoverColor: borderStrong, enableResize: true },
      },
      grid: { vertLines: { color: grid }, horzLines: { color: grid } },
      rightPriceScale: { borderColor: border, scaleMargins: { top: 0.08, bottom: 0.08 } },
      timeScale: { borderColor: border, timeVisible: false, secondsVisible: false, rightOffset: 3 },
      crosshair: {
        mode: CrosshairMode.Normal,
        vertLine: { color: borderStrong, labelBackgroundColor: borderStrong },
        horzLine: { color: borderStrong, labelBackgroundColor: borderStrong },
      },
      localization: {
        locale: "vi-VN",
      },
    };

    const chart: IChartApi = createChart(container, options);

    const candles = chart.addSeries(CandlestickSeries, {
      upColor: up,
      downColor: down,
      borderVisible: false,
      wickUpColor: up,
      wickDownColor: down,
    });
    candles.setData(
      bars.map((b) => ({
        time: b.time as UTCTimestamp,
        open: b.open,
        high: b.high,
        low: b.low,
        close: b.close,
      })),
    );

    const volume = chart.addSeries(HistogramSeries, {
      priceFormat: { type: "volume" },
      priceScaleId: "volume",
      lastValueVisible: false,
      priceLineVisible: false,
    });
    volume.setData(
      bars.map((b) => ({
        time: b.time as UTCTimestamp,
        value: b.volume,
        color: withAlpha(b.close >= b.open ? up : down, "80"),
      })),
    );
    chart.priceScale("volume").applyOptions({ scaleMargins: { top: 0.82, bottom: 0 } });

    const addOverlay = (points: { time: number; value: number }[] | undefined, color: string, width: 1 | 2 = 1, dashed = false) => {
      if (!points || points.length === 0) return;
      const series: ISeriesApi<SeriesType> = chart.addSeries(
        LineSeries,
        {
          color,
          lineWidth: width,
          lineStyle: dashed ? LineStyle.Dashed : LineStyle.Solid,
          priceLineVisible: false,
          lastValueVisible: false,
          crosshairMarkerVisible: false,
        },
        0,
      );
      series.setData(lineData(points));
    };

    if (indicators) {
      const b = indicators.bundle;
      if (overlays.sma20) addOverlay(b.sma20, amber);
      if (overlays.sma50) addOverlay(b.sma50, blue);
      if (overlays.ema20) addOverlay(b.ema20, purple);
      if (overlays.vwap) addOverlay(b.vwap, teal, 1, true);
      if (overlays.bollinger) {
        addOverlay(b.bollinger.upper, slate, 1, true);
        addOverlay(b.bollinger.middle, slate, 1);
        addOverlay(b.bollinger.lower, slate, 1, true);
      }
    }

    let pane = 1;
    if (indicators && sub.rsi && indicators.bundle.rsi14.length > 0) {
      const rsiSeries = chart.addSeries(
        LineSeries,
        {
          color: amber,
          lineWidth: 1,
          priceLineVisible: false,
          lastValueVisible: true,
          crosshairMarkerVisible: false,
        },
        pane,
      );
      rsiSeries.setData(lineData(indicators.bundle.rsi14));
      rsiSeries.createPriceLine({ price: 70, color: borderStrong, lineWidth: 1, lineStyle: LineStyle.Dashed, axisLabelVisible: false, title: "" });
      rsiSeries.createPriceLine({ price: 30, color: borderStrong, lineWidth: 1, lineStyle: LineStyle.Dashed, axisLabelVisible: false, title: "" });
      pane += 1;
    }
    if (indicators && sub.macd && indicators.bundle.macd.macd.length > 0) {
      const hist = chart.addSeries(
        HistogramSeries,
        { priceLineVisible: false, lastValueVisible: false },
        pane,
      );
      hist.setData(
        indicators.bundle.macd.histogram.map((p) => ({
          time: p.time as UTCTimestamp,
          value: p.value,
          color: withAlpha(p.value >= 0 ? up : down, "aa"),
        })),
      );
      const macdLine = chart.addSeries(
        LineSeries,
        { color: blue, lineWidth: 1, priceLineVisible: false, lastValueVisible: false, crosshairMarkerVisible: false },
        pane,
      );
      macdLine.setData(lineData(indicators.bundle.macd.macd));
      macdLine.createPriceLine({ price: 0, color: borderStrong, lineWidth: 1, lineStyle: LineStyle.Dashed, axisLabelVisible: false, title: "" });
      const signal = chart.addSeries(
        LineSeries,
        { color: amber, lineWidth: 1, priceLineVisible: false, lastValueVisible: false, crosshairMarkerVisible: false },
        pane,
      );
      signal.setData(lineData(indicators.bundle.macd.signal));
      pane += 1;
    }

    // Shrink indicator panes relative to the main price pane.
    const panes = chart.panes();
    for (let i = 1; i < panes.length; i += 1) {
      try {
        panes[i].setStretchFactor(0.24);
      } catch {
        // older chart layouts without stretch factors simply keep equal heights
      }
    }
    chart.timeScale().fitContent();

    return () => {
      chart.remove();
    };
  }, [bars, indicators, overlays.sma20, overlays.sma50, overlays.ema20, overlays.bollinger, overlays.vwap, sub.rsi, sub.macd, theme]);

  if (bars.length === 0) {
    return <div className="grid place-items-center text-xs text-muted-foreground" style={{ height }}>Không có dữ liệu nến để vẽ biểu đồ.</div>;
  }
  return <div ref={containerRef} className="w-full" style={{ height }} data-testid="price-chart" />;
}
