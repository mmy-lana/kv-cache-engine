/** JSON Tree Explorer — full-page key inspector with metadata header and
 * value diff highlight between refreshes (specs/04 §2). */
import { useCallback, useEffect, useState } from "react";
import type { EntryDto, KeyInfoDto, JsonValue } from "@kv-cache-engine/shared";
import { api, ApiClientError } from "../../lib/api";
import { useNow } from "../../lib/clock";
import { KeyList } from "../../components/ui/KeyList";
import { JsonTree } from "../../components/ui/JsonTree";
import { Panel } from "../../components/ui/Panel";
import { Badge, EmptyState } from "../../components/ui/Atoms";

export function JsonExplorer() {
  const [keys, setKeys] = useState<KeyInfoDto[]>([]);
  const [filter, setFilter] = useState("*");
  const [selected, setSelected] = useState<string | null>(null);
  const [entry, setEntry] = useState<EntryDto | null>(null);
  const [prevValue, setPrevValue] = useState<JsonValue | null>(null);
  const [gone, setGone] = useState(false);
  const [highlightPath, setHighlightPath] = useState<string | null>(null);
  const [copied, setCopied] = useState<string | null>(null);
  const now = useNow();

  useEffect(() => {
    let alive = true;
    api
      .keys("*")
      .then(({ data }) => {
        if (alive) setKeys(data.keys);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);

  const loadEntry = useCallback(async (key: string) => {
    try {
      const { data } = await api.get(key);
      setEntry((prev) => {
        if (prev) setPrevValue(prev.value);
        return data;
      });
      setGone(false);
    } catch (err) {
      if (err instanceof ApiClientError && err.code === "not_found") {
        setEntry(null);
        setPrevValue(null);
        setGone(true);
      }
    }
  }, []);

  useEffect(() => {
    if (selected) loadEntry(selected);
  }, [selected, loadEntry, now]);

  const copyPath = useCallback((path: string) => {
    navigator.clipboard?.writeText(path).catch(() => {});
    setCopied(path);
    setTimeout(() => setCopied(null), 1500);
  }, []);

  return (
    <div className="grid min-h-0 flex-1 grid-cols-1 gap-3 min-[768px]:grid-cols-[280px_1fr]">
      <Panel title="KEY INDEX" scrollable>
        <KeyList
          keys={keys}
          selectedKey={selected}
          onSelect={setSelected}
          nowMs={now}
          filter={filter}
          onFilterChange={setFilter}
        />
      </Panel>
      <Panel title="EXPLORER" tone={selected ? "focused" : "default"} scrollable>
        {selected == null ? (
          <EmptyState icon="▸" title="select a key" hint="pick one from the index" />
        ) : gone || !entry ? (
          <EmptyState
            icon="◻"
            title="key no longer exists"
            hint="expired or deleted — pick another key"
          />
        ) : (
          <div className="flex min-h-0 flex-col gap-2 p-2">
            <div className="flex flex-wrap items-center gap-2 font-mono text-[var(--text-micro)] text-[var(--color-text-muted)]">
              <Badge tone="cyan">{entry.key}</Badge>
              <span title={new Date(entry.created_at).toISOString()}>
                created {Math.max(0, Math.floor((now - entry.created_at) / 1000))}s ago
              </span>
              {entry.expires_at == null ? (
                <Badge tone="green">immortal</Badge>
              ) : entry.expires_at > now ? (
                <Badge tone="amber">expires in {Math.ceil((entry.expires_at - now) / 1000)}s</Badge>
              ) : (
                <Badge tone="red">expired</Badge>
              )}
              <span>hits {entry.hit_count}</span>
              <span>{entry.size_bytes}B</span>
              <input
                value={highlightPath ?? ""}
                onChange={(e) => setHighlightPath(e.target.value || null)}
                placeholder="filter paths (e.g. user.tags)"
                aria-label="path filter"
                spellCheck={false}
                className="min-h-[36px] w-48 border border-[var(--color-border)] bg-[var(--color-surface-raised)] px-2 text-[var(--text-terminal)] text-[var(--color-text)] outline-none"
              />
              {copied ? <Badge tone="green">copied {copied}</Badge> : null}
            </div>
            <JsonTree
              data={entry.value}
              rootKey={entry.key}
              defaultExpandDepth={3}
              prevData={prevValue}
              highlightPath={highlightPath}
              onCopyPath={copyPath}
            />
          </div>
        )}
      </Panel>
    </div>
  );
}
