/** Toast — envelope-error/success surface (specs/02 §3). */
export type ToastProps = {
  id: string;
  tone: "ok" | "error" | "warn";
  message: string;
  detail?: string;
  onDismiss: (id: string) => void;
};

const TONE: Record<ToastProps["tone"], { border: string; text: string; glyph: string }> = {
  ok: { border: "var(--color-phosphor-dim)", text: "var(--color-phosphor)", glyph: "OK" },
  warn: { border: "var(--color-amber)", text: "var(--color-amber)", glyph: "!!" },
  error: { border: "var(--color-red)", text: "var(--color-red)", glyph: "ERR" },
};

export function Toast({ id, tone, message, detail, onDismiss }: ToastProps) {
  const t = TONE[tone];
  return (
    <div
      role={tone === "error" ? "alert" : "status"}
      data-tone={tone}
      className="pointer-events-auto flex items-start gap-2 rounded-[var(--radius-terminal)] border bg-[var(--color-surface-raised)] px-3 py-2 font-mono text-[var(--text-terminal)]"
      style={{ borderColor: t.border }}
    >
      <span aria-hidden="true" style={{ color: t.text }}>
        [{t.glyph}]
      </span>
      <div className="min-w-0 flex-1">
        <div className="text-[var(--color-text)]">{message}</div>
        {detail ? <div className="text-[var(--text-micro)] text-[var(--color-text-muted)]">{detail}</div> : null}
      </div>
      <button
        type="button"
        aria-label="dismiss notification"
        onClick={() => onDismiss(id)}
        className="min-h-[24px] min-w-[24px] border-0 bg-transparent p-0 font-mono text-[var(--color-text-muted)] hover:text-[var(--color-text)]"
      >
        ✕
      </button>
    </div>
  );
}
