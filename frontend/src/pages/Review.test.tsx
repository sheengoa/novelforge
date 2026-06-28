import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { Review } from "./Review";

describe("Review", () => {
  beforeEach(() => {
    useSessionStore.setState({ language: "zh" });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("renders mocked API verdict data in default Chinese", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: true,
        json: () => Promise.resolve({ final_verdict: "pass", fatal_findings: 0 }),
      }),
    );

    render(<Review />);

    expect(screen.getByRole("heading", { name: "审稿仲裁" })).toBeTruthy();
    expect(screen.getByText("正在加载风险指标")).toBeTruthy();
    expect(screen.getByText("致命发现证据")).toBeTruthy();
    expect(screen.getByText("首要必需操作")).toBeTruthy();
    expect(await screen.findByText("最终结论：通过。致命发现：0。")).toBeTruthy();
    expect(screen.queryByText("Final verdict: pass. Fatal findings: 0.")).toBeNull();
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

    expect(await screen.findByLabelText("风险分数 90")).toBeTruthy();
    expect(screen.getByText("暂停等待人工")).toBeTruthy();
    expect(screen.queryByLabelText("Risk score 90")).toBeNull();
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

    expect(await screen.findByText("质量报告")).toBeTruthy();
    expect(screen.getAllByText("已阻断").length).toBeGreaterThan(0);
    expect(screen.getByText("hidden_knowledge")).toBeTruthy();
    expect(screen.getByText("Rewrite as suspicion.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "确认人工复核" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "标记为误报" })).toBeTruthy();
    expect(screen.getByText("误报")).toBeTruthy();
    expect(screen.getByText("人工确认")).toBeTruthy();
    expect(screen.getByText("未审核")).toBeTruthy();
    expect(screen.getByText("必需")).toBeTruthy();
    expect(screen.getByText("致命")).toBeTruthy();
    expect(screen.getByText("重要")).toBeTruthy();
    expect(screen.getByText("建议")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Confirm human review" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Mark false positive" })).toBeNull();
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

    expect(await screen.findByRole("button", { name: "确认人工复核" })).toBeTruthy();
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

    fireEvent.click(await screen.findByRole("button", { name: "标记为误报" }));

    await waitFor(() => {
      expect(screen.getByText("已标记误报")).toBeTruthy();
      expect(screen.getByText("已确认")).toBeTruthy();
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

    expect((await screen.findByRole("alert")).textContent).toContain("审稿数据不可用");
    expect(screen.getByText("风险指标不可用")).toBeTruthy();
    expect(screen.queryByLabelText("Risk score 0")).toBeNull();
    expect(screen.queryByText("Final verdict: pending. Fatal findings: 0.")).toBeNull();
  });
});
