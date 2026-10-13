import { useEffect, useMemo, useState } from "react";
import { api, ApiClientError, NetworkError } from "./lib/api";
import { useNow } from "./lib/clock";
import { Panel } from "./components/ui/Panel";
import { Badge, EmptyState, Spinner } from "./components/ui/Atoms";
import { Button } from "./components/ui/Button";
import { StatChip } from "./components/ui/StatChip";
import { KeyList } from "./components/ui/KeyList";
import { JsonTree } from "./components/ui/JsonTree";
import { Toast } from "./components/ui/Toast";
import type { KeyInfoDto, JsonValue } from "@kv-cache-engine/shared";

type HealthState =
  | { kind: "loading" }
  | { kind: "online"; uptimeMs: number; version: string }
  | { kind: "offline"; message: string };

const DEMO_KEYS: KeyInfoDto[] = [
  { key: "user:42", expires_at: null, created_at: 0, size_bytes: 60 },
  { key: "user:43", expires_at: Date.now() + 8000, created_at: 0, size_bytes: 22 },
  { key: "sess:token", expires_at: Date.now() + 90_000, created_at: 0, size_bytes: 48 },
];

const DEMO_JSON: JsonValue = {
  user: {
    id: 42,
    tags: ["a", "b"],
    profile: { name: "ada", active: true, avatar: null },
  },
};

/** Task 1/2 baseline route: backend liveness + design-system gallery. */
export default function App() {
  const [health, setHealth] = useState<HealthState>({ kind: "loading" });
  const [selected, setSelected] = useState<string | null>("user:42");
  const [filter, setFilter] = useState("*");
  const now = useNow();
  const spark = useMemo(() => [0.4, 0.5, 0.48, 0.62, 0.58, 0.7, 0.82], []);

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
    <main className="mx-auto flex max-w-[1600px] flex-col gap-3 p-3 max-[430px]:p-2" style={{ paddingTop: "max(12px, env(safe-area-inset-top))" }}>
      <h1 className="glow-green font-mono text-xl text-[var(--color-phosphor)]">kv-cache-engine</h1>
      <div aria-live="polite">
        {health.kind === "loading" && <Spinner label="pinging /api/health" />}
        {health.kind === "online" && (
          <Badge tone="green">● ONLINE v{health.version} · uptime {health.uptimeMs}ms</Badge>
        )}
        {health.kind === "offline" && <Badge tone="red">○ OFFLINE — {health.message}</Badge>}
      </div>

      <div className="grid grid-cols-2 gap-2 min-[768px]:grid-cols-4">
        <StatChip label="HIT RATIO" value="82.5" unit="%" sparkline={spark} accent="phosphor" />
        <StatChip label="KEYS" value={3} unit="live" accent="cyan" />
        <StatChip label="BYTES" value="130" unit="B" accent="amber" />
        <StatChip label="EVICTIONS" value={0} accent="phosphor" trend={0} />
      </div>

      <div className="grid min-h-[420px] grid-cols-1 gap-3 min-[768px]:grid-cols-[280px_1fr]">
        <Panel title="KEY INDEX" scrollable>
          <KeyList
            keys={DEMO_KEYS}
            selectedKey={selected}
            onSelect={setSelected}
            nowMs={now}
            filter={filter}
            onFilterChange={setFilter}
          />
        </Panel>
        <Panel title="VALUE EXPLORER" scrollable tone="focused">
          <JsonTree data={DEMO_JSON} onCopyPath={() => {}} />
        </Panel>
      </div>

      <Panel title="CONTROLS">
        <div className="flex flex-wrap items-center gap-2 p-2">
          <Button variant="primary">SAVE SNAP</Button>
          <Button variant="cyan">LOAD SNAP</Button>
          <Button variant="danger">FLUSH</Button>
          <Button variant="ghost" loading>
            SWEEPING
          </Button>
          <EmptyState icon="◻" title="persistence disabled" hint="configure TURSO_DATABASE_URL to enable snapshots" />
          <Toast
            id="demo"
            tone="error"
            message="value mismatch for key user:42"
            detail="expected {id:41}, found {id:42}"
            onDismiss={() => {}}
          />
        </div>
      </Panel>
    </main>
  );
}
