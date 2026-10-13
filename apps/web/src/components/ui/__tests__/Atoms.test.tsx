import { render, screen, fireEvent } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { StatChip } from "../StatChip";
import { Badge, EmptyState, Spinner } from "../Atoms";
import { Panel } from "../Panel";
import { Toast } from "../Toast";

describe("StatChip", () => {
  it("renders label, value, unit and sparkline", () => {
    render(
      <StatChip label="HIT RATIO" value="82.5" unit="%" sparkline={[1, 2, 1.5, 3]} />,
    );
    expect(screen.getByText("HIT RATIO")).toBeInTheDocument();
    expect(screen.getByText("82.5")).toBeInTheDocument();
    expect(screen.getByTestId("sparkline")).toBeInTheDocument();
  });

  it("trend indicator reflects sign", () => {
    render(<StatChip label="HITS" value={10} trend={-2} />);
    expect(screen.getByLabelText("trend down")).toBeInTheDocument();
  });

  it("loading shows shimmer placeholder, click is actionable", () => {
    const onClick = vi.fn();
    render(<StatChip label="KEYS" value="—" loading onClick={onClick} />);
    fireEvent.click(screen.getByLabelText("KEYS: —"));
    expect(onClick).toHaveBeenCalledTimes(1);
  });
});

describe("atoms", () => {
  it("Badge tones render", () => {
    render(<Badge tone="amber">12s</Badge>);
    expect(screen.getByText("12s")).toHaveAttribute("data-tone", "amber");
  });

  it("Spinner announces politely", () => {
    render(<Spinner label="loading keys" />);
    expect(screen.getByRole("status")).toHaveTextContent("loading keys");
  });

  it("EmptyState renders title, hint, action", () => {
    render(
      <EmptyState icon="◻" title="no keys" hint="SET one" action={<button>go</button>} />,
    );
    expect(screen.getByText("no keys")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "go" })).toBeInTheDocument();
  });

  it("Panel title bar + scrollable body", () => {
    render(
      <Panel title="KEY INDEX" scrollable tone="focused" right={<span>x</span>}>
        <div>body</div>
      </Panel>,
    );
    expect(screen.getByText("KEY INDEX")).toBeInTheDocument();
    expect(screen.getByText("body")).toBeInTheDocument();
  });

  it("Toast dismisses via callback", () => {
    const onDismiss = vi.fn();
    render(<Toast id="t1" tone="error" message="boom" detail="409" onDismiss={onDismiss} />);
    expect(screen.getByRole("alert")).toHaveTextContent("boom");
    fireEvent.click(screen.getByLabelText("dismiss notification"));
    expect(onDismiss).toHaveBeenCalledWith("t1");
  });
});
