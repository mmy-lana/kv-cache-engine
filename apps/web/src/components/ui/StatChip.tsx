/** StatChip — single metric tile with optional trend + sparkline. */
import type { MouseEventHandler } from "react";

export type StatChipProps = {
  label: string;
  value: string | number;
  unit?: string;
  trend?: number | null;
  accent?: "phosphor" | "cyan" | "amber" | "red";
  sparkline?: number[];
  loading?: boolean;
  onClick?: () => void;
};

const ACCENT: Record<NonNullable<StatChipProps["accent"]>, string> = {
  phosphor: "var(--color-phosphor)",
  cyan: "var(--color-cyan)",
  amber: "var(--color-amber)",
  red: "var(--color-red)",
};

function Sparkline({ points, color }: { points: number[]; color: string }) {
  if (points.length < 2) return null;
  const w = 72;
  const h = 20;
  const min = Math.min(...points);
  const max = Math.max(...points);
  const span = max - min || 1;
  const coords = points
    .map((p, i) => `${(i / (points.length - 1)) * w},${h - ((p - min) / span) * (h - 2) - 1}`)
    .join(" ");
  return (
    <svg width={w} height={h} aria-hidden="true" data-testid="sparkline">
      <polyline points={coords} fill="none" stroke={color} strokeWidth="1.5" />
    </svg>
  );
}

export function StatChip({
  label,
  value,
  unit,
  trend,
  accent = "phosphor",
  sparkline,
  loading = false,
  onClick,
}: StatChipProps) {
  const color = ACCENT[accent];
  const clickable: { onClick?: MouseEventHandler<HTMLDivElement>; role?: string; tabIndex?: number } = {};
  if (onClick) {
    clickable.onClick = onClick;
    clickable.role = "button";
    clickable.tabIndex = 0;
  }
  return (
    <div
      {...clickable}
      aria-label={onClick ? `${label}: ${value}` : undefined}
      className="flex min-h-[44px] min-w-[44px] flex-col justify-between gap-1 rounded-[var(--radius-terminal)] border border-[var(--color-border)] bg-[var(--color-surface)] p-2 font-mono"
      style={loading ? undefined : { borderLeft: `2px solid ${color}` }}
      data-loading={loading || undefined}
    >
      <div className="flex items-center justify-between gap-2 text-[var(--text-micro)] uppercase tracking-widest text-[var(--color-text-muted)]">
        <span>{label}</span>
        {trend != null && trend !== 0 ? (
          <span style={{ color: trend > 0 ? ACCENT.phosphor : ACCENT.red }} aria-label={`trend ${trend > 0 ? "up" : "down"}`}>
            {trend > 0 ? "▲" : "▼"}
          </span>
        ) : null}
      </div>
      {loading ? (
        <div className="h-4 w-16 animate-pulse bg-[var(--color-surface-raised)]" aria-label={`${label} loading`} />
      ) : (
        <div className="flex items-end justify-between gap-2">
          <span className="text-[var(--text-body)]" style={{ color }}>
            {value}
            {unit ? <span className="ml-0.5 text-[var(--text-micro)] text-[var(--color-text-muted)]">{unit}</span> : null}
          </span>
          {sparkline ? <Sparkline points={sparkline} color={color} /> : null}
        </div>
      )}
    </div>
  );
}
