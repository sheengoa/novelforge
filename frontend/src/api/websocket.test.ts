import { describe, expect, it } from "vitest";

import { parseJobEvent } from "./websocket";

describe("parseJobEvent", () => {
  it("parses backend job step events without a status field", () => {
    expect(parseJobEvent(JSON.stringify({ kind: "job_step_changed", step: "mock_chapter_started" }))).toEqual({
      kind: "job_step_changed",
      step: "mock_chapter_started",
    });
  });

  it("parses backend risk score events", () => {
    expect(
      parseJobEvent(JSON.stringify({ kind: "risk_score_changed", score: 72, action: "pause" })),
    ).toEqual({
      kind: "risk_score_changed",
      score: 72,
      action: "pause",
    });
  });

  it("ignores malformed and unknown messages", () => {
    expect(parseJobEvent("not json")).toBeNull();
    expect(parseJobEvent(JSON.stringify({ kind: "job_step_changed" }))).toBeNull();
    expect(parseJobEvent(JSON.stringify({ kind: "unknown", score: 1 }))).toBeNull();
  });
});
