import { render, screen, fireEvent, cleanup } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { TerminalInput } from "../TerminalInput";

function setup(overrides: Partial<Parameters<typeof TerminalInput>[0]> = {}) {
  const props = {
    value: "",
    onChange: vi.fn(),
    onSubmit: vi.fn(),
    history: [] as string[],
    ...overrides,
  };
  render(<TerminalInput {...props} />);
  return props;
}

const input = () => screen.getByLabelText("cache command");

describe("TerminalInput", () => {
  it("submits trimmed command on Enter, never empty", () => {
    const p = setup({ value: "  GET foo  " });
    fireEvent.keyDown(input(), { key: "Enter" });
    expect(p.onSubmit).toHaveBeenCalledWith("GET foo");

    cleanup();
    const p2 = setup({ value: "   " });
    fireEvent.keyDown(input(), { key: "Enter" });
    expect(p2.onSubmit).not.toHaveBeenCalled();
  });

  it("does not submit while busy", () => {
    const p = setup({ value: "GET foo", busy: true });
    fireEvent.keyDown(input(), { key: "Enter" });
    expect(p.onSubmit).not.toHaveBeenCalled();
  });

  it("cycles history with ↑/↓, preserving draft", () => {
    const p = setup({ value: "draft cmd", history: ["GET a", "SET b 1"] });
    fireEvent.keyDown(input(), { key: "ArrowUp" });
    expect(p.onChange).toHaveBeenLastCalledWith("SET b 1");
    fireEvent.keyDown(input(), { key: "ArrowUp" });
    expect(p.onChange).toHaveBeenLastCalledWith("GET a");
    fireEvent.keyDown(input(), { key: "ArrowDown" });
    expect(p.onChange).toHaveBeenLastCalledWith("SET b 1");
    fireEvent.keyDown(input(), { key: "ArrowDown" });
    expect(p.onChange).toHaveBeenLastCalledWith("draft cmd");
  });

  it("shows error shake styling and busy cursor", () => {
    setup({ value: "x", errorShake: true, busy: true });
    expect(document.querySelector("[data-error-shake]")).not.toBeNull();
    expect(screen.getByLabelText("running")).not.toBeNull();
  });
});
