import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { App } from "./App";

const representativeOldEnglishCopy = [
  "Provider status",
  "Automation mode",
  "Operation log",
  "Scene one",
  "Chapter 7",
  "Final verdict:",
  "Confirm human review",
  "Facts must exist in projection",
];

function expectNoRepresentativeOldEnglishCopy() {
  for (const copy of representativeOldEnglishCopy) {
    expect(screen.queryByText(copy, { exact: false })).toBeNull();
  }
}

vi.mock("../api/websocket", () => ({
  connectJobEvents: vi.fn(() => vi.fn()),
}));

describe("language toggle", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    localStorage.clear();
    useSessionStore.setState({
      currentPage: "dashboard",
      currentNovelId: null,
      currentNovelName: "Ember Ascendant",
      currentTaskId: null,
      websocketStatus: "idle",
      currentJobStep: null,
      riskScore: 0,
      riskAction: null,
      language: "zh",
      theme: "light",
    });
  });

  it("switches representative workbench copy between Chinese and English", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockImplementation((url: string) => {
        if (url === "/api/novels") {
          return Promise.resolve({
            ok: true,
            json: () => Promise.resolve({ novels: [] }),
          });
        }

        return Promise.resolve({
          ok: false,
          status: 503,
          statusText: "Service Unavailable",
          text: () => Promise.resolve("offline"),
        });
      }),
    );

    render(<App />);

    // PERF-11：页面经 React.lazy 挂载，首帧是 Suspense 占位，需等待 chunk 解析。
    await screen.findByRole("heading", { name: "NovelForge 工作台" });
    expect((await screen.findAllByRole("button", { name: "新建小说" })).length).toBeGreaterThan(0);
    expectNoRepresentativeOldEnglishCopy();

    fireEvent.click(screen.getAllByRole("button", { name: "新建小说" })[0]);

    expect(screen.getByRole("heading", { name: "新建小说" })).toBeTruthy();
    expect(screen.getByLabelText("标题")).toBeTruthy();
    expect(screen.getByLabelText("目标读者")).toBeTruthy();
    expect(screen.getByLabelText("长期承诺")).toBeTruthy();
    expectNoRepresentativeOldEnglishCopy();

    fireEvent.click(screen.getAllByRole("link", { name: "小说" })[0]);
    await screen.findByRole("heading", { name: "编辑器" });
    expect(screen.getByText("请先创建或选择一部小说，再打开工作台。")).toBeTruthy();
    expect(screen.queryByText("第七章：债炉")).toBeNull();
    expectNoRepresentativeOldEnglishCopy();

    fireEvent.click(screen.getAllByRole("link", { name: "设置" })[0]);
    await waitFor(() => {
      expect(screen.getByRole("heading", { name: "设置" })).toBeTruthy();
    });
    expect(screen.getByText("服务状态")).toBeTruthy();
    expect(screen.getByText("自动化模式")).toBeTruthy();
    expect(screen.getByText("操作日志")).toBeTruthy();
    expectNoRepresentativeOldEnglishCopy();

    fireEvent.click(screen.getByRole("button", { name: "English" }));

    await waitFor(() => {
      expect(screen.getByRole("heading", { name: "New novel" })).toBeTruthy();
    });
    expect(screen.getByLabelText("Title")).toBeTruthy();
    expect(screen.getByLabelText("Target reader")).toBeTruthy();
    expect(screen.getByLabelText("Long-term promise")).toBeTruthy();
  });
});
