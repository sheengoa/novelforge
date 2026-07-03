import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { App } from "./App";

vi.mock("../api/websocket", () => ({
  connectJobEvents: vi.fn(() => vi.fn()),
}));

describe("theme toggle", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    localStorage.clear();
    document.documentElement.removeAttribute("data-theme");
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

  it("toggles and persists the dark theme", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: true,
        json: () => Promise.resolve({ novels: [] }),
      }),
    );

    render(<App />);

    fireEvent.click(await screen.findByRole("button", { name: "切换主题" }));

    await waitFor(() => {
      expect(document.documentElement.dataset.theme).toBe("dark");
    });
    expect(localStorage.getItem("novelforge.session.v1")).toContain('"theme":"dark"');
  });
});
