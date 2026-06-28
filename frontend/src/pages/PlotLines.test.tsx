import { render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { PlotLines } from "./PlotLines";

describe("PlotLines", () => {
  beforeEach(() => {
    useSessionStore.setState({ language: "zh" });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("renders plot lines from the current read model in default Chinese", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: true,
        json: () =>
          Promise.resolve({
            novel: { title: "Ash Crown" },
            plotlines: [
              {
                name: "Lost flame throne",
                kind: "main_arc",
                status: "active",
                reader_forget_risk: "low",
              },
            ],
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

    expect(screen.getByRole("heading", { name: "情节线" })).toBeTruthy();
    expect(await screen.findByText("Lost flame throne")).toBeTruthy();
    expect(screen.getByText("活跃")).toBeTruthy();
    expect(screen.getByText("主线，遗忘风险 低。")).toBeTruthy();
    expect(screen.getByText("第 1 场")).toBeTruthy();
    expect(screen.getByText("事实必须存在于投影中")).toBeTruthy();
    expect(screen.getByText("承诺需要可见推进")).toBeTruthy();
    expect(screen.getByText("被阻断场景会停止后续情节")).toBeTruthy();
    expect(screen.queryByText("Facts must exist in projection")).toBeNull();
    expect(screen.queryByText("Outer sect pressure")).toBeNull();
  });

  it("renders localized fallback errors when plot lines are unavailable", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new Error("offline")));

    render(<PlotLines />);

    expect((await screen.findByRole("alert")).textContent).toContain("情节线不可用");
  });
});
