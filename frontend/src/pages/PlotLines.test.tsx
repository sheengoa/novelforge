import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { PlotLines } from "./PlotLines";

describe("PlotLines", () => {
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

  it("renders plot lines from the current read model in default Chinese", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: true,
        json: () =>
          Promise.resolve({
            novel: { title: "Ash Crown" },
            plotlines: [
              {
                name: "Lost flame throne",
                kind: "main_arc",
                status: "active",
                reader_forget_risk: "low",
              },
            ],
            scenes: [
              {
                id: "scene-1",
                purpose: "Open the lost throne pressure.",
                status: "planned",
              },
            ],
            latest_verdict: null,
            latest_risk: null,
          }),
      }),
    );

    render(<PlotLines />);

    expect(screen.getByRole("heading", { name: "故事线" })).toBeTruthy();
    expect(await screen.findByText("Lost flame throne")).toBeTruthy();
    expect(screen.getByText("活跃")).toBeTruthy();
    expect(screen.getByText("主线，遗忘风险：低")).toBeTruthy();
    expect(screen.getByText("第 1 场")).toBeTruthy();
    expect(screen.getByText("内容必须记录在当前分析中")).toBeTruthy();
    expect(screen.getByText("承诺需要有可见的推进")).toBeTruthy();
    expect(screen.getByText("被阻断的场景会暂停后续情节")).toBeTruthy();
  });

  it("renders localized fallback errors when plot lines are unavailable", async () => {
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new Error("offline")));

    render(<PlotLines />);

    expect((await screen.findByRole("alert")).textContent).toContain("故事线不可用：offline");
  });

  it("adds a world rule through the planning panel", async () => {
    const fetchMock = vi.fn().mockImplementation((url: string, init?: RequestInit) => {
      if (url.endsWith("/read-model/current")) {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              novel: { title: "Ash Crown" },
              plotlines: [],
              scenes: [],
              latest_verdict: null,
              latest_risk: null,
            }),
        });
      }

      if (url.endsWith("/outline")) {
        return Promise.resolve({ ok: false, status: 404, text: () => Promise.resolve("missing") });
      }

      if (url.endsWith("/characters")) {
        return Promise.resolve({
          ok: true,
          json: () => Promise.resolve({ characters: [] }),
        });
      }

      if (url.endsWith("/world-bible") && init?.method === "PUT") {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              novel_id: "00000000-0000-0000-0000-000000000201",
              settings: [],
              rules: [{ description: "元婴渡劫必须在雷劫峰", scope: "Hard", breakable: true }],
              locations: [],
              timeline: [],
              version: 2,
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

    render(<PlotLines />);

    fireEvent.change(await screen.findByLabelText("规则描述"), {
      target: { value: "元婴渡劫必须在雷劫峰" },
    });
    fireEvent.click(screen.getByLabelText("可打破"));
    fireEvent.click(screen.getByRole("button", { name: "新增世界规则" }));

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        "/api/novels/00000000-0000-0000-0000-000000000201/world-bible",
        expect.objectContaining({
          method: "PUT",
          body: JSON.stringify({
            settings: [],
            rules: [{ description: "元婴渡劫必须在雷劫峰", scope: "Hard", breakable: true }],
            locations: [],
            timeline: [],
          }),
        }),
      );
    });
    expect(await screen.findByText("元婴渡劫必须在雷劫峰")).toBeTruthy();
  });

  it("renders master outline branches loaded from the planning API", async () => {
    const fetchMock = vi.fn().mockImplementation((url: string) => {
      if (url.endsWith("/read-model/current")) {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              novel: { title: "Ash Crown" },
              plotlines: [],
              scenes: [],
              latest_verdict: null,
              latest_risk: null,
            }),
        });
      }

      if (url.endsWith("/outline/branches")) {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              branches: [
                {
                  id: "branch-1",
                  parent_outline_id: "outline-1",
                  label: "主角黑化线",
                  status: "Active",
                  parent_label: "九霄之巅",
                  diff_summary: "九霄之巅 → 九霄之巅：黑化线；首个 Arc：黑化复仇",
                  conflict_count: 2,
                  diff_items: [
                    {
                      kind: "outline_title",
                      label: "总纲标题",
                      before: "九霄之巅",
                      after: "九霄之巅：黑化线",
                    },
                  ],
                  created_at: "2026-07-01T00:01:00Z",
                },
              ],
            }),
        });
      }

      if (url.endsWith("/outline/snapshots")) {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              snapshots: [
                {
                  id: "snapshot-1",
                  outline_id: "outline-1",
                  snapshot_type: "manual",
                  created_at: "2026-07-01T00:03:00Z",
                },
              ],
            }),
        });
      }

      if (url.endsWith("/outline/snapshots/snapshot-1/restore")) {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              outline_id: "outline-2",
              novel_id: "00000000-0000-0000-0000-000000000201",
              title: "恢复后的总纲",
              premise: "恢复后的方向",
              ending_anchor: "恢复后的结局",
              version: 1,
              arcs: [],
            }),
        });
      }

      if (url.endsWith("/outline")) {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              outline_id: "outline-1",
              novel_id: "00000000-0000-0000-0000-000000000201",
              title: "九霄之巅",
              premise: "废柴少年踏上巅峰",
              ending_anchor: "主角站在九霄之巅",
              version: 1,
              arcs: [],
            }),
        });
      }

      if (url.endsWith("/characters")) {
        return Promise.resolve({
          ok: true,
          json: () => Promise.resolve({ characters: [] }),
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

    render(<PlotLines />);

    expect(await screen.findByRole("button", { name: "查看分支 主角黑化线" })).toBeTruthy();
    expect(screen.getByText("来源：九霄之巅")).toBeTruthy();
    expect(screen.getByText("九霄之巅 → 九霄之巅：黑化线；首个 Arc：黑化复仇")).toBeTruthy();
    expect(screen.getByText("总纲标题")).toBeTruthy();
    expect(screen.getByText("冲突：2 处")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "打开分支详情页 主角黑化线" }));
    expect(useSessionStore.getState().currentPage).toBe("master-outline-branch-detail");
    expect(useSessionStore.getState().masterOutlineBranchDetailContext?.label).toBe("主角黑化线");
    useSessionStore.setState({
      currentPage: "plot-lines",
      masterOutlineBranchDetailContext: null,
    });
    expect(await screen.findByText("manual")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "恢复快照 manual" }));
    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        "/api/novels/00000000-0000-0000-0000-000000000201/outline/snapshots/snapshot-1/restore",
        expect.objectContaining({ method: "POST" }),
      );
    });
    expect(fetchMock).toHaveBeenCalledWith(
      "/api/novels/00000000-0000-0000-0000-000000000201/outline/branches",
      expect.anything(),
    );
  });

  it("keeps reordered outline beats visible in the planning page", async () => {
    const fetchMock = vi.fn().mockImplementation((url: string, init?: RequestInit) => {
        if (url.endsWith("/outline") && init?.method === "PUT") {
          const body = JSON.parse(String(init.body));
          return Promise.resolve({
            ok: true,
            json: () =>
              Promise.resolve({
                outline_id: "outline-2",
                novel_id: "00000000-0000-0000-0000-000000000201",
                version: 2,
                ...body,
              }),
          });
        }

        if (url.endsWith("/read-model/current")) {
          return Promise.resolve({
            ok: true,
            json: () =>
              Promise.resolve({
                novel: { title: "Ash Crown" },
                plotlines: [],
                scenes: [],
                latest_verdict: null,
                latest_risk: null,
              }),
          });
        }

        if (url.endsWith("/outline")) {
          return Promise.resolve({
            ok: true,
            json: () =>
              Promise.resolve({
                outline_id: "outline-1",
                novel_id: "00000000-0000-0000-0000-000000000201",
                title: "九霄之巅",
                premise: "废柴少年踏上巅峰",
                ending_anchor: "主角站在九霄之巅",
                version: 1,
                arcs: [
                  {
                    index: 1,
                    title: "深渊觉醒",
                    summary: "废柴现世到传承觉醒",
                    chapter_range_start: 1,
                    chapter_range_end: 15,
                    status: "Draft",
                    beats: [
                      {
                        beat_type: "Setup",
                        chapter_slot: 1,
                        anchored: true,
                        intensity: 0.3,
                        summary: "废柴现世",
                        constraints: [],
                        foreshadowing: [],
                        character_refs: [],
                        plotlines: [],
                        dependencies: [],
                        sort_order: 0,
                      },
                      {
                        beat_type: "Choice",
                        chapter_slot: 2,
                        anchored: true,
                        intensity: 0.5,
                        summary: "选择黑化支线",
                        constraints: [],
                        foreshadowing: [],
                        character_refs: [],
                        plotlines: [],
                        dependencies: [],
                        sort_order: 1,
                      },
                    ],
                  },
                ],
              }),
          });
        }

        if (url.endsWith("/characters")) {
          return Promise.resolve({
            ok: true,
            json: () => Promise.resolve({ characters: [] }),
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

    render(<PlotLines />);

    const firstBeat = await screen.findByLabelText("拖动 Beat 废柴现世");
    fireEvent.dragStart(firstBeat);
    fireEvent.drop(screen.getByLabelText("放置到 Beat 选择黑化支线"));

    const beatTexts = screen
      .getAllByLabelText(/放置到 Beat/)
      .map((item) => item.textContent ?? "");

    expect(beatTexts[0]).toContain("选择黑化支线");
    expect(beatTexts[1]).toContain("废柴现世");
    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        "/api/novels/00000000-0000-0000-0000-000000000201/outline",
        expect.objectContaining({
          method: "PUT",
          body: expect.stringContaining('"summary":"选择黑化支线"'),
        }),
      );
    });
  });

  it("adds world settings, locations, and timeline entries through the planning panel", async () => {
    const fetchMock = vi.fn().mockImplementation((url: string, init?: RequestInit) => {
      if (url.endsWith("/read-model/current")) {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              novel: { title: "Ash Crown" },
              plotlines: [],
              scenes: [],
              latest_verdict: null,
              latest_risk: null,
            }),
        });
      }

      if (url.endsWith("/outline")) {
        return Promise.resolve({ ok: false, status: 404, text: () => Promise.resolve("missing") });
      }

      if (url.endsWith("/characters")) {
        return Promise.resolve({
          ok: true,
          json: () => Promise.resolve({ characters: [] }),
        });
      }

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

    render(<PlotLines />);

    fireEvent.change(await screen.findByLabelText("设定名称"), {
      target: { value: "修仙体系" },
    });
    fireEvent.change(screen.getByLabelText("设定类别"), {
      target: { value: "power" },
    });
    fireEvent.change(screen.getByLabelText("设定描述"), {
      target: { value: "炼气到化神的进阶框架" },
    });
    fireEvent.click(screen.getByRole("button", { name: "新增设定" }));

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        "/api/novels/00000000-0000-0000-0000-000000000201/world-bible",
        expect.objectContaining({
          method: "PUT",
          body: JSON.stringify({
            settings: [{ name: "修仙体系", category: "power", description: "炼气到化神的进阶框架" }],
            rules: [],
            locations: [],
            timeline: [],
          }),
        }),
      );
    });

    fireEvent.change(screen.getByLabelText("地点名称"), {
      target: { value: "雷劫峰" },
    });
    fireEvent.change(screen.getByLabelText("地点类型"), {
      target: { value: "sacred_site" },
    });
    fireEvent.change(screen.getByLabelText("地点描述"), {
      target: { value: "元婴渡劫之地" },
    });
    fireEvent.change(screen.getByLabelText("上级地点"), {
      target: { value: "九霄大陆" },
    });
    fireEvent.click(screen.getByRole("button", { name: "新增地点/势力" }));

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        "/api/novels/00000000-0000-0000-0000-000000000201/world-bible",
        expect.objectContaining({
          method: "PUT",
          body: JSON.stringify({
            settings: [{ name: "修仙体系", category: "power", description: "炼气到化神的进阶框架" }],
            rules: [],
            locations: [
              {
                name: "雷劫峰",
                location_type: "sacred_site",
                description: "元婴渡劫之地",
                parent_id: "九霄大陆",
              },
            ],
            timeline: [],
          }),
        }),
      );
    });

    fireEvent.change(screen.getByLabelText("历史事件"), {
      target: { value: "上古仙魔大战" },
    });
    fireEvent.change(screen.getByLabelText("时代"), {
      target: { value: "太古纪元" },
    });
    fireEvent.change(screen.getByLabelText("事件描述"), {
      target: { value: "仙魔两道分裂" },
    });
    fireEvent.click(screen.getByRole("button", { name: "新增历史事件" }));

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        "/api/novels/00000000-0000-0000-0000-000000000201/world-bible",
        expect.objectContaining({
          method: "PUT",
          body: JSON.stringify({
            settings: [{ name: "修仙体系", category: "power", description: "炼气到化神的进阶框架" }],
            rules: [],
            locations: [
              {
                name: "雷劫峰",
                location_type: "sacred_site",
                description: "元婴渡劫之地",
                parent_id: "九霄大陆",
              },
            ],
            timeline: [{ name: "上古仙魔大战", era: "太古纪元", description: "仙魔两道分裂" }],
          }),
        }),
      );
    });
  });

  it("deletes world bible entries through the planning panel", async () => {
    const fetchMock = vi.fn().mockImplementation((url: string, init?: RequestInit) => {
      if (url.endsWith("/read-model/current")) {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              novel: { title: "Ash Crown" },
              plotlines: [],
              scenes: [],
              latest_verdict: null,
              latest_risk: null,
            }),
        });
      }

      if (url.endsWith("/outline")) {
        return Promise.resolve({ ok: false, status: 404, text: () => Promise.resolve("missing") });
      }

      if (url.endsWith("/characters")) {
        return Promise.resolve({
          ok: true,
          json: () => Promise.resolve({ characters: [] }),
        });
      }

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
              settings: [{ name: "修仙体系", category: "power", description: "炼气到化神" }],
              rules: [{ description: "突破消耗寿命", scope: "Hard", breakable: false }],
              locations: [{ name: "雷劫峰", location_type: "sacred_site", description: "渡劫之地" }],
              timeline: [{ name: "上古仙魔大战", era: "太古纪元", description: "仙魔分裂" }],
              version: 1,
            }),
        });
      }

      return Promise.resolve({ ok: false, status: 404, text: () => Promise.resolve("missing") });
    });
    vi.stubGlobal("fetch", fetchMock);

    render(<PlotLines />);

    fireEvent.click(await screen.findByRole("button", { name: "删除设定 修仙体系" }));

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        "/api/novels/00000000-0000-0000-0000-000000000201/world-bible",
        expect.objectContaining({
          method: "PUT",
          body: JSON.stringify({
            settings: [],
            rules: [{ description: "突破消耗寿命", scope: "Hard", breakable: false }],
            locations: [{ name: "雷劫峰", location_type: "sacred_site", description: "渡劫之地" }],
            timeline: [{ name: "上古仙魔大战", era: "太古纪元", description: "仙魔分裂" }],
          }),
        }),
      );
    });
  });

  it("updates a world bible entry through the planning panel", async () => {
    const fetchMock = vi.fn().mockImplementation((url: string, init?: RequestInit) => {
      if (url.endsWith("/read-model/current")) {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              novel: { title: "Ash Crown" },
              plotlines: [],
              scenes: [],
              latest_verdict: null,
              latest_risk: null,
            }),
        });
      }

      if (url.endsWith("/outline")) {
        return Promise.resolve({ ok: false, status: 404, text: () => Promise.resolve("missing") });
      }

      if (url.endsWith("/characters")) {
        return Promise.resolve({
          ok: true,
          json: () => Promise.resolve({ characters: [] }),
        });
      }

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
              settings: [{ name: "修仙体系", category: "power", description: "旧描述" }],
              rules: [{ description: "突破消耗寿命", scope: "Hard", breakable: false }],
              locations: [],
              timeline: [],
              version: 1,
            }),
        });
      }

      return Promise.resolve({ ok: false, status: 404, text: () => Promise.resolve("missing") });
    });
    vi.stubGlobal("fetch", fetchMock);

    render(<PlotLines />);

    fireEvent.click(await screen.findByRole("button", { name: "编辑设定 修仙体系" }));
    fireEvent.change(screen.getByLabelText("编辑设定描述"), {
      target: { value: "炼气到化神" },
    });
    fireEvent.click(screen.getByRole("button", { name: "保存编辑" }));

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        "/api/novels/00000000-0000-0000-0000-000000000201/world-bible",
        expect.objectContaining({
          method: "PUT",
          body: JSON.stringify({
            settings: [{ name: "修仙体系", category: "power", description: "炼气到化神" }],
            rules: [{ description: "突破消耗寿命", scope: "Hard", breakable: false }],
            locations: [],
            timeline: [],
          }),
        }),
      );
    });
  });
});
