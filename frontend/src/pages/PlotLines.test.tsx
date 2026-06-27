import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { PlotLines } from "./PlotLines";

describe("PlotLines", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("renders plot lines from the current read model", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: true,
        json: () =>
          Promise.resolve({
            novel: { title: "Ash Crown" },
            plotlines: [{ name: "Lost flame throne", status: "active" }],
            scenes: [
              {
                id: "scene-1",
                purpose: "Open the lost throne pressure.",
                status: "planned",
              },
            ],
            latest_verdict: null,
            latest_risk: null,
          }),
      }),
    );

    render(<PlotLines />);

    expect(await screen.findByText("Lost flame throne")).toBeTruthy();
    expect(screen.queryByText("Outer sect pressure")).toBeNull();
  });
});
