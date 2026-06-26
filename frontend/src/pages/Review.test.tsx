import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Review } from "./Review";

describe("Review", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("renders mocked API verdict data", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: true,
        json: () => Promise.resolve({ final_verdict: "human_review", fatal_findings: 3 }),
      }),
    );

    render(<Review />);

    expect(screen.getByRole("heading", { name: "Review arbitration" })).toBeTruthy();
    expect(screen.getByText("Fatal finding evidence")).toBeTruthy();
    expect(screen.getByText("Primary required action")).toBeTruthy();
    expect(await screen.findByText("Final verdict: human review. Fatal findings: 3.")).toBeTruthy();
  });

  it("renders blocked fatal reviews as pause-level risk", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: true,
        json: () => Promise.resolve({ final_verdict: "blocked", fatal_findings: 1 }),
      }),
    );

    render(<Review />);

    expect(await screen.findByLabelText("Risk score 90")).toBeTruthy();
    expect(screen.getByText("Pause for human")).toBeTruthy();
    expect(screen.queryByLabelText("Risk score 30")).toBeNull();
  });

  it("renders an error state when the review request fails", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: false,
        status: 503,
        statusText: "Service Unavailable",
        text: () => Promise.resolve("review unavailable"),
      }),
    );

    render(<Review />);

    expect((await screen.findByRole("alert")).textContent).toContain("Review data unavailable");
    expect(screen.queryByLabelText("Risk score 0")).toBeNull();
    expect(screen.queryByText("Final verdict: pending. Fatal findings: 0.")).toBeNull();
  });
});
