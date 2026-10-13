/** Terminal command parser: SET k v [ttl], GET k, DEL k, EXISTS k, TTL k,
 * KEYS [pattern], CAS k expected new, FLUSH (specs/03 §1). */
import type { CasRequest, JsonValue, SetRequest } from "@kv-cache-engine/shared";

export type ParsedCommand =
  | { kind: "set"; req: SetRequest; raw: JsonValue }
  | { kind: "get"; key: string }
  | { kind: "del"; key: string }
  | { kind: "exists"; key: string }
  | { kind: "ttl"; key: string }
  | { kind: "keys"; pattern: string }
  | { kind: "cas"; req: CasRequest }
  | { kind: "flush" };

export class CommandError extends Error {}

function parseJsonish(token: string): JsonValue {
  try {
    return JSON.parse(token) as JsonValue;
  } catch {
    return token; // bare words become strings, terminal-style
  }
}

/** Split on whitespace but keep quoted segments together. */
function tokenize(input: string): string[] {
  const out: string[] = [];
  const re = /"((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)'|(\S+)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(input))) {
    out.push(m[1] !== undefined ? JSON.parse(`"${m[1]}"`) : m[2] !== undefined ? m[2] : m[3]);
  }
  return out;
}

export function parseCommand(input: string): ParsedCommand {
  const tokens = tokenize(input.trim());
  if (tokens.length === 0) throw new CommandError("empty command");
  const cmd = tokens[0].toUpperCase();
  switch (cmd) {
    case "SET": {
      if (tokens.length < 3) throw new CommandError("usage: SET key <json> [ttl_secs]");
      const [_, key, raw, ttl] = tokens;
      if (ttl !== undefined) {
        const t = Number(ttl);
        if (!Number.isInteger(t) || t < 0 || t > 2_147_483_647)
          throw new CommandError(`ttl must be an integer 0..2^31-1, got "${ttl}"`);
        return { kind: "set", req: { key, value: parseJsonish(raw), ttl_secs: t }, raw: parseJsonish(raw) };
      }
      return { kind: "set", req: { key, value: parseJsonish(raw) }, raw: parseJsonish(raw) };
    }
    case "GET":
      if (tokens.length !== 2) throw new CommandError("usage: GET key");
      return { kind: "get", key: tokens[1] };
    case "DEL":
    case "DELETE":
      if (tokens.length !== 2) throw new CommandError("usage: DEL key");
      return { kind: "del", key: tokens[1] };
    case "EXISTS":
      if (tokens.length !== 2) throw new CommandError("usage: EXISTS key");
      return { kind: "exists", key: tokens[1] };
    case "TTL":
      if (tokens.length !== 2) throw new CommandError("usage: TTL key");
      return { kind: "ttl", key: tokens[1] };
    case "KEYS":
      return { kind: "keys", pattern: tokens[1] ?? "*" };
    case "CAS": {
      if (tokens.length !== 4) throw new CommandError("usage: CAS key <expected_json> <new_json>");
      return {
        kind: "cas",
        req: { key: tokens[1], expected: parseJsonish(tokens[2]), new_value: parseJsonish(tokens[3]) },
      };
    }
    case "FLUSH":
      return { kind: "flush" };
    default:
      throw new CommandError(
        `unknown command "${tokens[0]}" — try SET/GET/DEL/EXISTS/TTL/KEYS/CAS/FLUSH`,
      );
  }
}
