/** Minimal supporting atoms: Badge, Spinner, EmptyState (specs/02 §3). */
import type { ReactNode } from "react";

export type BadgeProps = {
  tone: "green" | "cyan" | "amber" | "red" | "muted";
  children: ReactNode;
};

const BADGE_TONE: Record<BadgeProps["tone"], string> = {
  green: "border-[var(--color-phosphor-dim)] text-[var(--color-phosphor)]",
  cyan: "border-[var(--color-cyan-dim)] text-[var(--color-cyan)]",
  amber: "border-[var(--color-amber)] text-[var(--color-amber)]",
  red: "border-[var(--color-red)] text-[var(--color-red)]",
  muted: "border-[var(--color-border)] text-[var(--color-text-muted)]",
};

export function Badge({ tone, children }: BadgeProps) {
  return (
    <span
      data-tone={tone}
      className={`inline-flex min-h-[20px] items-center rounded-[var(--radius-terminal)] border px-1.5 font-mono text-[var(--text-micro)] leading-none ${BADGE_TONE[tone]}`}
    >
      {children}
    </span>
  );
}

export function Spinner({ label }: { label?: string }) {
  return (
    <span role="status" aria-live="polite" className="inline-flex items-center gap-1 font-mono text-[var(--text-terminal)] text-[var(--color-phosphor)]">
      <span aria-hidden="true" className="animate-[var(--animate-blink)]">
        ▍
      </span>
      {label ?? "loading"}
    </span>
  );
}

export function EmptyState({
  icon,
  title,
  hint,
  action,
}: {
  icon?: string;
  title: string;
  hint?: string;
  action?: ReactNode;
}) {
  return (
    <div className="flex min-h-[120px] flex-col items-center justify-center gap-2 p-4 text-center font-mono">
      {icon ? (
        <div aria-hidden="true" className="text-2xl text-[var(--color-text-muted)]">
          {icon}
        </div>
      ) : null}
      <div className="text-[var(--color-text)]">{title}</div>
      {hint ? <div className="text-[var(--text-micro)] text-[var(--color-text-muted)]">{hint}</div> : null}
      {action}
    </div>
  );
}
