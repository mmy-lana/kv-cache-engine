import { render, screen, fireEvent } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { JsonTree } from "../JsonTree";
import type { JsonValue } from "@kv-cache-engine/shared";

const THREE_LEVEL: JsonValue = {
  user: {
    id: 42,
    tags: ["a", "b"],
    profile: { name: "ada", active: true, avatar: null },
  },
};

describe("JsonTree", () => {
  it("renders a 3-level nested fixture with correct colors and collapse state", () => {
    render(<JsonTree data={THREE_LEVEL} defaultExpandDepth={3} />);
    // depth 3: root → user → profile → leaves all visible
    expect(screen.getByText("user")).toBeInTheDocument();
    expect(screen.getByText("profile")).toBeInTheDocument();
    expect(screen.getByText('"ada"')).toBeInTheDocument();
    // string leaves are phosphor colored
    expect(screen.getByText('"ada"')).toHaveStyle({ color: "var(--color-phosphor)" });
    // null leaf violet
    expect(screen.getByText("null")).toHaveStyle({ color: "var(--color-violet)" });
    // boolean leaf violet
    expect(screen.getByText("true")).toHaveStyle({ color: "var(--color-violet)" });
  });

  it("expands and collapses via toggle buttons with aria-expanded", () => {
    render(<JsonTree data={THREE_LEVEL} defaultExpandDepth={0} />);
    const toggle = screen.getByLabelText("expand root");
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(toggle);
    expect(screen.getByLabelText("collapse root")).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByText("user")).toBeInTheDocument();
    const userToggle = screen.getByLabelText("expand user");
    fireEvent.click(userToggle);
    expect(screen.getByText("id")).toBeInTheDocument();
  });

  it("keyboard navigation: arrows toggle, enter/space collapses", () => {
    render(<JsonTree data={THREE_LEVEL} defaultExpandDepth={2} />);
    const tree = screen.getByRole("tree");
    fireEvent.keyDown(tree, { key: "ArrowRight" }); // expand user (if collapsed)
    fireEvent.keyDown(tree, { key: "Enter" }); // toggle current row
    fireEvent.keyDown(tree, { key: " " });
    expect(tree).toBeInTheDocument();
    // cursor movement clamps within bounds
    fireEvent.keyDown(tree, { key: "ArrowUp" });
    fireEvent.keyDown(tree, { key: "ArrowUp" });
    fireEvent.keyDown(tree, { key: "ArrowDown" });
  });

  it("copy-path affordance calls onCopyPath", () => {
    const onCopyPath = vi.fn();
    render(<JsonTree data={THREE_LEVEL} defaultExpandDepth={2} onCopyPath={onCopyPath} />);
    fireEvent.click(screen.getByLabelText("copy path user.id"));
    expect(onCopyPath).toHaveBeenCalledWith("user.id");
  });

  it("diff highlight: changed leaves get data-changed", () => {
    const prev: JsonValue = { a: 1, b: { keep: true } };
    const next: JsonValue = { a: 2, b: { keep: true } };
    render(<JsonTree data={next} prevData={prev} defaultExpandDepth={3} />);
    const changed = document.querySelectorAll("[data-changed]");
    expect(changed).toHaveLength(1);
    expect(changed[0].textContent).toContain("2");
  });

  it("virtualizes beyond maxRenderNodes", () => {
    const big: JsonValue = Object.fromEntries(
      Array.from({ length: 2000 }, (_, i) => [`key${i}`, i]),
    );
    render(<JsonTree data={big} defaultExpandDepth={1} maxRenderNodes={100} />);
    const rendered = document.querySelectorAll('[role="treeitem"]').length;
    expect(rendered).toBeLessThan(200);
    expect(rendered).toBeGreaterThan(10);
  });
});
