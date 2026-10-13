/** KeyList — live key index with TTL countdowns and glob filter input. */
import { useId } from "react";
import type { KeyInfoDto } from "@kv-cache-engine/shared";
import { Badge, EmptyState, Spinner } from "./Atoms";
import { globMatch, isValidGlob } from "../../lib/glob";

export type KeyListProps = {
  keys: KeyInfoDto[];
  selectedKey: string | null;
  onSelect: (key: string) => void;
  onDelete?: (key: string) => void;
  nowMs: number;
  filter: string;
  onFilterChange: (f: string) => void;
  loading?: boolean;
  emptyState?: React.ReactNode;
};

function ttlBadge(expiresAt: number | null | undefined, now: number) {
  if (expiresAt == null) return <Badge tone="green">∞</Badge>;
  const remaining = expiresAt - now;
  if (remaining <= 0) return <Badge tone="red">expired</Badge>;
  if (remaining < 10_000) return <Badge tone="amber">{(remaining / 1000).toFixed(1)}s</Badge>;
  return <Badge tone="cyan">{Math.ceil(remaining / 1000)}s</Badge>;
}

export function KeyList({
  keys,
  selectedKey,
  onSelect,
  onDelete,
  nowMs,
  filter,
  onFilterChange,
  loading = false,
  emptyState,
}: KeyListProps) {
  const filterId = useId();
  const valid = isValidGlob(filter);
  const visible = valid ? keys.filter((k) => globMatch(filter, k.key)) : [];

  return (
    <div className="flex min-h-0 flex-col gap-2 p-2">
      <div className="flex items-center gap-2">
        <label htmlFor={filterId} className="font-mono text-[var(--text-micro)] text-[var(--color-text-muted)]">
          glob
        </label>
        <input
          id={filterId}
          value={filter}
          onChange={(e) => onFilterChange(e.target.value)}
          placeholder="user:*"
          spellCheck={false}
          aria-label="key glob filter"
          aria-invalid={!valid}
          className={`min-h-[36px] w-full border bg-[var(--color-surface-raised)] px-2 font-mono text-[var(--text-terminal)] text-[var(--color-text)] outline-none ${
            valid ? "border-[var(--color-border)]" : "border-[var(--color-red)]"
          }`}
        />
        <span aria-live="polite" className="font-mono text-[var(--text-micro)] text-[var(--color-text-muted)]">
          {valid ? `${visible.length}/${keys.length}` : "bad glob"}
        </span>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto" role="listbox" aria-label="cache keys">
        {loading ? (
          <Spinner label="loading keys" />
        ) : visible.length === 0 ? (
          (emptyState ?? <EmptyState icon="◻" title="no keys" hint="SET a key from the terminal below" />)
        ) : (
          visible.map((k) => {
            const selected = k.key === selectedKey;
            return (
              <div
                key={k.key}
                role="option"
                aria-selected={selected}
                tabIndex={0}
                onClick={() => onSelect(k.key)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    onSelect(k.key);
                  }
                }}
                className={`flex min-h-[44px] cursor-pointer items-center justify-between gap-2 border-b border-[var(--color-border)] px-2 font-mono text-[var(--text-terminal)] ${
                  selected
                    ? "bg-[var(--color-surface-raised)] text-[var(--color-cyan)] glow-cyan"
                    : "text-[var(--color-text)] hover:bg-[var(--color-surface-raised)]"
                }`}
              >
                <span className="truncate">{k.key}</span>
                <span className="flex shrink-0 items-center gap-1">
                  {ttlBadge(k.expires_at, nowMs)}
                  {onDelete ? (
                    <button
                      type="button"
                      aria-label={`delete key ${k.key}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        onDelete(k.key);
                      }}
                      className="min-h-[44px] min-w-[44px] border-0 bg-transparent p-0 font-mono text-[var(--color-red)] hover:glow-red"
                    >
                      DEL
                    </button>
                  ) : null}
                </span>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}
