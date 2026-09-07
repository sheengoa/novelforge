import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { listNovels, type NovelSummary } from "../api/client";
import { useSessionStore } from "../stores/sessionStore";
import { Projects } from "./Projects";

vi.mock("../api/client", async () => {
  const actual = await vi.importActual<typeof import("../api/client")>(
    "../api/client",
  );
  return {
    ...actual,
    listNovels: vi.fn(),
  };
});

const mockedListNovels = vi.mocked(listNovels);

const NOVEL_A: NovelSummary = {
  novel_id: "00000000-0000-0000-0000-000000000201",
  title: "Ash Crown",
  genre: "Progression",
  status: "writing",
};

const NOVEL_B: NovelSummary = {
  novel_id: "00000000-0000-0000-0000-000000000202",
  title: "Ember Ascendant",
  genre: "",
  status: "paused",
};

describe("Projects", () => {
  beforeEach(() => {
    useSessionStore.setState({
      language: "zh",
      currentNovelId: null,
      currentNovelName: "",
      currentPage: "projects",
    });
  });

  afterEach(() => {
    vi.clearAllMocks();
    vi.unstubAllGlobals();
  });

  it("renders the project library heading and novel cards", async () => {
    mockedListNovels.mockResolvedValue({ novels: [NOVEL_A, NOVEL_B] });

    render(<Projects />);

    expect(screen.getByRole("heading", { name: "我的小说" })).toBeTruthy();
    expect(await screen.findByText("Ash Crown")).toBeTruthy();
    expect(screen.getByText("Ember Ascendant")).toBeTruthy();
    // 空分类的小说回退到"未分类"。
    expect(screen.getByText("未分类")).toBeTruthy();
  });

  it("marks the current project while listing ready-to-open ones", async () => {
    useSessionStore.setState({ currentNovelId: NOVEL_A.novel_id });
    mockedListNovels.mockResolvedValue({ novels: [NOVEL_A, NOVEL_B] });

    render(<Projects />);

    await screen.findByText("Ash Crown");
    expect(screen.getByText("当前项目")).toBeTruthy();
    expect(screen.getAllByText("可打开").length).toBe(1);
  });

  it("shows the loading state before the request resolves", () => {
    mockedListNovels.mockReturnValue(new Promise(() => undefined));

    render(<Projects />);

    expect(screen.getByText("正在加载项目...")).toBeTruthy();
  });

  it("shows the empty state without novels", async () => {
    mockedListNovels.mockResolvedValue({ novels: [] });

    render(<Projects />);

    expect(await screen.findByText("还没有小说")).toBeTruthy();
    expect(screen.getByText(/创建第一部小说/)).toBeTruthy();
  });

  it("surfaces failures with a retry that re-fetches", async () => {
    mockedListNovels.mockRejectedValueOnce(new Error("offline"));
    mockedListNovels.mockResolvedValueOnce({ novels: [NOVEL_A] });

    render(<Projects />);

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("offline");

    fireEvent.click(screen.getByRole("button", { name: "重试" }));

    await waitFor(() => expect(screen.getByText("Ash Crown")).toBeTruthy());
    expect(mockedListNovels).toHaveBeenCalledTimes(2);
  });
});
