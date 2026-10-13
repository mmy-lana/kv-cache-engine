import { useCallback, useEffect, useState } from "react";
import { api, ApiClientError, NetworkError } from "./lib/api";
import { CacheOpsConsole } from "./features/cache-ops/CacheOpsConsole";
import { StatsInspector } from "./features/stats-inspector/StatsInspector";
import { JsonExplorer } from "./features/stats-inspector/JsonExplorer";
import { SnapshotPanel } from "./features/stats-inspector/SnapshotPanel";
import { Badge } from "./components/ui/Atoms";
import { Toast } from "./components/ui/Toast";

type HealthState =
  | { kind: "loading" }
  | { kind: "online"; version: string }
  | { kind: "offline"; message: string };

type ToastItem = { id: string; tone: "ok" | "error" | "warn"; message: string; detail?: string };
type View = "console" | "stats" | "explore" | "snapshots";

const TABS: { id: View; label: string }[] = [
  { id: "console", label: "CONSOLE" },
  { id: "stats", label: "STATS" },
  { id: "explore", label: "EXPLORE" },
  { id: "snapshots", label: "SNAPSHOTS" },
];

export default function App() {
  const [health, setHealth] = useState<HealthState>({ kind: "loading" });
  const [view, setView] = useState<View>("console");
  const [toasts, setToasts] = useState<ToastItem[]>([]);

  const pushToast = useCallback((tone: "ok" | "error" | "warn", message: string, detail?: string) => {
    const id = `t${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
    setToasts((t) => [...t.slice(-3), { id, tone, message, detail }]);
  }, []);
  const dismissToast = useCallback((id: string) => setToasts((t) => t.filter((x) => x.id !== id)), []);

  useEffect(() => {
    let alive = true;
    const ping = () =>
      api
        .health()
        .then(({ data }) => {
          if (alive) setHealth({ kind: "online", version: data.version });
        })
        .catch((err: unknown) => {
          if (!alive) return;
          const message =
            err instanceof NetworkError
              ? "backend unreachable — is the API on :8111?"
              : err instanceof ApiClientError
                ? `${err.code}: ${err.message}`
                : "unknown failure";
          setHealth({ kind: "offline", message });
        });
    ping();
    const iv = setInterval(ping, 5000);
    return () => {
      alive = false;
      clearInterval(iv);
    };
  }, []);

  return (
    <div className="flex h-full flex-col">
      <header
        className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--color-border)] px-3 py-2"
        style={{ paddingTop: "max(8px, env(safe-area-inset-top))" }}
      >
        <h1 className="glow-green font-mono text-lg text-[var(--color-phosphor)]">kv-cache-engine</h1>
        <nav aria-label="views" className="flex gap-1">
          {TABS.map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() => setView(t.id)}
              aria-current={view === t.id ? "page" : undefined}
              className={`min-h-[36px] border px-2 font-mono text-[var(--text-micro)] ${
                view === t.id
                  ? "border-[var(--color-cyan)] text-[var(--color-cyan)] glow-cyan"
                  : "border-[var(--color-border)] text-[var(--color-text-muted)]"
              }`}
            >
              {t.label}
            </button>
          ))}
        </nav>
        <div aria-live="polite">
          {health.kind === "loading" && <Badge tone="muted">connecting…</Badge>}
          {health.kind === "online" && <Badge tone="green">● ONLINE v{health.version}</Badge>}
          {health.kind === "offline" && <Badge tone="red">○ OFFLINE — {health.message}</Badge>}
        </div>
      </header>
      <main className="mx-auto flex min-h-0 w-full max-w-[1600px] flex-1 flex-col p-3 max-[430px]:p-2">
        {view === "console" && <CacheOpsConsole />}
        {view === "stats" && <StatsInspector />}
        {view === "explore" && <JsonExplorer />}
        {view === "snapshots" && <SnapshotPanel pushToast={pushToast} />}
      </main>
      <div className="pointer-events-none fixed right-3 top-16 z-50 flex w-72 flex-col gap-2">
        {toasts.map((t) => (
          <Toast key={t.id} id={t.id} tone={t.tone} message={t.message} detail={t.detail} onDismiss={dismissToast} />
        ))}
      </div>
    </div>
  );
}
