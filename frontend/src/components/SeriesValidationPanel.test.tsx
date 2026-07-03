import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { SeriesValidationPanel } from "./SeriesValidationPanel";

describe("SeriesValidationPanel", () => {
  it("renders plotline risk, pacing, foreshadowing, and validation records", () => {
    render(
      <SeriesValidationPanel
        plotlines={[
          { name: "复仇主线", risk: 0.82, status: "active" },
        ]}
        pacing={[{ label: "卷末高潮", intensity: 0.9, anchored: true, chapterSlot: 12 }]}
        foreshadowing={[{ description: "残页伏笔", status: "Planted" }]}
        validations={[
          {
            severity: "Major",
            category: "BeatMissed",
            description: "未兑现觉醒 Beat",
          },
        ]}
      />,
    );

    expect(screen.getByText("复仇主线 风险")).toBeTruthy();
    expect(screen.getByText("82%")).toBeTruthy();
    expect(screen.getByText("卷末高潮")).toBeTruthy();
    expect(screen.getByText("90%")).toBeTruthy();
    expect(screen.getByText("锚定")).toBeTruthy();
    expect(screen.getByText("第 12 章")).toBeTruthy();
    expect(screen.getByText("残页伏笔")).toBeTruthy();
    expect(screen.getByText("BeatMissed")).toBeTruthy();
  });
});
