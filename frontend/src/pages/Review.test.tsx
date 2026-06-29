import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { Review } from "./Review";

describe("Review", () => {
  beforeEach(() => {
    useSessionStore.setState({
      language: "zh",
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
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
    expect(screen.getByText("致命问题证据")).toBeTruthy();
    expect(screen.getByText("必要操作")).toBeTruthy();
    expect(await screen.findByText("最终结论：通过，致命问题：0 项")).toBeTruthy();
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

    expect(await screen.findByLabelText("风险：90 分")).toBeTruthy();
    expect(screen.getByText("等待人工处理")).toBeTruthy();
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
    expect(screen.getByText("隐藏知识")).toBeTruthy();
    expect(screen.queryByText("hidden_knowledge")).toBeNull();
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

    expect((await screen.findByRole("alert")).textContent).toContain(
      "审稿数据不可用：review unavailable",
    );
    expect(screen.getByText("风险指标不可用")).toBeTruthy();
  });
});
