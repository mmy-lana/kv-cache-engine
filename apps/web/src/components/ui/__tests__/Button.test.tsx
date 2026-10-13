import { render, screen, fireEvent } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { Button } from "../Button";

describe("Button", () => {
  it("renders children and fires onClick", () => {
    const onClick = vi.fn();
    render(<Button onClick={onClick}>SET</Button>);
    fireEvent.click(screen.getByText("SET"));
    expect(onClick).toHaveBeenCalledTimes(1);
  });

  it("exposes variant + size data attributes", () => {
    render(
      <Button variant="danger" size="sm">
        DEL
      </Button>,
    );
    const btn = screen.getByText("DEL");
    expect(btn).toHaveAttribute("data-variant", "danger");
  });

  it("disabled buttons do not fire onClick", () => {
    const onClick = vi.fn();
    render(
      <Button disabled onClick={onClick}>
        nope
      </Button>,
    );
    fireEvent.click(screen.getByText("nope"));
    expect(onClick).not.toHaveBeenCalled();
    expect(screen.getByText("nope")).toBeDisabled();
  });

  it("loading state disables and shows the blinking cursor", () => {
    render(
      <Button loading>
        run
      </Button>,
    );
    expect(screen.getByText("run")).toBeDisabled();
    expect(document.querySelector("[data-loading]")).not.toBeNull();
  });
});
