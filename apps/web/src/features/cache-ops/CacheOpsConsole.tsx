/** Cache Operations Console — the primary feature (Task 3).
 * Terminal command bar → typed API calls → request/response log pane;
 * KeyList wired to KEYS with live TTL countdowns; selection opens the entry
 * in a JsonTree. */
import { useCallback, useEffect, useRef, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { KeyInfoDto, JsonValue } from "@kv-cache-engine/shared";
import { api, ApiClientError } from "../../lib/api";
import { useNow } from "../../lib/clock";
import { CommandError, parseCommand } from "./parseCommand";
import { TerminalInput } from "../../components/ui/TerminalInput";
import { KeyList } from "../../components/ui/KeyList";
import { JsonTree } from "../../components/ui/JsonTree";
import { Panel } from "../../components/ui/Panel";
import { Badge, EmptyState, Spinner } from "../../components/ui/Atoms";

type LogEntry = {
  id: number;
  command: string;
  ok: boolean;
  status?: number;
  summary: string;
  payload?: JsonValue;
};

let logSeq = 0;


export function CacheOpsConsole({ pushToast }: { pushToast?: (tone: "ok" | "error" | "warn", msg: string, detail?: string) => void }) {
  const [input, setInput] = useState("");
  const [history, setHistory] = useState<string[]>([]);
  const [log, setLog] = useState<LogEntry[]>([]);
  const [busy, setBusy] = useState(false);
  const [errorShake, setErrorShake] = useState(false);
  const [filter, setFilter] = useState("*");
  const [searchParams, setSearchParams] = useSearchParams();
  const selected = searchParams.get("key");
  const setSelected = useCallback(
    (key: string | null) => {
      setSearchParams(key ? { key } : {}, { replace: true });
    },
    [setSearchParams],
  );
  const now = useNow();
  const logEndRef = useRef<HTMLDivElement>(null);
  const queryClient = useQueryClient();

  // Server state via React Query: live key index, selected entry detail.
  const keysQuery = useQuery({
    queryKey: ["keys"],
    queryFn: async () => (await api.keys("*")).data,
    refetchInterval: 2000,
  });
  const keys: KeyInfoDto[] = keysQuery.data?.keys ?? [];
  const keysLoading = keysQuery.isFetching;

  const entryQuery = useQuery({
    queryKey: ["entry", selected],
    queryFn: async () => (await api.get(selected!)).data,
    enabled: selected != null,
    refetchInterval: 1000,
    retry: false,
  });
  const entry = entryQuery.data?.value ?? null;
  const entryMeta = entryQuery.data
    ? {
        hitCount: entryQuery.data.hit_count,
        createdAt: entryQuery.data.created_at,
        sizeBytes: entryQuery.data.size_bytes,
        expiresAt: entryQuery.data.expires_at ?? null,
      }
    : null;

  const pushLog = useCallback((e: Omit<LogEntry, "id">) => {
    setLog((prev) => [...prev.slice(-199), { ...e, id: ++logSeq }]);
  }, []);

  const refreshKeys = useCallback(async () => {
    await queryClient.invalidateQueries({ queryKey: ["keys"] });
  }, [queryClient]);

  useEffect(() => {
    logEndRef.current?.scrollIntoView({ block: "end" });
  }, [log]);

  const runCommand = useCallback(
    async (command: string) => {
      setHistory((h) => (h[h.length - 1] === command ? h : [...h, command]));
      setInput("");
      let parsed;
      try {
        parsed = parseCommand(command);
      } catch (err) {
        if (err instanceof CommandError) {
          pushLog({ command, ok: false, summary: err.message });
          setErrorShake(true);
          setTimeout(() => setErrorShake(false), 400);
          pushToast?.("warn", err.message);
          return;
        }
        throw err;
      }
      setBusy(true);
      try {
        switch (parsed.kind) {
          case "set": {
            const { data } = await api.set(parsed.req);
            pushLog({ command, ok: true, summary: `${data.created ? "created" : "overwritten"} ${data.key} (evicted ${data.evicted})`, payload: data as unknown as JsonValue });
            pushToast?.("ok", `SET ${data.key}`, data.created ? "created" : "overwritten");
            break;
          }
          case "get": {
            const { data } = await api.get(parsed.key);
            pushLog({ command, ok: true, summary: `${data.key} hits=${data.hit_count} size=${data.size_bytes}B`, payload: data.value });
            setSelected(parsed.key);
            break;
          }
          case "del": {
            const { data } = await api.del(parsed.key);
            pushLog({ command, ok: true, summary: `${data.key} deleted=${data.deleted}`, payload: data as unknown as JsonValue });
            pushToast?.(data.deleted ? "ok" : "warn", `DEL ${data.key}`, data.deleted ? "tombstone written" : "no live entry");
            break;
          }
          case "exists": {
            const { data } = await api.exists(parsed.key);
            pushLog({ command, ok: true, summary: `${data.key} exists=${data.exists}`, payload: data as unknown as JsonValue });
            break;
          }
          case "ttl": {
            const { data } = await api.ttl(parsed.key);
            pushLog({
              command,
              ok: true,
              summary: `${data.key} ttl=${data.ttl_ms == null ? "∞" : `${data.ttl_ms}ms`}`,
              payload: data as unknown as JsonValue,
            });
            break;
          }
          case "keys": {
            const { data } = await api.keys(parsed.pattern);
            pushLog({ command, ok: true, summary: `${data.returned}/${data.total} keys`, payload: data.keys.map((k) => k.key) as unknown as JsonValue });
            setFilter(parsed.pattern);
            break;
          }
          case "cas": {
            const { data } = await api.cas(parsed.req);
            pushLog({ command, ok: true, summary: `${data.key} swapped (evicted ${data.evicted})`, payload: data as unknown as JsonValue });
            pushToast?.("ok", `CAS ${data.key}`, "compare matched");
            break;
          }
          case "flush": {
            const { data } = await api.flush();
            pushLog({ command, ok: true, summary: `flushed ${data.flushed} keys, freed ${data.freed_bytes}B`, payload: data as unknown as JsonValue });
            pushToast?.("warn", "FLUSH", `${data.flushed} keys removed`);
            break;
          }
        }
        await refreshKeys();
      } catch (err) {
        const summary =
          err instanceof ApiClientError
            ? `HTTP ${err.status} ${err.code}: ${err.message}`
            : "network failure — backend unreachable";
        pushLog({ command, ok: false, status: err instanceof ApiClientError ? err.status : undefined, summary });
        pushToast?.(
          "error",
          err instanceof ApiClientError ? err.message : "backend unreachable",
          err instanceof ApiClientError ? `${err.code} · req ${err.requestId}` : undefined,
        );
        if (err instanceof ApiClientError && err.code === "conflict" && err.details !== undefined) {
          pushLog({ command, ok: false, summary: "conflicting current value:", payload: err.details as JsonValue });
        }
      } finally {
        setBusy(false);
      }
    },
    [pushLog, pushToast, refreshKeys],
  );

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <div className="grid min-h-0 flex-1 grid-cols-1 gap-3 min-[768px]:grid-cols-[280px_1fr]">
        <Panel
          title="KEY INDEX"
          scrollable
          right={<Badge tone="muted">{keys.length}</Badge>}
        >
          <KeyList
            keys={keys}
            selectedKey={selected}
            onSelect={setSelected}
            onDelete={(k) => runCommand(`DEL ${k}`)}
            nowMs={now}
            filter={filter}
            onFilterChange={setFilter}
            loading={keysLoading}
          />
        </Panel>

        <div className="flex min-h-0 flex-col gap-3">
          <Panel title="ENTRY" tone={selected ? "focused" : "default"} scrollable>
            {selected == null ? (
              <EmptyState icon="▸" title="no key selected" hint="pick a key or GET one from the terminal" />
            ) : entry === null && entryMeta === null ? (
              <EmptyState icon="◻" title={`${selected} is gone`} hint="expired or deleted" />
            ) : (
              <div className="flex flex-col gap-1 p-2">
                <div className="flex flex-wrap items-center gap-2 text-[var(--text-micro)] text-[var(--color-text-muted)]">
                  <Badge tone="cyan">{selected}</Badge>
                  {entryMeta ? (
                    <>
                      <span>created {entryMeta.createdAt}</span>
                      <span>hits {entryMeta.hitCount}</span>
                      <span>{entryMeta.sizeBytes}B</span>
                      {entryMeta.expiresAt == null ? (
                        <Badge tone="green">∞ no expiry</Badge>
                      ) : entryMeta.expiresAt > now ? (
                        <Badge tone="amber">ttl {Math.ceil((entryMeta.expiresAt - now) / 1000)}s</Badge>
                      ) : (
                        <Badge tone="red">expired</Badge>
                      )}
                    </>
                  ) : null}
                </div>
                {entry !== null ? (
                  <JsonTree data={entry} rootKey={selected} defaultExpandDepth={3} />
                ) : (
                  <Spinner label="loading entry" />
                )}
              </div>
            )}
          </Panel>

          <Panel title="OP LOG" scrollable>
            <div className="flex flex-col p-1 font-mono text-[var(--text-terminal)]" aria-live="polite" aria-label="operation log">
              {log.length === 0 ? (
                <EmptyState icon="›" title="no operations yet" hint={'try: SET greeting {"hello":"world"} 60'} />
              ) : (
                log.map((e) => (
                  <div key={e.id} className="flex items-start gap-2 border-b border-[var(--color-border)] px-1 py-0.5">
                    <span aria-hidden="true" className={e.ok ? "text-[var(--color-phosphor)]" : "text-[var(--color-red)]"}>
                      {e.ok ? "✓" : "✗"}
                    </span>
                    <span className="shrink-0 text-[var(--color-cyan)]">{e.command}</span>
                    <span className={e.ok ? "text-[var(--color-text-muted)]" : "text-[var(--color-red)]"}>{e.summary}</span>
                  </div>
                ))
              )}
              <div ref={logEndRef} />
            </div>
          </Panel>
        </div>
      </div>

      <div className="sticky bottom-0" style={{ paddingBottom: "max(8px, env(safe-area-inset-bottom))" }}>
        <TerminalInput
          value={input}
          onChange={setInput}
          onSubmit={runCommand}
          history={history}
          busy={busy}
          errorShake={errorShake}
          autoFocus
        />
      </div>

    </div>
  );
}
