import { createColumnHelper, tableFeatures, useTable, type ColumnDef } from "@tanstack/react-table";
import { useVirtualizer } from "@tanstack/react-virtual";
import { ArrowDown, ArrowUp, ArrowUpDown, Check } from "lucide-react";
import { useCallback, useEffect, useId, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from "react";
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
  "aria-label"?: string;
}

const isMacPlatform = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);

/**
 * Virtualized result grid used by Explorer, SQL Studio and Reports. Click a
 * cell to copy it; arrow keys move the active cell and ⌘C / Ctrl+C copies it.
 */
export function DataGrid({
  columns,
  rows,
  rowOffset = 0,
  sort,
  onSortChange,
  emptyMessage = "No rows",
  className,
  renderCell,
  "aria-label": ariaLabel = "Results",
}: DataGridProps) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const gridId = useId();
  const [copied, setCopied] = useState<string | null>(null);
  const [cursor, setCursor] = useState<{ r: number; c: number }>({ r: 0, c: 0 });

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

  // Keep the cursor inside the current result shape.
  useEffect(() => {
    setCursor((cur) => {
      const r = Math.min(cur.r, Math.max(0, rows.length - 1));
      const c = Math.min(cur.c, Math.max(0, columns.length - 1));
      return r === cur.r && c === cur.c ? cur : { r, c };
    });
  }, [rows.length, columns.length]);

  const onCopy = useCallback(async (key: string, value: Json) => {
    if (await copyText(cellText(value))) {
      setCopied(key);
      window.setTimeout(() => setCopied((k) => (k === key ? null : k)), 900);
    }
  }, []);

  const cellId = (r: number, c: number) => `${gridId}-r${r}-c${c}`;

  /** Scroll so the given cell is fully visible (accounting for sticky header and gutter). */
  const reveal = (r: number, c: number) => {
    virtualizer.scrollToIndex(r, { align: "auto" });
    const el = scrollRef.current;
    if (!el) return;
    const left = INDEX_WIDTH + widths.slice(0, c).reduce((a, b) => a + b, 0);
    const right = left + (widths[c] ?? 0);
    if (left - INDEX_WIDTH < el.scrollLeft) el.scrollLeft = left - INDEX_WIDTH;
    else if (right > el.scrollLeft + el.clientWidth) el.scrollLeft = right - el.clientWidth;
  };

  const onKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    if (e.target !== e.currentTarget || modelRows.length === 0) return;
    const mod = isMacPlatform ? e.metaKey : e.ctrlKey;
    if (mod && e.key.toLowerCase() === "c") {
      e.preventDefault();
      void onCopy(`${cursor.r}:${cursor.c}`, (rows[cursor.r]?.[cursor.c] ?? null) as Json);
      return;
    }
    const lastR = modelRows.length - 1;
    const lastC = columns.length - 1;
    const page = Math.max(1, Math.floor((scrollRef.current?.clientHeight ?? 300) / ROW_HEIGHT) - 2);
    let { r, c } = cursor;
    switch (e.key) {
      case "ArrowDown":
        r = Math.min(lastR, r + 1);
        break;
      case "ArrowUp":
        r = Math.max(0, r - 1);
        break;
      case "ArrowRight":
        c = Math.min(lastC, c + 1);
        break;
      case "ArrowLeft":
        c = Math.max(0, c - 1);
        break;
      case "PageDown":
        r = Math.min(lastR, r + page);
        break;
      case "PageUp":
        r = Math.max(0, r - page);
        break;
      case "Home":
        if (e.metaKey || e.ctrlKey) r = 0;
        c = 0;
        break;
      case "End":
        if (e.metaKey || e.ctrlKey) r = lastR;
        c = lastC;
        break;
      default:
        return;
    }
    e.preventDefault();
    setCursor({ r, c });
    reveal(r, c);
  };

  if (columns.length === 0) {
    return <div className={cn("flex items-center justify-center p-8 text-[12.5px] text-faint", className)}>{emptyMessage}</div>;
  }

  const headerGroup = table.getHeaderGroups()[0];
  const hasRows = modelRows.length > 0;

  return (
    <>
    <div
      ref={scrollRef}
      role="grid"
      aria-label={ariaLabel}
      aria-rowcount={rows.length + 1}
      aria-colcount={columns.length + 1}
      aria-activedescendant={hasRows ? cellId(cursor.r, cursor.c) : undefined}
      tabIndex={0}
      onKeyDown={onKeyDown}
      className={cn("group/grid relative min-h-0 overflow-auto bg-surface font-mono text-[12px] outline-none", className)}
    >
      <div style={{ width: totalWidth, minWidth: "100%" }}>
        {/* Header */}
        <div
          role="row"
          aria-rowindex={1}
          className="sticky top-0 z-10 flex h-8 border-b border-line bg-subtle text-[11.5px] text-muted"
        >
          <div
            role="columnheader"
            aria-colindex={1}
            aria-label="Row number"
            className="sticky left-0 z-10 shrink-0 border-r border-line-subtle bg-subtle"
            style={{ width: INDEX_WIDTH }}
          />
          {headerGroup?.headers.map((header, i) => {
            const col = columns[i]!;
            const active = sort?.column === col.name;
            const SortIcon = active ? (sort?.direction === "desc" ? ArrowDown : ArrowUp) : ArrowUpDown;
            const numeric = isNumericType(col.type);
            return (
              <div
                key={header.id}
                role="columnheader"
                aria-colindex={i + 2}
                aria-sort={active ? (sort?.direction === "desc" ? "descending" : "ascending") : onSortChange ? "none" : undefined}
                className="flex shrink-0 border-r border-line-subtle"
                style={{ width: widths[i] }}
              >
                <button
                  type="button"
                  tabIndex={onSortChange ? 0 : -1}
                  disabled={!onSortChange}
                  onClick={() => onSortChange?.(col.name)}
                  title={col.type ? `${col.name} · ${col.type}` : col.name}
                  className={cn(
                    "group flex min-w-0 flex-1 items-center gap-1.5 px-2.5 text-left font-sans font-medium outline-offset-[-2px]",
                    onSortChange && "hover:bg-hover hover:text-fg",
                    active && "text-fg",
                    numeric && "flex-row-reverse text-right",
                  )}
                >
                  <span className="min-w-0 flex-1 truncate">{col.name}</span>
                  {onSortChange && (
                    <SortIcon
                      aria-hidden
                      className={cn(
                        "size-3 shrink-0",
                        active ? "text-accent" : "text-faint opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100",
                      )}
                    />
                  )}
                </button>
              </div>
            );
          })}
        </div>

        {/* Body */}
        {!hasRows ? (
          <div className="sticky left-0 flex w-full max-w-[100vw] items-center justify-center p-8 font-sans text-[12.5px] text-faint">
            {emptyMessage}
          </div>
        ) : (
          <div role="rowgroup" className="relative" style={{ height: virtualizer.getTotalSize() }}>
            {virtualizer.getVirtualItems().map((item) => {
              const row = modelRows[item.index]!;
              return (
                <div
                  key={row.id}
                  role="row"
                  aria-rowindex={item.index + 2}
                  className="absolute left-0 flex w-full border-b border-line-subtle hover:bg-hover"
                  style={{ height: ROW_HEIGHT, transform: `translateY(${item.start}px)` }}
                >
                  <div
                    role="rowheader"
                    aria-colindex={1}
                    className="sticky left-0 z-[1] flex shrink-0 items-center justify-end border-r border-line-subtle bg-subtle px-2 text-[11px] text-faint tabular-nums"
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
                    const isCursor = cursor.r === item.index && cursor.c === ci;
                    const isCopied = copied === key;
                    return (
                      <div
                        key={cell.id}
                        id={cellId(item.index, ci)}
                        role="gridcell"
                        aria-colindex={ci + 2}
                        aria-selected={isCursor}
                        data-active={isCursor ? "" : undefined}
                        data-copied={isCopied ? "" : undefined}
                        onClick={() => {
                          setCursor({ r: item.index, c: ci });
                          void onCopy(key, value);
                        }}
                        title={value === null ? "NULL" : `${cellText(value)}\n(click to copy)`}
                        className={cn(
                          "relative flex shrink-0 cursor-copy items-center border-r border-line-subtle px-2.5",
                          "transition-[background-color] duration-500 ease-out data-[copied]:bg-accent-soft data-[copied]:transition-none",
                          "data-[active]:group-focus-visible/grid:shadow-[inset_0_0_0_2px_var(--focus-ring)]",
                          numeric && "justify-end tabular-nums",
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
                        {isCopied && (
                          <span
                            aria-hidden
                            className="animate-fade-in absolute top-1/2 right-1 flex -translate-y-1/2 items-center gap-0.5 rounded-[var(--radius-chip)] bg-accent-solid px-1 font-sans text-[10px] font-medium text-accent-fg shadow-control"
                          >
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
    <span className="sr-only" role="status" aria-live="polite">
      {copied ? "Copied to clipboard" : ""}
    </span>
    </>
  );
}
