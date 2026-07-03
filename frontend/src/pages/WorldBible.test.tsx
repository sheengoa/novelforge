import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { WorldBible } from "./WorldBible";

describe("WorldBible", () => {
  beforeEach(() => {
    useSessionStore.setState({
      language: "zh",
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("loads and updates world bible rules on the independent page", async () => {
    const fetchMock = vi.fn().mockImplementation((url: string, init?: RequestInit) => {
      if (url.endsWith("/world-bible") && init?.method === "PUT") {
        const body = JSON.parse(String(init.body));
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              novel_id: "00000000-0000-0000-0000-000000000201",
              version: 2,
              ...body,
            }),
        });
      }

      if (url.endsWith("/world-bible")) {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              novel_id: "00000000-0000-0000-0000-000000000201",
              settings: [],
              rules: [],
              locations: [],
              timeline: [],
              version: 1,
            }),
        });
      }

      return Promise.resolve({ ok: false, status: 404, text: () => Promise.resolve("missing") });
    });
    vi.stubGlobal("fetch", fetchMock);

    render(<WorldBible />);

    expect(await screen.findByRole("heading", { name: "世界观" })).toBeTruthy();
    fireEvent.change(await screen.findByLabelText("规则描述"), {
      target: { value: "元婴渡劫必须在雷劫峰" },
    });
    fireEvent.click(screen.getByRole("button", { name: "新增世界规则" }));

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        "/api/novels/00000000-0000-0000-0000-000000000201/world-bible",
        expect.objectContaining({
          method: "PUT",
          body: JSON.stringify({
            settings: [],
            rules: [{ description: "元婴渡劫必须在雷劫峰", scope: "Hard", breakable: false }],
            locations: [],
            timeline: [],
          }),
        }),
      );
    });
    expect(await screen.findByText("元婴渡劫必须在雷劫峰")).toBeTruthy();
  });

  it("restores a deleted filtered world bible batch", async () => {
    const fetchMock = vi.fn().mockImplementation((url: string, init?: RequestInit) => {
      if (url.endsWith("/world-bible") && init?.method === "PUT") {
        const body = JSON.parse(String(init.body));
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              novel_id: "00000000-0000-0000-0000-000000000201",
              version: 2,
              ...body,
            }),
        });
      }

      if (url.endsWith("/world-bible")) {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              novel_id: "00000000-0000-0000-0000-000000000201",
              settings: [{ category: "artifact", name: "天机盘" }],
              rules: [],
              locations: [],
              timeline: [],
              version: 1,
            }),
        });
      }

      return Promise.resolve({ ok: false, status: 404, text: () => Promise.resolve("missing") });
    });
    vi.stubGlobal("fetch", fetchMock);

    render(<WorldBible />);

    fireEvent.change(await screen.findByLabelText("筛选世界观条目"), {
      target: { value: "天机" },
    });
    fireEvent.click(screen.getByRole("button", { name: "批量删除筛选条目" }));
    fireEvent.click(screen.getByRole("button", { name: "确认批量删除" }));
    await waitFor(() => expect(screen.queryByText("天机盘")).toBeNull());

    fireEvent.click(screen.getByRole("button", { name: "撤销批量删除" }));

    await waitFor(() => {
      expect(fetchMock).toHaveBeenLastCalledWith(
        "/api/novels/00000000-0000-0000-0000-000000000201/world-bible",
        expect.objectContaining({
          method: "PUT",
          body: JSON.stringify({
            settings: [{ category: "artifact", name: "天机盘" }],
            rules: [],
            locations: [],
            timeline: [],
          }),
        }),
      );
    });
    expect(await screen.findByText("天机盘")).toBeTruthy();
  });
});
