import { render, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import axe from "axe-core";
import { describe, expect, it } from "vitest";
import App from "../App";

function providers(route: string) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[route]}>
        <App />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("routing shell", () => {
  it("renders console at /, 404 elsewhere, persistent header everywhere", async () => {
    const { unmount } = providers("/");
    await waitFor(() => expect(document.querySelector("nav")).not.toBeNull());
    expect(document.querySelector("nav")?.textContent).toContain("CONSOLE");
    unmount();

    const p404 = providers("/nope");
    await waitFor(() => expect(document.body.textContent).toContain("route not found"));
    p404.unmount();
  });

  it("axe: no critical violations on any route (backend-down state)", async () => {
    for (const route of ["/", "/explore", "/stats", "/snapshots", "/nope"]) {
      const { unmount, container } = providers(route);
      // let effects settle
      await waitFor(() => expect(container.querySelector("nav")).not.toBeNull());
      const results = await axe.run(container, {
        resultTypes: ["violations"],
      });
      const critical = (results.violations as { impact: string | null; id: string }[]).filter((v) => v.impact === "critical");
      expect(critical, `${route}: ${JSON.stringify(critical.map((v: { id: string }) => v.id))}`).toEqual([]);
      unmount();
    }
  });
});
