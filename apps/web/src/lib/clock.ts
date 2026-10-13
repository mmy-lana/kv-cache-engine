/** Shared clock hook: one RAF-throttled `now` per app for TTL countdowns
 * (specs/02 interaction rules — no per-row timers). */
import { useEffect, useRef, useState } from "react";

let sharedNow = Date.now();
const listeners = new Set<(ms: number) => void>();
let raf = 0;
let ticking = false;

function tick() {
  if (ticking) return;
  ticking = true;
  raf = requestAnimationFrame(() => {
    ticking = false;
    sharedNow = Date.now();
    for (const l of listeners) l(sharedNow);
    if (listeners.size > 0) tick();
  });
}

export function nowMs(): number {
  return sharedNow;
}

/** Subscribe to the shared clock. Update frequency throttled to ~4 Hz. */
export function useNow(enabled = true): number {
  const [, force] = useState(0);
  const lastRef = useRef(0);
  useEffect(() => {
    if (!enabled) return;
    const l = (ms: number) => {
      if (ms - lastRef.current >= 250) {
        lastRef.current = ms;
        force((n) => n + 1);
      }
    };
    listeners.add(l);
    if (listeners.size === 1) tick();
    return () => {
      listeners.delete(l);
      if (listeners.size === 0 && raf) cancelAnimationFrame(raf);
    };
  }, [enabled]);
  return sharedNow;
}
