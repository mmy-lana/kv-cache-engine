/** Panel — bordered surface with terminal title bar (specs/02 §3). */
import type { ReactNode } from "react";

export type PanelProps = {
  title: string;
  right?: ReactNode;
  scrollable?: boolean;
  tone?: "default" | "focused";
  children: ReactNode;
};

export function Panel({ title, right, scrollable = false, tone = "default", children }: PanelProps) {
  return (
    <section
      data-tone={tone}
      className={`flex min-h-0 flex-col rounded-[var(--radius-terminal)] border bg-[var(--color-surface)] ${
        tone === "focused"
          ? "border-[var(--color-border-bright)] glow-cyan"
          : "border-[var(--color-border)]"
      }`}
    >
      <header className="flex min-h-[36px] items-center justify-between gap-2 border-b border-[var(--color-border)] px-2 py-1">
        <h2 className="font-mono text-[var(--text-micro)] uppercase tracking-widest text-[var(--color-text-muted)]">
          {title}
        </h2>
        {right}
      </header>
      <div className={`min-h-0 flex-1 ${scrollable ? "overflow-y-auto" : ""}`}>{children}</div>
    </section>
  );
}
