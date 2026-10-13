/** Button — variants map to the terminal glow language (specs/02 §3). */
import type { ButtonHTMLAttributes, MouseEvent, ReactNode } from "react";

export type ButtonProps = {
  variant?: "primary" | "ghost" | "danger" | "cyan";
  size?: "sm" | "md";
  loading?: boolean;
  disabled?: boolean;
  type?: "button" | "submit";
  onClick?: (e: MouseEvent<HTMLButtonElement>) => void;
  children: ReactNode;
  "aria-label"?: string;
} & Omit<ButtonHTMLAttributes<HTMLButtonElement>, "type" | "onClick">;

const VARIANT: Record<NonNullable<ButtonProps["variant"]>, string> = {
  primary:
    "border-[var(--color-phosphor-dim)] text-[var(--color-phosphor)] hover:glow-green",
  ghost:
    "border-[var(--color-border)] text-[var(--color-text-muted)] hover:text-[var(--color-text)] hover:border-[var(--color-border-bright)]",
  danger: "border-[var(--color-red)] text-[var(--color-red)] hover:glow-red",
  cyan: "border-[var(--color-cyan-dim)] text-[var(--color-cyan)] hover:glow-cyan",
};

export function Button({
  variant = "primary",
  size = "md",
  loading = false,
  disabled = false,
  type = "button",
  onClick,
  children,
  className = "",
  ...rest
}: ButtonProps) {
  const sizing =
    size === "sm" ? "min-h-[36px] px-2 text-[var(--text-micro)]" : "px-3 text-[var(--text-terminal)]";
  return (
    <button
      type={type}
      disabled={disabled || loading}
      onClick={onClick}
      data-variant={variant}
      data-loading={loading || undefined}
      className={`inline-flex items-center justify-center gap-1 rounded-[var(--radius-terminal)] border bg-[var(--color-surface)] font-mono ${sizing} ${VARIANT[variant]} disabled:cursor-not-allowed disabled:opacity-40 ${className}`}
      {...rest}
    >
      {loading ? <span aria-hidden="true" className="animate-[var(--animate-blink)]">▍</span> : null}
      {children}
    </button>
  );
}
