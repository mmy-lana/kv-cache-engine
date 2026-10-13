import { useEffect, useState } from "react";
import { api, ApiClientError, NetworkError } from "./lib/api";
import { CacheOpsConsole } from "./features/cache-ops/CacheOpsConsole";
import { Badge } from "./components/ui/Atoms";

type HealthState =
  | { kind: "loading" }
  | { kind: "online"; version: string }
  | { kind: "offline"; message: string };

export default function App() {
  const [health, setHealth] = useState<HealthState>({ kind: "loading" });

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
        className="flex items-center justify-between gap-2 border-b border-[var(--color-border)] px-3 py-2"
        style={{ paddingTop: "max(8px, env(safe-area-inset-top))" }}
      >
        <h1 className="glow-green font-mono text-lg text-[var(--color-phosphor)]">kv-cache-engine</h1>
        <div aria-live="polite">
          {health.kind === "loading" && <Badge tone="muted">connecting…</Badge>}
          {health.kind === "online" && <Badge tone="green">● ONLINE v{health.version}</Badge>}
          {health.kind === "offline" && <Badge tone="red">○ OFFLINE — {health.message}</Badge>}
        </div>
      </header>
      <main className="mx-auto flex min-h-0 w-full max-w-[1600px] flex-1 flex-col p-3 max-[430px]:p-2">
        <CacheOpsConsole />
      </main>
    </div>
  );
}
