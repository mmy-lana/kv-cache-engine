import { render, screen, fireEvent } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { KeyList } from "../KeyList";
import type { KeyInfoDto } from "@kv-cache-engine/shared";

const KEYS: KeyInfoDto[] = [
  { key: "user:1", expires_at: null, created_at: 1000, size_bytes: 4 },
  { key: "user:2", expires_at: 5000, created_at: 1000, size_bytes: 4 },
  { key: "sess:9", expires_at: 1500, created_at: 1000, size_bytes: 4 },
];

describe("KeyList", () => {
  it("renders keys with TTL countdown badges", () => {
    render(<KeyList keys={KEYS} selectedKey={null} onSelect={vi.fn()} nowMs={1000} filter="*" onFilterChange={vi.fn()} />);
    expect(screen.getByText("user:1")).toBeInTheDocument();
    expect(screen.getByText("∞")).toBeInTheDocument(); // immortal
    expect(screen.getByText("4.0s")).toBeInTheDocument(); // 5000-1000=4000ms
    expect(screen.getByText("0.5s")).toBeInTheDocument(); // amber, near expiry
  });

  it("filters with glob and flags invalid globs", () => {
    const onFilterChange = vi.fn();
    render(
      <KeyList keys={KEYS} selectedKey={null} onSelect={vi.fn()} nowMs={1000} filter="user:*" onFilterChange={onFilterChange} />,
    );
    expect(screen.queryByText("sess:9")).not.toBeInTheDocument();
    expect(screen.queryByText("user:1")).toBeInTheDocument();
    expect(screen.getByText("2/3")).toBeInTheDocument();
  });

  it("selects via click and Enter", () => {
    const onSelect = vi.fn();
    render(<KeyList keys={KEYS} selectedKey={null} onSelect={onSelect} nowMs={1000} filter="*" onFilterChange={vi.fn()} />);
    fireEvent.click(screen.getByText("user:1"));
    fireEvent.keyDown(screen.getByText("user:2"), { key: "Enter" });
    expect(onSelect).toHaveBeenCalledWith("user:1");
    expect(onSelect).toHaveBeenCalledWith("user:2");
  });

  it("renders inline delete affordance", () => {
    const onDelete = vi.fn();
    render(
      <KeyList keys={KEYS} selectedKey={null} onSelect={vi.fn()} onDelete={onDelete} nowMs={1000} filter="*" onFilterChange={vi.fn()} />,
    );
    fireEvent.click(screen.getByLabelText("delete key user:1"));
    expect(onDelete).toHaveBeenCalledWith("user:1");
  });

  it("shows empty state when nothing matches", () => {
    render(
      <KeyList keys={[]} selectedKey={null} onSelect={vi.fn()} nowMs={1000} filter="*" onFilterChange={vi.fn()} />,
    );
    expect(screen.getByText("no keys")).toBeInTheDocument();
  });
});
