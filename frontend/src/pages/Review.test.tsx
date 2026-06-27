import { fireEvent, render, screen, waitFor } from "@testing-library/react";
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

  it("renders quality report explanations", async () => {
    const fetchMock = vi.fn((input: RequestInfo | URL) => {
      const url = String(input);

      if (url.includes("quality-report")) {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
                final_verdict: "blocked",
                fatal_count: 1,
                important_count: 0,
                suggestion_count: 0,
                human_confirmation_required: true,
                false_positive_state: "unreviewed",
                human_confirmation_state: "required",
                explanations: [
                {
                  severity: "fatal",
                  category: "hidden_knowledge",
                  evidence_quote: "hidden ember secret",
                  suggested_action: "Rewrite as suspicion.",
                },
              ],
            }),
        });
      }

      return Promise.resolve({
        ok: true,
        json: () => Promise.resolve({ final_verdict: "blocked", fatal_findings: 1 }),
      });
    });
    vi.stubGlobal("fetch", fetchMock);

    render(<Review />);

    expect(await screen.findByText("Quality report")).toBeTruthy();
    expect(screen.getByText("hidden_knowledge")).toBeTruthy();
    expect(screen.getByText("Rewrite as suspicion.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Confirm human review" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Mark false positive" })).toBeTruthy();
  });

  it("shows human confirmation for blocked quality report", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn((input: RequestInfo | URL) => {
        const url = String(input);

        if (url.includes("quality-report")) {
          return Promise.resolve({
            ok: true,
            json: () =>
              Promise.resolve({
                final_verdict: "blocked",
                fatal_count: 1,
                important_count: 0,
                suggestion_count: 0,
                human_confirmation_required: true,
                false_positive_state: "unreviewed",
                human_confirmation_state: "required",
                explanations: [],
              }),
          });
        }

        return Promise.resolve({
          ok: true,
          json: () => Promise.resolve({ final_verdict: "blocked", fatal_findings: 1 }),
        });
      }),
    );

    render(<Review />);

    expect(await screen.findByRole("button", { name: "Confirm human review" })).toBeTruthy();
  });

  it("posts false-positive confirmation and renders returned state", async () => {
    const fetchMock = vi.fn((input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);

      if (url.includes("quality-report/confirmation")) {
        expect(init?.method).toBe("POST");

        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              false_positive_state: "marked_false_positive",
              human_confirmation_state: "confirmed",
              message: "Finding marked as false positive after human review.",
            }),
        });
      }

      if (url.includes("quality-report")) {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              final_verdict: "blocked",
              fatal_count: 1,
              important_count: 0,
              suggestion_count: 0,
              human_confirmation_required: true,
              false_positive_state: "unreviewed",
              human_confirmation_state: "required",
              explanations: [],
            }),
        });
      }

      return Promise.resolve({
        ok: true,
        json: () => Promise.resolve({ final_verdict: "blocked", fatal_findings: 1 }),
      });
    });
    vi.stubGlobal("fetch", fetchMock);

    render(<Review />);

    fireEvent.click(await screen.findByRole("button", { name: "Mark false positive" }));

    await waitFor(() => {
      expect(screen.getByText("marked_false_positive")).toBeTruthy();
      expect(screen.getByText("confirmed")).toBeTruthy();
    });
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
