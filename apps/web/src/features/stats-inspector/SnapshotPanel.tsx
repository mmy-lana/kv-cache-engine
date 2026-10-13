/** Snapshot panel — save/load/list with degraded "persistence disabled" mode
 * (specs/04 §3). The auto-interval toggle is local UI state only: the server
 * interval is env-driven (SNAPSHOT_AUTO_INTERVAL_SECS). */
import { useCallback, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { SnapshotSummary } from "@kv-cache-engine/shared";
import { api, ApiClientError } from "../../lib/api";
import { Button } from "../../components/ui/Button";
import { Badge, EmptyState } from "../../components/ui/Atoms";
import { Panel } from "../../components/ui/Panel";

function relTime(ms: number): string {
  const d = Date.now() - ms;
  if (d < 60_000) return `${Math.floor(d / 1000)}s ago`;
  if (d < 3_600_000) return `${Math.floor(d / 60_000)}m ago`;
  return `${Math.floor(d / 3_600_000)}h ago`;
}

export function SnapshotPanel({ pushToast }: { pushToast: (tone: "ok" | "error" | "warn", msg: string, detail?: string) => void }) {
  const [busy, setBusy] = useState(false);
  const [confirmLoad, setConfirmLoad] = useState<string | null>(null);
  const [autoToggle, setAutoToggle] = useState(false);
  const [nameInput, setNameInput] = useState("");

  const queryClient = useQueryClient();
  const healthQuery = useQuery({
    queryKey: ["health"],
    queryFn: async () => (await api.health()).data,
  });
  const enabled = healthQuery.data?.persistence_enabled ?? null;
  const listQuery = useQuery({
    queryKey: ["snapshots"],
    queryFn: async () => (await api.snapshotList()).data,
    enabled: enabled === true,
  });
  const list: SnapshotSummary[] = listQuery.data ?? [];

  const refresh = useCallback(async () => {
    await queryClient.invalidateQueries({ queryKey: ["snapshots"] });
    await queryClient.invalidateQueries({ queryKey: ["health"] });
  }, [queryClient]);

  const save = useCallback(async () => {
    setBusy(true);
    try {
      const { data } = await api.snapshotSave(nameInput || undefined);
      pushToast("ok", `snapshot ${data.snapshot_name} saved`, `${data.entries_saved} entries · ${data.bytes_saved}B`);
      setNameInput("");
      await refresh();
    } catch (err) {
      pushToast(
        "error",
        err instanceof ApiClientError ? err.message : "save failed",
        err instanceof ApiClientError ? `${err.code} · req ${err.requestId}` : undefined,
      );
    } finally {
      setBusy(false);
    }
  }, [nameInput, pushToast, refresh]);

  const load = useCallback(
    async (name?: string) => {
      setBusy(true);
      setConfirmLoad(null);
      try {
        const { data } = await api.snapshotLoad(name);
        pushToast("ok", `loaded ${data.snapshot_name}`, `${data.restored} restored · ${data.skipped_expired} expired skipped`);
      } catch (err) {
        pushToast(
          "error",
          err instanceof ApiClientError ? err.message : "load failed",
          err instanceof ApiClientError ? `${err.code} · req ${err.requestId}` : undefined,
        );
      } finally {
        setBusy(false);
      }
    },
    [pushToast],
  );

  const latest = list[0];

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <Panel
        title="SNAPSHOTS"
        right={
          enabled === null ? (
            <Badge tone="muted">checking…</Badge>
          ) : enabled ? (
            <Badge tone="green">PERSISTENCE: ENABLED</Badge>
          ) : (
            <Badge tone="muted">PERSISTENCE: DISABLED</Badge>
          )
        }
        scrollable
      >
        <div className="flex flex-col gap-3 p-2">
          {enabled === false ? (
            <EmptyState
              icon="◻"
              title="persistence disabled"
              hint="set TURSO_DATABASE_URL (optional TURSO_AUTH_TOKEN) to enable snapshot save/load"
            />
          ) : (
            <>
              <div className="flex flex-wrap items-center gap-2">
                <input
                  value={nameInput}
                  onChange={(e) => setNameInput(e.target.value)}
                  placeholder="snapshot name (default snap-<unix_ms>)"
                  aria-label="snapshot name"
                  spellCheck={false}
                  className="min-h-[44px] flex-1 border border-[var(--color-border)] bg-[var(--color-surface-raised)] px-2 font-mono text-[var(--text-terminal)] text-[var(--color-text)] outline-none"
                />
                <Button onClick={save} loading={busy} aria-label="save snapshot now">
                  SAVE NOW
                </Button>
                <Button
                  variant="cyan"
                  disabled={!latest}
                  onClick={() => setConfirmLoad(latest?.snapshot_name ?? null)}
                  aria-label="load latest snapshot"
                >
                  LOAD LATEST
                </Button>
                <label className="flex min-h-[44px] items-center gap-1 font-mono text-[var(--text-micro)] text-[var(--color-text-muted)]">
                  <input
                    type="checkbox"
                    checked={autoToggle}
                    onChange={(e) => {
                      setAutoToggle(e.target.checked);
                      pushToast(
                        "warn",
                        "auto-snapshot toggle is UI-local",
                        "server interval is env-driven: SNAPSHOT_AUTO_INTERVAL_SECS",
                      );
                    }}
                    className="min-h-[16px] min-w-[16px]"
                  />
                  auto
                </label>
              </div>

              {latest ? (
                <div className="rounded-[var(--radius-terminal)] border border-[var(--color-border-bright)] bg-[var(--color-surface-raised)] p-2 font-mono text-[var(--text-terminal)]">
                  <div className="text-[var(--text-micro)] uppercase tracking-widest text-[var(--color-text-muted)]">
                    last snapshot
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    <Badge tone="cyan">{latest.snapshot_name}</Badge>
                    <span>{latest.entry_count} entries</span>
                    <span>{latest.total_bytes}B</span>
                    <span>{relTime(latest.created_at)}</span>
                    <Badge tone="amber">{latest.source}</Badge>
                  </div>
                </div>
              ) : null}

              <table className="w-full border-collapse font-mono text-[var(--text-terminal)]">
                <caption className="sr-only">snapshot list</caption>
                <thead>
                  <tr className="text-left text-[var(--text-micro)] uppercase tracking-widest text-[var(--color-text-muted)]">
                    <th className="border-b border-[var(--color-border)] p-1">name</th>
                    <th className="border-b border-[var(--color-border)] p-1">entries</th>
                    <th className="border-b border-[var(--color-border)] p-1">bytes</th>
                    <th className="border-b border-[var(--color-border)] p-1">source</th>
                    <th className="border-b border-[var(--color-border)] p-1">created</th>
                    <th className="border-b border-[var(--color-border)] p-1" aria-label="actions" />
                  </tr>
                </thead>
                <tbody>
                  {list.map((s) => (
                    <tr key={s.snapshot_name} className="text-[var(--color-text)]">
                      <td className="border-b border-[var(--color-border)] p-1">{s.snapshot_name}</td>
                      <td className="border-b border-[var(--color-border)] p-1">{s.entry_count}</td>
                      <td className="border-b border-[var(--color-border)] p-1">{s.total_bytes}</td>
                      <td className="border-b border-[var(--color-border)] p-1">{s.source}</td>
                      <td className="border-b border-[var(--color-border)] p-1">{relTime(s.created_at)}</td>
                      <td className="border-b border-[var(--color-border)] p-1 text-right">
                        <Button size="sm" variant="cyan" onClick={() => setConfirmLoad(s.snapshot_name)}>
                          LOAD
                        </Button>
                      </td>
                    </tr>
                  ))}
                  {list.length === 0 ? (
                    <tr>
                      <td colSpan={6} className="p-2 text-[var(--color-text-muted)]">
                        no snapshots yet
                      </td>
                    </tr>
                  ) : null}
                </tbody>
              </table>
            </>
          )}
        </div>
      </Panel>

      {confirmLoad ? (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="confirm snapshot load"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4"
        >
          <div className="w-full max-w-md rounded-[var(--radius-terminal)] border border-[var(--color-red)] bg-[var(--color-surface-raised)] p-4 font-mono">
            <div className="text-[var(--color-red)]">LOAD SNAPSHOT (destructive)</div>
            <p className="my-2 text-[var(--color-text)]">
              Loading <span className="text-[var(--color-cyan)]">{confirmLoad}</span> replaces the entire
              in-memory map. Keys not in the snapshot are lost.
            </p>
            <div className="flex justify-end gap-2">
              <Button variant="ghost" onClick={() => setConfirmLoad(null)}>
                CANCEL
              </Button>
              <Button variant="danger" loading={busy} onClick={() => load(confirmLoad)}>
                REPLACE MAP
              </Button>
            </div>
          </div>
        </div>
      ) : null}
    </div>
  );
}
