import * as echarts from "echarts";
import { useEffect, useMemo, useRef } from "react";
import type { ChartConfig, Json, SqlQueryResult } from "@/lib/types";
import { cn } from "@/lib/utils";

const PALETTE = ["#6366f1", "#06b6d4", "#f59e0b", "#10b981", "#ef4444", "#8b5cf6", "#ec4899", "#84cc16", "#0ea5e9", "#f97316"];

function toNumber(v: Json | undefined): number | null {
  if (typeof v === "number") return v;
  if (typeof v === "string" && v.trim() !== "" && Number.isFinite(Number(v))) return Number(v);
  if (typeof v === "boolean") return v ? 1 : 0;
  return null;
}

const label = (v: Json | undefined) => (v === null || v === undefined ? "∅" : typeof v === "object" ? JSON.stringify(v) : String(v));

/** Build an ECharts option from a SQL result + chart config. */
export function buildChartOption(result: SqlQueryResult, chart: ChartConfig, isDark: boolean): echarts.EChartsOption {
  const idx = (name: string) => result.columns.findIndex((c) => c.name === name);
  const xi = idx(chart.x_column);
  const yCols = chart.y_columns.filter((y) => idx(y) >= 0);
  const si = chart.series_column ? idx(chart.series_column) : -1;
  const t = isDark
    ? { fg: "#ededef", muted: "#7f7f88", line: "rgba(255,255,255,0.09)", split: "rgba(255,255,255,0.06)", surface: "#111113", elevated: "#18181b" }
    : { fg: "#18181b", muted: "#6f6f78", line: "rgba(0,0,0,0.09)", split: "rgba(0,0,0,0.06)", surface: "#ffffff", elevated: "#ffffff" };
  const { fg, muted } = t;
  const line = t.line;

  const base: echarts.EChartsOption = {
    color: PALETTE,
    backgroundColor: "transparent",
    animationDuration: 300,
    animationEasing: "cubicOut",
    animationDurationUpdate: 200,
    animationEasingUpdate: "cubicOut",
    textStyle: { color: fg, fontFamily: "Inter Variable, Inter, system-ui, sans-serif" },
    title: chart.title ? { text: chart.title, left: 8, top: 4, textStyle: { fontSize: 13, fontWeight: 600, color: fg } } : undefined,
    tooltip: {
      trigger: chart.chart_type === "pie" || chart.chart_type === "scatter" ? "item" : "axis",
      confine: true,
      backgroundColor: t.elevated,
      borderColor: line,
      borderWidth: 1,
      padding: [6, 10],
      textStyle: { color: fg, fontSize: 12 },
      extraCssText: `border-radius:8px;box-shadow:${isDark ? "0 8px 24px -4px rgba(0,0,0,0.6)" : "0 8px 24px -6px rgba(0,0,0,0.14)"};`,
      axisPointer: { lineStyle: { color: isDark ? "rgba(255,255,255,0.2)" : "rgba(0,0,0,0.18)" }, shadowStyle: { color: isDark ? "rgba(255,255,255,0.04)" : "rgba(0,0,0,0.035)" } },
    },
    legend: { type: "scroll", bottom: 0, icon: "roundRect", itemWidth: 10, itemHeight: 10, textStyle: { color: muted }, pageTextStyle: { color: muted } },
    grid: { left: 12, right: 16, top: chart.title ? 40 : 16, bottom: 36, containLabel: true },
  };

  if (xi < 0) return { ...base, title: { text: `Column "${chart.x_column}" not in result`, left: "center", top: "middle", textStyle: { color: muted, fontSize: 12 } } };

  if (chart.chart_type === "pie") {
    const yi = idx(yCols[0] ?? "");
    return {
      ...base,
      series: [
        {
          type: "pie",
          radius: ["38%", "68%"],
          itemStyle: { borderColor: t.surface, borderWidth: 2, borderRadius: 3 },
          label: { color: muted },
          data: result.rows.map((r) => ({ name: label(r[xi]), value: yi >= 0 ? (toNumber(r[yi]) ?? 0) : 0 })),
        },
      ],
    };
  }

  const axis = {
    axisLine: { lineStyle: { color: line } },
    axisTick: { lineStyle: { color: line } },
    axisLabel: { color: muted },
    splitLine: { lineStyle: { color: t.split } },
  };

  if (chart.chart_type === "scatter") {
    const series: echarts.SeriesOption[] = yCols.map((y) => {
      const yi = idx(y);
      return { type: "scatter", name: y, symbolSize: 7, data: result.rows.map((r) => [toNumber(r[xi]) ?? label(r[xi]), toNumber(r[yi])]) };
    });
    return { ...base, xAxis: { type: "value", scale: true, ...axis }, yAxis: { type: "value", scale: true, ...axis }, series };
  }

  const seriesType = chart.chart_type === "bar" ? "bar" : "line";
  const area = chart.chart_type === "area";
  let categories: string[];
  let series: echarts.SeriesOption[];

  if (si >= 0) {
    // Pivot: one series per distinct value of the series column (first y column).
    const yi = idx(yCols[0] ?? "");
    categories = [...new Set(result.rows.map((r) => label(r[xi])))];
    const groups = new Map<string, Map<string, number | null>>();
    for (const r of result.rows) {
      const g = label(r[si]);
      if (!groups.has(g)) groups.set(g, new Map());
      groups.get(g)!.set(label(r[xi]), yi >= 0 ? toNumber(r[yi]) : null);
    }
    series = [...groups.entries()].map(([name, m]) => ({
      type: seriesType,
      name,
      stack: chart.stacked ? "total" : undefined,
      areaStyle: area ? { opacity: 0.25 } : undefined,
      smooth: seriesType === "line",
      data: categories.map((c) => m.get(c) ?? null),
    }));
  } else {
    categories = result.rows.map((r) => label(r[xi]));
    series = yCols.map((y) => {
      const yi = idx(y);
      return {
        type: seriesType,
        name: y,
        stack: chart.stacked ? "total" : undefined,
        areaStyle: area ? { opacity: 0.25 } : undefined,
        smooth: seriesType === "line",
        barMaxWidth: 36,
        data: result.rows.map((r) => toNumber(r[yi])),
      };
    });
  }

  return {
    ...base,
    xAxis: { type: "category", data: categories, ...axis, splitLine: { show: false } },
    yAxis: { type: "value", ...axis },
    dataZoom: categories.length > 40 ? [{ type: "inside" }, { type: "slider", height: 14, bottom: 24 }] : undefined,
    series,
  };
}

/** ECharts canvas bound to a result; resizes with its container and follows the theme. */
export function EChart({
  result,
  chart,
  isDark,
  className,
}: {
  result: SqlQueryResult;
  chart: ChartConfig;
  isDark: boolean;
  className?: string;
}) {
  const hostRef = useRef<HTMLDivElement>(null);
  const instRef = useRef<echarts.ECharts | null>(null);
  const option = useMemo(() => buildChartOption(result, chart, isDark), [result, chart, isDark]);

  useEffect(() => {
    if (!hostRef.current) return;
    const inst = echarts.init(hostRef.current, isDark ? "dark" : undefined, { renderer: "canvas" });
    instRef.current = inst;
    const ro = new ResizeObserver(() => inst.resize());
    ro.observe(hostRef.current);
    const onWin = () => inst.resize();
    window.addEventListener("resize", onWin);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", onWin);
      inst.dispose();
      instRef.current = null;
    };
  }, [isDark]);

  useEffect(() => {
    instRef.current?.setOption(option, { notMerge: true });
  }, [option, isDark]);

  return <div ref={hostRef} className={cn("h-full min-h-[220px] w-full", className)} />;
}
