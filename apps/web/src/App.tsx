import { useEffect, useState } from "react";
import { api, ApiClientError, NetworkError } from "./lib/api";

type HealthState =
  | { kind: "loading" }
  | { kind: "online"; uptimeMs: number; version: string }
  | { kind: "offline"; message: string };

/**
 * Task 1 smoke route: proves the SPA boots, the typed envelope client works,
 * and the /api proxy reaches the Rust backend.
 */
export default function App() {
  const [health, setHealth] = useState<HealthState>({ kind: "loading" });

  useEffect(() => {
    let alive = true;
    api
      .health()
      .then(({ data }) => {
        if (alive) setHealth({ kind: "online", uptimeMs: data.uptime_ms, version: data.version });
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
    return () => {
      alive = false;
    };
  }, []);

  return (
    <main
      style={{
        display: "flex",
        flexDirection: "column",
        gap: 12,
        padding: "max(24px, env(safe-area-inset-top)) max(24px, env(safe-area-inset-right)) 24px max(24px, env(safe-area-inset-left))",
        maxWidth: 960,
        margin: "0 auto",
      }}
    >
      <h1 style={{ margin: 0, fontSize: 28, textShadow: "0 0 12px rgba(51,255,153,0.4)" }}>
        kv-cache-engine
      </h1>
      <p style={{ margin: 0, color: "var(--color-phosphor-dim)" }}>
        single-node in-memory KV cache · terminal console
      </p>
      <section
        aria-label="backend connection status"
        style={{
          border: "1px solid var(--color-term-border)",
          background: "var(--color-term-panel)",
          padding: 16,
          borderRadius: 8,
        }}
      >
        {health.kind === "loading" && <span>pinging /api/health…</span>}
        {health.kind === "online" && (
          <span>
            <span style={{ color: "var(--color-phosphor)" }}>● ONLINE</span>{" "}
            <span style={{ color: "var(--color-cyan-glow)" }}>
              v{health.version} · uptime {health.uptimeMs}ms
            </span>
          </span>
        )}
        {health.kind === "offline" && (
          <span style={{ color: "var(--color-danger)" }}>○ OFFLINE — {health.message}</span>
        )}
      </section>
    </main>
  );
}
