import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { Dashboard } from "./Dashboard";

describe("Dashboard", () => {
  beforeEach(() => {
    useSessionStore.setState({ language: "zh", currentNovelId: null, currentNovelName: "" });
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders persisted workbench chrome in default Chinese", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ember Ascendant",
    });
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: true,
        json: () =>
          Promise.resolve({
            novel: { title: "Ember Ascendant" },
            plotlines: [{ name: "Hidden ember path" }],
            chapter_draft: {
              chapter_id: "chapter-1",
              chapter_text:
                "Lin Chen bows under the jeers.\n\nThe elder announces the hidden ember secret.\n\nA coal-black page warms beneath the altar.",
              sections: [
                {
                  scene_id: "scene-1",
                  purpose: "Open pressure",
                  text: "Lin Chen bows under the jeers.",
                },
                {
                  scene_id: "scene-2",
                  purpose: "Leak blocker",
                  text: "The elder announces the hidden ember secret.",
                },
                {
                  scene_id: "scene-3",
                  purpose: "Private hook",
                  text: "A coal-black page warms beneath the altar.",
                },
              ],
            },
            chapter_length: {
              target_chars: 8400,
              min_acceptable_chars: 7560,
              actual_chars: 4200,
              needs_continuation: true,
              continuation_rounds_used: 1,
              remaining_rounds: 2,
              recommended_scene_id: "scene-1",
            },
            scenes: [
              { id: "scene-1", purpose: "Open pressure", status: "drafted" },
              { id: "scene-2", purpose: "Leak blocker", status: "audited" },
              { id: "scene-3", purpose: "Private hook", status: "planned" },
            ],
            latest_verdict: {
              final_verdict: "blocked",
              accepted_findings: [
                {
                  severity: "fatal",
                  category: "secret_leak",
                  suggested_action: "Keep the hidden ember secret private.",
                  evidence: [{ scene_id: "scene-2", quote: "The elder announces the secret." }],
                },
              ],
              required_actions: ["Keep the hidden ember secret private."],
            },
            latest_risk: { score: 90, action: "pause_for_human" },
          }),
      }),
    );

    render(<Dashboard />);

    expect(screen.getByRole("heading", { name: "NovelForge 工作台" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "继续写作" })).toBeTruthy();
    expect(screen.getByText("风险")).toBeTruthy();
    expect(await screen.findByText("90")).toBeTruthy();
    expect(screen.getByText("Hidden ember path")).toBeTruthy();
    expect(await screen.findByText("完整章节正文")).toBeTruthy();
    expect(screen.getByText("章节长度诊断")).toBeTruthy();
    expect(screen.getByText("4200 / 8400")).toBeTruthy();
    expect(screen.getByText("需要补写")).toBeTruthy();
    expect(screen.getByText("已补写轮次：1")).toBeTruthy();
    expect(screen.getByText(/Lin Chen bows under the jeers/)).toBeTruthy();
    expect(screen.getByText(/The elder announces the hidden ember secret/)).toBeTruthy();
    expect(screen.getByText("第 1 场")).toBeTruthy();
    expect(screen.getByText("已起草")).toBeTruthy();
    expect(screen.getByText("已审计")).toBeTruthy();
    expect(screen.getByText("已规划")).toBeTruthy();
    expect(screen.getByText("42 分钟")).toBeTruthy();
    expect(screen.getByText("3 个场景")).toBeTruthy();
  });

  it("collapses long chapter text until the user expands it", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ember Ascendant",
    });
    const longChapterText = `${"青岚城的雨声压过演武场。".repeat(160)}\n\nUNIQUE_LONG_CHAPTER_TAIL`;
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: true,
        json: () =>
          Promise.resolve({
            novel: { title: "Ember Ascendant" },
            plotlines: [{ name: "Hidden ember path" }],
            chapter_draft: {
              chapter_id: "chapter-1",
              chapter_text: longChapterText,
              sections: [],
            },
            chapter_length: {
              target_chars: 8400,
              min_acceptable_chars: 7560,
              actual_chars: longChapterText.length,
              needs_continuation: false,
              continuation_rounds_used: 0,
              remaining_rounds: 0,
              recommended_scene_id: null,
            },
            scenes: [{ id: "scene-1", purpose: "Open pressure", status: "drafted" }],
            latest_verdict: null,
            latest_risk: { score: 10, action: null },
          }),
      }),
    );

    render(<Dashboard />);

    expect(await screen.findByText("章节预览")).toBeTruthy();
    expect(screen.queryByText(/UNIQUE_LONG_CHAPTER_TAIL/)).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "展开全文" }));

    expect(screen.getByText(/UNIQUE_LONG_CHAPTER_TAIL/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "收起正文" })).toBeTruthy();
  });

  it("summarizes serialization progress metrics from the current read model", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ember Ascendant",
    });
    vi.stubGlobal(
      "fetch",
      vi.fn((input: RequestInfo | URL) => {
        const url = String(input);
        if (url.endsWith("/chapters")) {
          return Promise.resolve({
            ok: true,
            json: () =>
              Promise.resolve({
                chapters: [
                  {
                    chapter_id: "chapter-1",
                    novel_id: "00000000-0000-0000-0000-000000000201",
                    chapter_number: 1,
                    title: "第一章",
                    draft: "",
                    content: "第一章正文",
                    annotations: [],
                    word_count: 4200,
                    status: "published",
                    created_at: "2026-07-01T00:00:00Z",
                    updated_at: "2026-07-01T00:00:00Z",
                    published_at: "2026-07-01T00:00:00Z",
                  },
                  {
                    chapter_id: "chapter-2",
                    novel_id: "00000000-0000-0000-0000-000000000201",
                    chapter_number: 2,
                    title: "第二章",
                    draft: "",
                    content: "第二章正文",
                    annotations: [],
                    word_count: 5600,
                    status: "published",
                    created_at: "2026-07-01T00:00:00Z",
                    updated_at: "2026-07-01T00:00:00Z",
                    published_at: "2026-07-01T00:00:00Z",
                  },
                  {
                    chapter_id: "chapter-3",
                    novel_id: "00000000-0000-0000-0000-000000000201",
                    chapter_number: 3,
                    title: "第三章",
                    draft: "第三章草稿",
                    content: "",
                    annotations: [],
                    word_count: 5200,
                    status: "draft",
                    created_at: "2026-07-01T00:00:00Z",
                    updated_at: "2026-07-01T00:00:00Z",
                    published_at: null,
                  },
                ],
              }),
          });
        }

        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              novel: { title: "Ember Ascendant" },
              plotlines: [],
              chapter_draft: {
                chapter_id: "chapter-3",
                chapter_text: "第三章草稿。",
                sections: [],
              },
              chapter_length: {
                target_chars: 8400,
                min_acceptable_chars: 7560,
                actual_chars: 5200,
                needs_continuation: false,
                continuation_rounds_used: 0,
                remaining_rounds: 3,
                recommended_scene_id: null,
              },
              scenes: [
                { id: "scene-1", purpose: "Open pressure", status: "drafted" },
                { id: "scene-2", purpose: "Private hook", status: "planned" },
              ],
              latest_verdict: {
                final_verdict: "pass",
                accepted_findings: [],
                required_actions: [],
              },
              latest_risk: { score: 5, action: null },
            }),
        });
      }),
    );

    render(<Dashboard />);

    expect(await screen.findByText("连载进度")).toBeTruthy();
    expect(screen.getByText("总章数")).toBeTruthy();
    expect(screen.getByText("完成章数")).toBeTruthy();
    expect(screen.getByText("平均字数")).toBeTruthy();
    expect(screen.getByText("审查通过率")).toBeTruthy();
    expect(screen.getByText("3 章")).toBeTruthy();
    expect(screen.getByText("2/3 章")).toBeTruthy();
    expect(screen.getByText("5000 字")).toBeTruthy();
    expect(screen.getByText("67%")).toBeTruthy();
  });

  it("shows an empty product state instead of loading demo data without a selected novel", () => {
    const fetchMock = vi.fn();
    vi.stubGlobal("fetch", fetchMock);

    render(<Dashboard />);

    expect(screen.getByRole("heading", { name: "NovelForge 工作台" })).toBeTruthy();
    expect(screen.getByText("请先创建或选择一部小说。")).toBeTruthy();
    expect(screen.queryByText("Hidden ember path")).toBeNull();
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("renders localized read-model errors with backend detail", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ember Ascendant",
    });
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new Error("offline")));

    render(<Dashboard />);

    expect((await screen.findByRole("alert")).textContent).toContain("故事数据不可用：offline");
    expect((await screen.findAllByText("分析数据不可用")).length).toBeGreaterThan(0);
  });

  it("retries loading the read model after the backend is unavailable", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ember Ascendant",
    });
    const fetchMock = vi
      .fn()
      .mockRejectedValueOnce(new Error("offline"))
      .mockResolvedValueOnce({
        ok: true,
        json: () =>
          Promise.resolve({
            novel: { title: "Recovered Crown" },
            plotlines: [{ name: "Recovered plot" }],
            scenes: [{ id: "scene-1", purpose: "Recovered scene", status: "planned" }],
            latest_verdict: null,
            latest_risk: { score: 10, action: null },
          }),
      });
    vi.stubGlobal("fetch", fetchMock);

    render(<Dashboard />);

    expect(await screen.findByRole("button", { name: "重试" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "重试" }));

    expect(await screen.findByText("Recovered plot")).toBeTruthy();
  });
});
