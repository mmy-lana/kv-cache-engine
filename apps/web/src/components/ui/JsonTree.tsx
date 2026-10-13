/** JsonTree — recursive JSON explorer with expand/collapse, type-colored
 * leaves, copy-path, keyboard navigation, and virtualization beyond
 * `maxRenderNodes` visible rows (specs/02 §3). */
import { KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";
import type { JsonValue } from "@kv-cache-engine/shared";

export type JsonTreeProps = {
  data: JsonValue;
  rootKey?: string;
  defaultExpandDepth?: number;
  highlightPath?: string | null;
  onCopyPath?: (path: string) => void;
  prevData?: JsonValue | null;
  maxRenderNodes?: number;
  className?: string;
};

type Row = {
  path: string;
  label: string;
  depth: number;
  kind: "object" | "array" | "string" | "number" | "boolean" | "null";
  preview?: string;
  hasChildren: boolean;
};

const LEAF_COLOR: Record<Row["kind"], string> = {
  object: "var(--color-cyan)",
  array: "var(--color-cyan)",
  string: "var(--color-phosphor)",
  number: "var(--color-amber)",
  boolean: "var(--color-violet)",
  null: "var(--color-violet)",
};

function kindOf(v: JsonValue): Row["kind"] {
  if (v === null) return "null";
  if (Array.isArray(v)) return "array";
  switch (typeof v) {
    case "object":
      return "object";
    case "string":
      return "string";
    case "number":
      return "number";
    case "boolean":
      return "boolean";
    default:
      return "string";
  }
}

function previewOf(v: JsonValue): string {
  const k = kindOf(v);
  if (k === "object") return `{…}`;
  if (k === "array") return `[…]`;
  if (typeof v === "string") return JSON.stringify(v.length > 60 ? v.slice(0, 57) + "…" : v);
  return String(v);
}

function childrenOf(v: JsonValue): [string, JsonValue][] {
  if (Array.isArray(v)) return v.map((x, i) => [String(i), x] as [string, JsonValue]);
  if (v !== null && typeof v === "object")
    return Object.entries(v as { [k: string]: JsonValue });
  return [];
}

/** Flatten the visible (expanded) tree into rows; also collect changed leaves. */
function flatten(
  data: JsonValue,
  rootKey: string | undefined,
  defaultExpandDepth: number,
  expanded: Set<string>,
): Row[] {
  const rows: Row[] = [];
  const walk = (value: JsonValue, label: string, path: string, depth: number) => {
    const kind = kindOf(value);
    const hasChildren = kind === "object" || kind === "array";
    const isOpen = hasChildren && (depth < defaultExpandDepth || expanded.has(path));
    rows.push({
      path,
      label,
      depth,
      kind,
      preview: isOpen ? undefined : previewOf(value),
      hasChildren,
    });
    if (isOpen) {
      for (const [key, child] of childrenOf(value)) {
        walk(child, key, path ? `${path}.${key}` : key, depth + 1);
      }
      rows.push({ path: `${path}#close`, label: "", depth, kind: "object", preview: "}", hasChildren: false });
    }
  };
  walk(data, rootKey ?? "root", "", 0);
  return rows[0].path === "" ? rows : rows;
}

function leafChanged(prev: JsonValue | null, path: string, value: JsonValue): boolean {
  if (prev === null) return false;
  let cur: JsonValue = prev;
  for (const seg of path.split(".")) {
    if (cur === null || typeof cur !== "object") return false;
    if (Array.isArray(cur)) {
      const idx = Number(seg);
      if (Number.isNaN(idx) || idx >= cur.length) return false;
      cur = cur[idx];
    } else {
      const obj = cur as { [k: string]: JsonValue };
      if (!(seg in obj)) return false;
      cur = obj[seg];
    }
  }
  return JSON.stringify(cur) !== JSON.stringify(value);
}

/** Responsive row height: 32px desktop, 44px < 768px (specs/02 interaction rules). */
function rowHeight(): number {
  return typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(max-width: 767px)").matches
    ? 44
    : 32;
}

export function JsonTree({
  data,
  rootKey,
  defaultExpandDepth = 2,
  highlightPath = null,
  onCopyPath,
  prevData = null,
  maxRenderNodes = 500,
  className = "",
}: JsonTreeProps) {
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [cursor, setCursor] = useState(0);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportH, setViewportH] = useState(320);
  const containerRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = containerRef.current;
    if (el && el.clientHeight > 0) setViewportH(el.clientHeight);
  }, []);

  const rows = useMemo(
    () => flatten(data, rootKey, defaultExpandDepth, expanded),
    [data, rootKey, defaultExpandDepth, expanded],
  );

  const virtualized = rows.length > maxRenderNodes;
  const start = virtualized ? Math.max(0, Math.floor(scrollTop / rowHeight()) - 10) : 0;
  const end = virtualized ? Math.min(rows.length, Math.ceil((scrollTop + viewportH) / rowHeight()) + 10) : rows.length;
  const visible = rows.slice(start, end);

  const toggle = (path: string) => {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const row = rows[cursor];
    if (!row) return;
    switch (e.key) {
      case "ArrowDown":
        e.preventDefault();
        setCursor((c) => Math.min(rows.length - 1, c + 1));
        break;
      case "ArrowUp":
        e.preventDefault();
        setCursor((c) => Math.max(0, c - 1));
        break;
      case "ArrowRight":
        e.preventDefault();
        if (row.hasChildren) toggle(row.path);
        break;
      case "ArrowLeft":
        e.preventDefault();
        if (row.hasChildren && expanded.has(row.path)) toggle(row.path);
        else setCursor((c) => Math.max(0, c - 1));
        break;
      case "Enter":
      case " ":
        e.preventDefault();
        if (row.hasChildren) toggle(row.path);
        break;
      default:
        break;
    }
  };

  return (
    <div
      ref={containerRef}
      className={`min-h-0 overflow-auto font-mono text-[var(--text-body)] ${className}`}
      role="tree"
      aria-label="JSON value explorer"
      tabIndex={0}
      onKeyDown={onKeyDown}
      onScroll={(e) => {
        setScrollTop(e.currentTarget.scrollTop);
        if (e.currentTarget.clientHeight > 0) setViewportH(e.currentTarget.clientHeight);
      }}
    >
      {virtualized && start > 0 ? <div style={{ height: start * rowHeight() }} /> : null}
      {visible.map((row, i) => {
        const index = start + i;
        const isOpen = row.hasChildren && (row.depth < defaultExpandDepth || expanded.has(row.path));
        const changed = !row.hasChildren && leafChanged(prevData, row.path, (function get() {
          if (!row.path) return data;
          let cur: JsonValue = data;
          for (const seg of row.path.split(".")) {
            if (Array.isArray(cur)) cur = cur[Number(seg)];
            else if (cur !== null && typeof cur === "object") cur = (cur as { [k: string]: JsonValue })[seg];
          }
          return cur;
        })());
        const highlighted = highlightPath != null && (row.path === highlightPath || row.path === "");
        return (
          <div
            key={row.path || "root"}
            role="treeitem"
            aria-expanded={row.hasChildren ? isOpen : undefined}
            aria-level={row.depth + 1}
            aria-selected={index === cursor}
            data-changed={changed || undefined}
            data-highlight={highlighted || undefined}
            data-cursor={index === cursor || undefined}
            onClick={() => {
              setCursor(index);
              if (row.hasChildren) toggle(row.path);
            }}
            className={`flex items-center gap-1 text-[var(--color-text)] ${
              index === cursor ? "bg-[var(--color-surface-raised)]" : ""
            } ${highlighted ? "outline outline-1 outline-[var(--color-cyan)]" : ""} ${
              changed ? "bg-[rgba(255,200,87,0.08)]" : ""
            }`}
            style={{
              paddingLeft: row.depth * 16,
              height: rowHeight(),
              borderBottom: "1px solid var(--color-border)",
            }}
          >
            {row.hasChildren ? (
              <button
                type="button"
                aria-expanded={isOpen}
                aria-label={`${isOpen ? "collapse" : "expand"} ${row.label || "root"}`}
                onClick={(e) => {
                  e.stopPropagation();
                  toggle(row.path);
                }}
                className="min-h-[24px] min-w-[24px] shrink-0 border-0 bg-transparent p-0 font-mono text-[var(--color-cyan)]"
              >
                {isOpen ? "▾" : "▸"}
              </button>
            ) : (
              <span aria-hidden="true" className="inline-block w-[24px] shrink-0 text-center text-[var(--color-text-muted)]">
                ·
              </span>
            )}
            <span className="shrink-0 text-[var(--color-cyan)]">{row.label || (rootKey ?? "root")}</span>
            {!row.hasChildren && row.preview ? (
              <span className="truncate" style={{ color: LEAF_COLOR[row.kind] }}>
                {row.preview}
              </span>
            ) : null}
            {onCopyPath && row.path ? (
              <button
                type="button"
                aria-label={`copy path ${row.path}`}
                onClick={(e) => {
                  e.stopPropagation();
                  onCopyPath(row.path);
                }}
                className="ml-auto hidden min-h-[24px] min-w-[24px] shrink-0 border-0 bg-transparent p-0 font-mono text-[var(--text-micro)] text-[var(--color-text-muted)] hover:text-[var(--color-cyan)] group-hover:block"
              >
                ⧉
              </button>
            ) : null}
          </div>
        );
      })}
      {virtualized ? <div style={{ height: Math.max(0, (rows.length - end) * rowHeight()) }} /> : null}
    </div>
  );
}
