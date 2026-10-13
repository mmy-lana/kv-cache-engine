/** Stats Inspector — StatChip grid + rolling hit-ratio sparkline + poll
 * selector (specs/04 §1). */
import { useCallback, useEffect, useRef, useState } from "react";
import type { StatsDto } from "@kv-cache-engine/shared";
import { api, ApiClientError } from "../../lib/api";
import { StatChip } from "../../components/ui/StatChip";
import { Badge, Spinner } from "../../components/ui/Atoms";
import { Panel } from "../../components/ui/Panel";

type PollInterval = 0 | 1000 | 5000;

function fmtBytes(n: number): string {
  if (n >= 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)}MB`;
  if (n >= 1024) return `${(n / 1024).toFixed(1)}KB`;
  return `${n}B`;
}

function fmtUptime(secs: number): string {
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = secs % 60;
  return h > 0 ? `${h}h${m}m` : m > 0 ? `${m}m${s}s` : `${s}s`;
}

export function StatsInspector() {
  const [stats, setStats] = useState<StatsDto | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [poll, setPoll] = useState<PollInterval>(5000);
  const [loading, setLoading] = useState(true);
  const ratioWindow = useRef<number[]>([]);
  const prev = useRef<StatsDto | null>(null);

  const refresh = useCallback(async () => {
    try {
      const { data } = await api.stats();
      const last = prev.current;
      if (!last || last.hits !== data.hits || last.misses !== data.misses) {
        const reads = data.hits + data.misses;
        ratioWindow.current = [
          ...ratioWindow.current.slice(-19),
          reads === 0 ? 0 : data.hits / reads,
        ];
      }
      prev.current = data;
      setStats(data);
      setError(null);
    } catch (err) {
      setError(err instanceof ApiClientError ? `${err.code}: ${err.message}` : "backend unreachable");
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    refresh();
    if (poll === 0) return;
    const iv = setInterval(refresh, poll);
    return () => clearInterval(iv);
  }, [poll, refresh]);

  const trendOf = (get: (s: StatsDto) => number, cur: StatsDto | null) =>
    cur && prev.current ? get(cur) - get(prev.current) : null;

  return (
    <Panel
      title="STATS INSPECTOR"
      scrollable
      right={
        <div className="flex items-center gap-2">
          {loading && stats === null ? <Spinner /> : null}
          {([0, 1000, 5000] as PollInterval[]).map((ms) => (
            <button
              key={ms}
              type="button"
              onClick={() => setPoll(ms)}
              aria-pressed={poll === ms}
              aria-label={`poll ${ms === 0 ? "off" : `${ms / 1000} second`}`}
              className={`min-h-[36px] border px-2 font-mono text-[var(--text-micro)] ${
                poll === ms
                  ? "border-[var(--color-cyan)] text-[var(--color-cyan)]"
                  : "border-[var(--color-border)] text-[var(--color-text-muted)]"
              }`}
            >
              {ms === 0 ? "OFF" : `${ms / 1000}s`}
            </button>
          ))}
          <button
            type="button"
            onClick={refresh}
            aria-label="manual refresh"
            className="min-h-[36px] border border-[var(--color-border)] px-2 font-mono text-[var(--text-micro)] text-[var(--color-text)]"
          >
            ⟳
          </button>
        </div>
      }
    >
      {error ? (
        <div className="p-4 font-mono text-[var(--color-red)]">{error}</div>
      ) : !stats ? (
        <Spinner label="loading stats" />
      ) : (
        <div className="grid grid-cols-2 gap-2 p-2 min-[430px]:grid-cols-3 min-[768px]:grid-cols-4">
          <StatChip label="KEY COUNT" value={stats.key_count} unit="live" accent="cyan" trend={trendOf((s) => s.key_count, stats)} />
          <StatChip label="MEMORY" value={`~${fmtBytes(stats.bytes_used)}`} accent="phosphor" />
          <StatChip
            label="HIT RATIO"
            value={(stats.hit_ratio * 100).toFixed(1)}
            unit="%"
            accent="phosphor"
            sparkline={ratioWindow.current}
          />
          <StatChip label="SETS" value={stats.sets} accent="cyan" trend={trendOf((s) => s.sets, stats)} />
          <StatChip label="DELETES" value={stats.deletes} accent="amber" trend={trendOf((s) => s.deletes, stats)} />
          <div className="col-span-1 flex min-h-[44px] flex-col justify-between rounded-[var(--radius-terminal)] border border-[var(--color-border)] bg-[var(--color-surface)] p-2" style={{ borderLeft: "2px solid var(--color-red)" }}>
            <span className="text-[var(--text-micro)] uppercase tracking-widest text-[var(--color-text-muted)]">EVICTIONS</span>
            <span className="flex items-center gap-1">
              <Badge tone="amber">ttl {stats.evictions_ttl}</Badge>
              <Badge tone="red">lru {stats.evictions_lru}</Badge>
            </span>
          </div>
          <StatChip label="UPTIME" value={fmtUptime(stats.uptime_secs)} accent="cyan" />
          <StatChip label="HITS/MISS" value={`${stats.hits}/${stats.misses}`} accent="phosphor" />
        </div>
      )}
    </Panel>
  );
}
