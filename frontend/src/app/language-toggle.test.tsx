import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { App } from "./App";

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
      language: "en",
    });
  });

  it("switches representative workbench copy between English and Chinese", async () => {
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

    expect(screen.getByRole("heading", { name: "NovelForge Workbench" })).toBeTruthy();
    expect(await screen.findByRole("button", { name: "New novel" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "中文" }));

    expect(screen.getByRole("heading", { name: "NovelForge 工作台" })).toBeTruthy();
    expect((await screen.findAllByRole("button", { name: "新建小说" })).length).toBeGreaterThan(0);

    fireEvent.click(screen.getAllByRole("button", { name: "新建小说" })[0]);

    expect(screen.getByRole("heading", { name: "新建小说" })).toBeTruthy();
    expect(screen.getByLabelText("标题")).toBeTruthy();
    expect(screen.getByLabelText("目标读者")).toBeTruthy();
    expect(screen.getByLabelText("长期承诺")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "English" }));

    await waitFor(() => {
      expect(screen.getByRole("heading", { name: "New novel" })).toBeTruthy();
    });
    expect(screen.getByLabelText("Title")).toBeTruthy();
  });
});
