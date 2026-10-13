/** TerminalInput — command bar with prompt char, history, autocomplete hints. */
import { KeyboardEvent, useEffect, useRef } from "react";

export type TerminalInputProps = {
  value: string;
  onChange: (v: string) => void;
  onSubmit: (command: string) => void;
  history: string[];
  prompt?: string;
  placeholder?: string;
  busy?: boolean;
  errorShake?: boolean;
  autoFocus?: boolean;
};

export function TerminalInput({
  value,
  onChange,
  onSubmit,
  history,
  prompt = "kv>",
  placeholder = "SET key <json> [ttl] | GET key | …",
  busy = false,
  errorShake = false,
  autoFocus = false,
}: TerminalInputProps) {
  const inputRef = useRef<HTMLInputElement>(null);
  const cursorRef = useRef<number>(history.length); // index one-past-last
  const draftRef = useRef<string>("");

  useEffect(() => {
    cursorRef.current = history.length;
  }, [history]);

  useEffect(() => {
    if (autoFocus) inputRef.current?.focus();
  }, [autoFocus]);

  const submit = () => {
    const cmd = value.trim();
    if (!cmd || busy) return;
    onSubmit(cmd);
  };

  const cycle = (dir: -1 | 1) => {
    if (history.length === 0) return;
    if (dir === -1) {
      if (cursorRef.current === history.length) draftRef.current = value;
      cursorRef.current = Math.max(0, cursorRef.current - 1);
      onChange(history[cursorRef.current]);
    } else {
      cursorRef.current = Math.min(history.length, cursorRef.current + 1);
      onChange(cursorRef.current === history.length ? draftRef.current : history[cursorRef.current]);
    }
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") {
      e.preventDefault();
      submit();
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      cycle(-1);
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      cycle(1);
    }
  };

  return (
    <form
      role="search"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
      data-error-shake={errorShake || undefined}
      className={`flex min-h-[44px] items-center gap-2 border bg-[var(--color-surface-raised)] px-2 ${
        errorShake ? "border-[var(--color-red)] glow-red" : "border-[var(--color-border)]"
      }`}
    >
      <label className="font-mono text-[var(--text-terminal)] text-[var(--color-phosphor)] glow-green" htmlFor="terminal-input">
        {prompt}
      </label>
      <input
        id="terminal-input"
        ref={inputRef}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={onKeyDown}
        placeholder={placeholder}
        autoFocus={autoFocus}
        spellCheck={false}
        autoComplete="off"
        aria-label="cache command"
        className="min-h-[44px] w-full flex-1 border-0 bg-transparent p-0 font-mono text-[var(--text-terminal)] text-[var(--color-text)] outline-none placeholder:text-[var(--color-text-muted)]"
      />
      {busy ? (
        <span aria-label="running" className="animate-[var(--animate-blink)] text-[var(--color-cyan)]">
          ▍
        </span>
      ) : null}
    </form>
  );
}
