import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { NovelLibraryDialog } from "./NovelLibraryDialog";

vi.mock("../api/client", () => ({
  listNovels: vi.fn(),
  createNovel: vi.fn(),
}));

vi.mock("../app/navigation", () => ({
  replaceNovelPath: vi.fn(),
}));

import { createNovel, listNovels } from "../api/client";
import { replaceNovelPath } from "../app/navigation";

const mockedCreateNovel = vi.mocked(createNovel);

const novels = [
  { novel_id: "novel-1", title: "Ash Crown", genre: "xuanhuan", status: "drafting" },
  { novel_id: "novel-2", title: "Iron Bloom", genre: "xianxia", status: "drafting" },
];

describe("NovelLibraryDialog", () => {
  beforeEach(() => {
    localStorage.clear();
    window.history.replaceState({}, "", "/");
    vi.mocked(listNovels).mockReset();
    mockedCreateNovel.mockReset();
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("renders the library with the current novel marked", async () => {
    vi.mocked(listNovels).mockResolvedValue({ novels });

    render(<NovelLibraryDialog currentNovelId="novel-1" onClose={vi.fn()} />);

    await waitFor(() => {
      expect(screen.getByText("Iron Bloom")).toBeTruthy();
    });
    expect(screen.getByText("Ash Crown").closest("button")?.getAttribute("aria-current")).toBe(
      "true",
    );
    expect(screen.getByText("Iron Bloom").closest("button")?.getAttribute("aria-current")).toBeNull();
  });

  it("switches to another novel and syncs the url", async () => {
    vi.mocked(listNovels).mockResolvedValue({ novels });
    const onClose = vi.fn();

    render(<NovelLibraryDialog currentNovelId="novel-1" onClose={onClose} />);

    await waitFor(() => {
      expect(screen.getByText("Iron Bloom")).toBeTruthy();
    });
    fireEvent.click(screen.getByText("Iron Bloom"));

    expect(useSessionStore.getState().currentNovelId).toBe("novel-2");
    expect(useSessionStore.getState().currentNovelName).toBe("Iron Bloom");
    expect(replaceNovelPath).toHaveBeenCalledWith("novel-2");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("creates a novel with optional fields left empty and opens it", async () => {
    vi.mocked(listNovels).mockResolvedValue({ novels });
    mockedCreateNovel.mockResolvedValue({ novel_id: "novel-new", title: "新故事" });
    const onClose = vi.fn();

    render(<NovelLibraryDialog currentNovelId="novel-1" onClose={onClose} />);

    await waitFor(() => {
      expect(screen.getByText("Iron Bloom")).toBeTruthy();
    });
    fireEvent.change(screen.getByLabelText("书名"), { target: { value: "新故事" } });
    fireEvent.click(screen.getByRole("button", { name: "创建并打开" }));

    await waitFor(() => {
      expect(useSessionStore.getState().currentNovelId).toBe("novel-new");
    });
    expect(mockedCreateNovel).toHaveBeenCalledWith({
      title: "新故事",
      target_reader: "",
      long_term_promise: "",
    });
    expect(replaceNovelPath).toHaveBeenCalledWith("novel-new");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("keeps the submit disabled until a title is entered", async () => {
    vi.mocked(listNovels).mockResolvedValue({ novels });

    render(<NovelLibraryDialog currentNovelId="novel-1" onClose={vi.fn()} />);

    await waitFor(() => {
      expect(screen.getByText("Iron Bloom")).toBeTruthy();
    });
    const submit = screen.getByRole("button", { name: "创建并打开" }) as HTMLButtonElement;
    expect(submit.disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("书名"), { target: { value: "占位" } });
    expect(submit.disabled).toBe(false);
  });

  it("closes on Escape", async () => {
    vi.mocked(listNovels).mockResolvedValue({ novels });
    const onClose = vi.fn();

    render(<NovelLibraryDialog currentNovelId="novel-1" onClose={onClose} />);

    await waitFor(() => {
      expect(screen.getByText("Iron Bloom")).toBeTruthy();
    });
    fireEvent.keyDown(document, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
