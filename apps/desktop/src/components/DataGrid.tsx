import { createColumnHelper, tableFeatures, useTable, type ColumnDef } from "@tanstack/react-table";
import { useVirtualizer } from "@tanstack/react-virtual";
import { ArrowDown, ArrowUp, ArrowUpDown, Check } from "lucide-react";
import { useCallback, useMemo, useRef, useState, type ReactNode } from "react";
import type { Json, SortDirection } from "@/lib/types";
import { cn } from "@/lib/utils";

export interface GridColumn {
  name: string;
  type?: string;
}

type Row = Json[];

const features = tableFeatures({});
const helper = createColumnHelper<typeof features, Row>();
const ROW_HEIGHT = 28;
const INDEX_WIDTH = 56;

const NUMERIC = /^(TINYINT|SMALLINT|INTEGER|INT|BIGINT|HUGEINT|UTINYINT|USMALLINT|UINTEGER|UBIGINT|FLOAT|REAL|DOUBLE|DECIMAL|NUMERIC)/i;

export function isNumericType(t?: string) {
  return !!t && NUMERIC.test(t);
}

/** Display string of a JSON cell value. */
export function cellText(v: Json | undefined): string {
  if (v === null || v === undefined) return "";
  if (typeof v === "object") return JSON.stringify(v);
  return String(v);
}

export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    try {
      const ta = document.createElement("textarea");
      ta.value = text;
      ta.style.position = "fixed";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.select();
      const ok = document.execCommand("copy");
      ta.remove();
      return ok;
    } catch {
      return false;
    }
  }
}

function estimateWidth(col: GridColumn, rows: Row[], index: number) {
  let max = col.name.length + 3;
  const sample = Math.min(rows.length, 60);
  for (let r = 0; r < sample; r++) {
    const len = cellText(rows[r]?.[index]).length;
    if (len > max) max = len;
  }
  return Math.round(Math.min(380, Math.max(84, max * 7.4 + 22)));
}

export interface DataGridProps {
  columns: GridColumn[];
  rows: Row[];
  /** Absolute index of the first row (for the row-number gutter). */
  rowOffset?: number;
  sort?: { column: string; direction: SortDirection } | null;
  onSortChange?: (column: string) => void;
  emptyMessage?: ReactNode;
  className?: string;
  /** Optional custom cell renderer; return `undefined` to use the default. */
  renderCell?: (value: Json, column: GridColumn, rowIndex: number) => ReactNode | undefined;
}

