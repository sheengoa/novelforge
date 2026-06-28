import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, vi } from "vitest";

import { Dashboard } from "./Dashboard";

describe("Dashboard", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders persisted workbench smoke content", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: true,
        json: () =>
          Promise.resolve({
            novel: { title: "Ember Ascendant" },
            plotlines: [{ name: "Hidden ember path" }],
            scenes: [
              { id: "scene-1", purpose: "Open pressure", status: "drafted" },
              { id: "scene-2", purpose: "Leak blocker", status: "audited" },
              { id: "scene-3", purpose: "Private hook", status: "planned" },
            ],
            latest_verdict: {
              final_verdict: "blocked",
              accepted_findings: [
                {
                  severity: "fatal",
                  category: "secret_leak",
                  suggested_action: "Keep the hidden ember secret private.",
                  evidence: [{ scene_id: "scene-2", quote: "The elder announces the secret." }],
                },
              ],
              required_actions: ["Keep the hidden ember secret private."],
            },
            latest_risk: { score: 90, action: "pause_for_human" },
          }),
      }),
    );

    render(<Dashboard />);

    expect(
      screen.getByRole("heading", { name: "NovelForge Workbench" }),
    ).toBeTruthy();
    expect(screen.getByRole("button", { name: "Continue writing" })).toBeTruthy();
    expect(screen.getByText("Risk")).toBeTruthy();
    expect(await screen.findByText("90")).toBeTruthy();
    expect(screen.getByText("Hidden ember path")).toBeTruthy();
  });

  it("does not render demo blocker evidence when the read model is unavailable", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new Error("offline")));

    render(<Dashboard />);

    expect((await screen.findAllByText("Projection unavailable")).length).toBeGreaterThan(0);
    await waitFor(() => {
      expect(screen.queryByText("Character knowledge leak")).toBeNull();
      expect(screen.queryByText(/Mei speaks about the sealed ember vein/)).toBeNull();
    });
  });

  it("retries loading the read model after the backend is unavailable", async () => {
    const fetchMock = vi
      .fn()
      .mockRejectedValueOnce(new Error("offline"))
      .mockResolvedValueOnce({
        ok: true,
        json: () =>
          Promise.resolve({
            novel: { title: "Recovered Crown" },
            plotlines: [{ name: "Recovered plot" }],
            scenes: [{ id: "scene-1", purpose: "Recovered scene", status: "planned" }],
            latest_verdict: null,
            latest_risk: { score: 10, action: null },
          }),
      });
    vi.stubGlobal("fetch", fetchMock);

    render(<Dashboard />);

    expect(await screen.findByRole("button", { name: "Retry" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));

    expect(await screen.findByText("Recovered plot")).toBeTruthy();
  });
});
