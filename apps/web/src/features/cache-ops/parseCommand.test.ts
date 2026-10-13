import { describe, expect, it } from "vitest";
import { CommandError, parseCommand } from "./parseCommand";

describe("parseCommand", () => {
  it("parses SET with json value and optional ttl", () => {
    const c = parseCommand('SET user:42 {"id":7} 60');
    expect(c).toEqual({
      kind: "set",
      req: { key: "user:42", value: { id: 7 }, ttl_secs: 60 },
      raw: { id: 7 },
    });
    expect(parseCommand("SET k bare-word").kind).toBe("set");
  });

  it("parses quoted strings as single tokens", () => {
    const c = parseCommand('SET k "hello world"');
    if (c.kind !== "set") throw new Error("expected set");
    expect(c.req.value).toBe("hello world");
  });

  it("parses GET/DEL/EXISTS/TTL/KEYS/CAS/FLUSH", () => {
    expect(parseCommand("GET k")).toEqual({ kind: "get", key: "k" });
    expect(parseCommand("DEL k")).toEqual({ kind: "del", key: "k" });
    expect(parseCommand("DELETE k")).toEqual({ kind: "del", key: "k" });
    expect(parseCommand("EXISTS k")).toEqual({ kind: "exists", key: "k" });
    expect(parseCommand("TTL k")).toEqual({ kind: "ttl", key: "k" });
    expect(parseCommand("KEYS user:*")).toEqual({ kind: "keys", pattern: "user:*" });
    expect(parseCommand("KEYS")).toEqual({ kind: "keys", pattern: "*" });
    expect(parseCommand("CAS k {\"a\":1} {\"a\":2}")).toEqual({
      kind: "cas",
      req: { key: "k", expected: { a: 1 }, new_value: { a: 2 } },
    });
    expect(parseCommand("FLUSH")).toEqual({ kind: "flush" });
    expect(parseCommand("flush")).toEqual({ kind: "flush" });
  });

  it("rejects malformed commands", () => {
    expect(() => parseCommand("")).toThrow(CommandError);
    expect(() => parseCommand("SET k")).toThrow(/usage/);
    expect(() => parseCommand("GET")).toThrow(/usage/);
    expect(() => parseCommand("CAS k 1")).toThrow(/usage/);
    expect(() => parseCommand("SET k v not-a-ttl")).toThrow(/ttl/);
    expect(() => parseCommand("NOPE")).toThrow(/unknown command/);
  });
});