/** Virtualized, copy-on-click result grid used by Explorer, SQL Studio and Reports. */
export function DataGrid({
  columns,
  rows,
  rowOffset = 0,
  sort,
  onSortChange,
  emptyMessage = "No rows",
  className,
  renderCell,
}: DataGridProps) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const [copied, setCopied] = useState<string | null>(null);

  const columnDefs = useMemo<ColumnDef<typeof features, Row, any>[]>(
    () =>
      columns.map((c, i) =>
        helper.accessor((row: Row) => row[i] ?? null, {
          id: `c${i}`,
          header: c.name,
        }),
      ),
    [columns],
  );

  const table = useTable({ features, columns: columnDefs, data: rows, getRowId: (_row, index) => String(index) });
  const modelRows = table.getRowModel().rows;

  const widths = useMemo(() => columns.map((c, i) => estimateWidth(c, rows, i)), [columns, rows]);
  const totalWidth = INDEX_WIDTH + widths.reduce((a, b) => a + b, 0);

  const virtualizer = useVirtualizer({
    count: modelRows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 12,
  });

  const onCopy = useCallback(async (key: string, value: Json) => {
    if (await copyText(cellText(value))) {
      setCopied(key);
      window.setTimeout(() => setCopied((k) => (k === key ? null : k)), 900);
    }
  }, []);

  if (columns.length === 0) {
    return <div className={cn("flex items-center justify-center p-8 text-[12.5px] text-faint", className)}>{emptyMessage}</div>;
  }

  const headerGroup = table.getHeaderGroups()[0];

  return (
    <div ref={scrollRef} className={cn("relative min-h-0 overflow-auto bg-panel font-mono text-[12px]", className)}>
      <div style={{ width: totalWidth, minWidth: "100%" }}>
        {/* Header */}
        <div className="sticky top-0 z-10 flex h-8 border-b border-line bg-subtle text-[11.5px] text-muted">
          <div className="sticky left-0 z-10 shrink-0 border-r border-line bg-subtle" style={{ width: INDEX_WIDTH }} />
          {headerGroup?.headers.map((header, i) => {
            const col = columns[i]!;
            const active = sort?.column === col.name;
            const SortIcon = active ? (sort?.direction === "desc" ? ArrowDown : ArrowUp) : ArrowUpDown;
            return (
              <button
                key={header.id}
                type="button"
                disabled={!onSortChange}
                onClick={() => onSortChange?.(col.name)}
                title={col.type ? `${col.name} · ${col.type}` : col.name}
                className={cn(
                  "group flex shrink-0 items-center gap-1.5 border-r border-line px-2.5 text-left font-sans font-medium",
                  onSortChange && "hover:bg-hover hover:text-fg",
                  active && "text-fg",
                  isNumericType(col.type) && "flex-row-reverse text-right",
                )}
                style={{ width: widths[i] }}
              >
                <span className="min-w-0 flex-1 truncate">{col.name}</span>
                {onSortChange && (
                  <SortIcon className={cn("size-3 shrink-0", active ? "text-accent" : "text-faint opacity-0 group-hover:opacity-100")} />
                )}
              </button>
            );
          })}
        </div>

        {/* Body */}
        {modelRows.length === 0 ? (
          <div className="sticky left-0 flex w-full max-w-[100vw] items-center justify-center p-8 font-sans text-[12.5px] text-faint">
            {emptyMessage}
          </div>
        ) : (
          <div className="relative" style={{ height: virtualizer.getTotalSize() }}>
            {virtualizer.getVirtualItems().map((item) => {
              const row = modelRows[item.index]!;
              return (
                <div
                  key={row.id}
                  className="absolute left-0 flex w-full border-b border-line/70 hover:bg-hover/60"
                  style={{ height: ROW_HEIGHT, transform: `translateY(${item.start}px)` }}
                >
                  <div
                    className="sticky left-0 z-[1] flex shrink-0 items-center justify-end border-r border-line bg-subtle px-2 text-[11px] text-faint"
                    style={{ width: INDEX_WIDTH }}
                  >
                    {rowOffset + item.index + 1}
                  </div>
                  {row.getAllCells().map((cell, ci) => {
                    const value = cell.getValue() as Json;
                    const col = columns[ci]!;
                    const key = `${item.index}:${ci}`;
                    const custom = renderCell?.(value, col, item.index);
                    const numeric = isNumericType(col.type) || typeof value === "number";
                    return (
                      <div
                        key={cell.id}
                        role="gridcell"
                        onClick={() => void onCopy(key, value)}
                        title={value === null ? "NULL" : `${cellText(value)}\n(click to copy)`}
                        className={cn(
                          "relative flex shrink-0 cursor-copy items-center border-r border-line/70 px-2.5",
                          numeric && "justify-end",
                          copied === key && "bg-accent-soft",
                        )}
                        style={{ width: widths[ci] }}
                      >
                        {custom !== undefined ? (
                          custom
                        ) : value === null ? (
                          <span className="text-faint italic">NULL</span>
                        ) : typeof value === "boolean" ? (
                          <span className={value ? "text-ok" : "text-muted"}>{String(value)}</span>
                        ) : (
                          <span className="truncate">{cellText(value)}</span>
                        )}
                        {copied === key && (
                          <span className="absolute top-1/2 right-1 flex -translate-y-1/2 items-center gap-0.5 rounded bg-accent px-1 font-sans text-[10px] text-accent-fg">
                            <Check className="size-2.5" /> Copied
                          </span>
                        )}
                      </div>
                    );
                  })}
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
