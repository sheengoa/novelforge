import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { exportNovel, listChaptersWithFallback, type ChapterResponse } from "../api/client";
import { useSessionStore } from "../stores/sessionStore";
import { Publish } from "./Publish";

vi.mock("../api/client", async () => {
  const actual = await vi.importActual<typeof import("../api/client")>(
    "../api/client",
  );
  return {
    ...actual,
    exportNovel: vi.fn(),
    // Publish 页改用带回退的统一章节列表入口（与 Editor 口径一致），mock 随之切换。
    listChaptersWithFallback: vi.fn(),
  };
});

const mockedListChapters = vi.mocked(listChaptersWithFallback);
const mockedExportNovel = vi.mocked(exportNovel);

const NOVEL_ID = "00000000-0000-0000-0000-000000000201";

function chapter(number: number, title: string, wordCount: number): ChapterResponse {
  return {
    chapter_id: `00000000-0000-0000-0000-0000000003${String(number).padStart(2, "0")}`,
    novel_id: NOVEL_ID,
    chapter_number: number,
    title,
    draft: "",
    content: `第 ${number} 章正文`,
    annotations: [],
    word_count: wordCount,
    length_target_min: null,
    length_target_max: null,
    status: "draft",
    created_at: "2026-07-01T00:00:00Z",
    updated_at: "2026-07-01T00:00:00Z",
    published_at: null,
  };
}

describe("Publish", () => {
  beforeEach(() => {
    useSessionStore.setState({
      language: "zh",
      currentNovelId: NOVEL_ID,
      currentNovelName: "Ash Crown",
      currentPage: "publish",
    });
  });

  afterEach(() => {
    vi.clearAllMocks();
    vi.unstubAllGlobals();
  });

  it("shows the empty state when no novel is selected", () => {
    useSessionStore.setState({ currentNovelId: null });

    render(<Publish />);

    expect(screen.getByRole("heading", { name: "发布" })).toBeTruthy();
    expect(screen.getByText("请先选择一部小说")).toBeTruthy();
  });

  it("renders the selected novel with its chapter list", async () => {
    mockedListChapters.mockResolvedValue({
      chapters: [
        chapter(1, "第一章 余烬", 18),
        chapter(2, "第二章 复燃", 23),
      ],
    });

    render(<Publish />);

    expect(await screen.findByText("Ash Crown")).toBeTruthy();
    expect(screen.getByText("2 章")).toBeTruthy();
    expect(screen.getByText(/第 1 章 · 第一章 余烬/)).toBeTruthy();
    expect(screen.getByText(/第 2 章 · 第二章 复燃/)).toBeTruthy();
    // "draft" 状态词未收录到状态词典时按原文展示（Publish 页面既有行为）。
    // "draft" 状态词已收录到状态词典（本次 i18n 补齐），Publish 页按中文展示；
    // 状态文本与字数拼接在同一 span 中，用正则匹配结尾。
    expect(screen.getAllByText(/ · 草稿$/).length).toBe(2);
  });

  it("downloads the export and reports success", async () => {
    mockedListChapters.mockResolvedValue({ chapters: [chapter(1, "第一章 余烬", 18)] });
    mockedExportNovel.mockResolvedValue("# Ash Crown\n\n正文");
    const objectUrls: string[] = [];
    vi.stubGlobal("URL", {
      ...URL,
      createObjectURL: vi.fn(() => {
        const url = `blob:mock-${objectUrls.length}`;
        objectUrls.push(url);
        return url;
      }),
      revokeObjectURL: vi.fn(),
    });

    render(<Publish />);

    fireEvent.click(await screen.findByRole("button", { name: "导出 Markdown" }));

    await waitFor(() =>
      expect(screen.getByText("MD 导出已准备好。")).toBeTruthy(),
    );
    expect(mockedExportNovel).toHaveBeenCalledWith(NOVEL_ID, "md");
    expect(mockedListChapters).toHaveBeenCalledWith(NOVEL_ID);
  });

  it("surfaces export failures in an alert", async () => {
    mockedListChapters.mockResolvedValue({ chapters: [] });
    mockedExportNovel.mockRejectedValue(new Error("export offline"));

    render(<Publish />);

    fireEvent.click(await screen.findByRole("button", { name: "导出 JSON" }));

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("export offline");
  });

  it("renders the load failure message when chapters cannot be fetched", async () => {
    mockedListChapters.mockRejectedValue(new Error("chapters offline"));

    render(<Publish />);

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("chapters offline");
  });
});
