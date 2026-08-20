import { describe, expect, it } from "vitest";

import fixture from "../../../crates/novelforge-core/fixtures/novel-workbench-v1.json";
import {
  NOVEL_WORKBENCH_CONTRACT_VERSION,
  parseWorkbenchSnapshot,
} from "./novelWorkbench";

describe("novel-workbench/v1 contract", () => {
  it("parses the shared Rust fixture", () => {
    const snapshot = parseWorkbenchSnapshot(fixture);
    expect(snapshot.contract_version).toBe(NOVEL_WORKBENCH_CONTRACT_VERSION);
    expect(snapshot.decision_cards[0]?.actions[0]?.action).toBe("confirm");
    expect(snapshot.job?.idempotency_key).toBe("write-novel-demo-1-chapter-1");
  });

  it("rejects an unknown version", () => {
    expect(() =>
      parseWorkbenchSnapshot({ ...fixture, contract_version: "novel-workbench/v99" }),
    ).toThrow("unsupported novel workbench contract");
  });

  it("rejects missing required state partitions", () => {
    const invalid = { ...fixture, messages: undefined };
    expect(() => parseWorkbenchSnapshot(invalid)).toThrow("invalid required fields");
  });

  it.each([
    ["message", { ...fixture, messages: [{ ...fixture.messages[0], created_at: "not-a-date" }] }],
    [
      "decision action",
      {
        ...fixture,
        decision_cards: [
          { ...fixture.decision_cards[0], actions: [{ ...fixture.decision_cards[0].actions[0], action: 1 }] },
        ],
      },
    ],
    ["job progress", { ...fixture, job: { ...fixture.job, progress: 101 } }],
    ["chapter number", { ...fixture, chapters: [{ ...fixture.chapters[0], number: 0 }] }],
    ["revision", { ...fixture, revision: { id: "revision-1", status: "pending", hunks: [{}] } }],
    ["intervention", { ...fixture, intervention: { id: "intervention-1", status: "pending" } }],
  ])("rejects an invalid nested %s", (_label, invalid) => {
    expect(() => parseWorkbenchSnapshot(invalid)).toThrow("invalid required fields");
  });
});
