import { useCallback, useState } from "react";
import { NavLink, Route, Routes, useNavigate } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./lib/api";
import { CacheOpsConsole } from "./features/cache-ops/CacheOpsConsole";
import { StatsInspector } from "./features/stats-inspector/StatsInspector";
import { JsonExplorer } from "./features/stats-inspector/JsonExplorer";
import { SnapshotPanel } from "./features/stats-inspector/SnapshotPanel";
import { Badge, EmptyState } from "./components/ui/Atoms";
import { Toast } from "./components/ui/Toast";
import { ErrorBoundary } from "./components/ui/ErrorBoundary";

export type ToastItem = { id: string; tone: "ok" | "error" | "warn"; message: string; detail?: string };
export type PushToast = (tone: "ok" | "error" | "warn", message: string, detail?: string) => void;

const TABS = [
  { to: "/", label: "CONSOLE", end: true },
  { to: "/explore", label: "EXPLORE" },
  { to: "/stats", label: "STATS" },
  { to: "/snapshots", label: "SNAPSHOTS" },
];

function ConnectionChip() {
  const { data, error } = useQuery({
    queryKey: ["health"],
    queryFn: async () => (await api.health()).data,
    refetchInterval: 5000,
  });
  if (error) return <Badge tone="red">○ OFFLINE</Badge>;
  if (!data) return <Badge tone="muted">connecting…</Badge>;
  return <Badge tone="green">● ONLINE v{data.version}</Badge>;
}

function OfflineBanner() {
  const queryClient = useQueryClient();
  const { error } = useQuery({
    queryKey: ["health"],
    queryFn: async () => (await api.health()).data,
    refetchInterval: 5000,
  });
  if (!error) return null;
  return (
    <div
      role="alert"
      className="flex items-center justify-between gap-2 border-b border-[var(--color-red)] bg-[rgba(255,79,94,0.08)] px-3 py-1 font-mono text-[var(--text-terminal)] text-[var(--color-red)]"
    >
      <span>backend unreachable — retrying automatically</span>
      <button
        type="button"
        onClick={() => queryClient.invalidateQueries({ queryKey: ["health"] })}
        className="min-h-[44px] border border-[var(--color-red)] px-2 text-[var(--color-red)]"
      >
        RETRY NOW
      </button>
    </div>
  );
}

export default function App() {
  const navigate = useNavigate();
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const pushToast: PushToast = useCallback((tone, message, detail) => {
    const id = `t${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
    setToasts((t) => [...t.slice(-3), { id, tone, message, detail }]);
  }, []);
  const dismissToast = useCallback((id: string) => setToasts((t) => t.filter((x) => x.id !== id)), []);

  return (
    <div className="flex h-full flex-col">
      <header
        className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--color-border)] px-3 py-2"
        style={{ paddingTop: "max(8px, env(safe-area-inset-top))" }}
      >
        <h1 className="glow-green font-mono text-lg text-[var(--color-phosphor)]">kv-cache-engine</h1>
        <nav aria-label="views" className="flex gap-1">
          {TABS.map((t) => (
            <NavLink
              key={t.to}
              to={t.to}
              end={t.end}
              className={({ isActive }) =>
                `min-h-[36px] border px-2 font-mono text-[var(--text-micro)] ${
                  isActive
                    ? "border-[var(--color-cyan)] text-[var(--color-cyan)] glow-cyan"
                    : "border-[var(--color-border)] text-[var(--color-text-muted)]"
                }`
              }
            >
              {t.label}
            </NavLink>
          ))}
        </nav>
        <ConnectionChip />
      </header>
      <OfflineBanner />
      <main className="mx-auto flex min-h-0 w-full max-w-[1600px] flex-1 flex-col p-3 max-[430px]:p-2">
        <Routes>
          <Route
            path="/"
            element={
              <ErrorBoundary resetKey="console">
                <CacheOpsConsole pushToast={pushToast} />
              </ErrorBoundary>
            }
          />
          <Route
            path="/explore"
            element={
              <ErrorBoundary resetKey="explore">
                <JsonExplorer />
              </ErrorBoundary>
            }
          />
          <Route
            path="/stats"
            element={
              <ErrorBoundary resetKey="stats">
                <StatsInspector />
              </ErrorBoundary>
            }
          />
          <Route
            path="/snapshots"
            element={
              <ErrorBoundary resetKey="snapshots">
                <SnapshotPanel pushToast={pushToast} />
              </ErrorBoundary>
            }
          />
          <Route
            path="*"
            element={
              <EmptyState
                icon="404"
                title="route not found"
                hint="this terminal path does not exist"
                action={
                  <button
                    type="button"
                    onClick={() => navigate("/")}
                    className="min-h-[44px] border border-[var(--color-cyan)] px-3 font-mono text-[var(--color-cyan)]"
                  >
                    BACK TO CONSOLE
                  </button>
                }
              />
            }
          />
        </Routes>
      </main>
      <div className="pointer-events-none fixed right-3 top-16 z-50 flex w-72 flex-col gap-2">
        {toasts.map((t) => (
          <Toast key={t.id} id={t.id} tone={t.tone} message={t.message} detail={t.detail} onDismiss={dismissToast} />
        ))}
      </div>
    </div>
  );
}
