import { render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { PlotLines } from "./PlotLines";

describe("PlotLines", () => {
  beforeEach(() => {
    useSessionStore.setState({
      language: "zh",
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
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

    expect(screen.getByRole("heading", { name: "故事线" })).toBeTruthy();
    expect(await screen.findByText("Lost flame throne")).toBeTruthy();
    expect(screen.getByText("活跃")).toBeTruthy();
    expect(screen.getByText("主线，遗忘风险：低")).toBeTruthy();
    expect(screen.getByText("第 1 场")).toBeTruthy();
    expect(screen.getByText("内容必须记录在当前分析中")).toBeTruthy();
    expect(screen.getByText("承诺需要有可见的推进")).toBeTruthy();
    expect(screen.getByText("被阻断的场景会暂停后续情节")).toBeTruthy();
  });

  it("renders localized fallback errors when plot lines are unavailable", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new Error("offline")));

    render(<PlotLines />);

    expect((await screen.findByRole("alert")).textContent).toContain("故事线不可用：offline");
  });
});
