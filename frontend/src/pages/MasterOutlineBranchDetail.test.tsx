import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { MasterOutlineBranchDetail } from "./MasterOutlineBranchDetail";

vi.mock("../api/client", async () => {
  const actual = await vi.importActual<typeof import("../api/client")>("../api/client");

  return {
    ...actual,
    mergeSelectedMasterOutlineBranch: vi.fn(),
  };
});

import { mergeSelectedMasterOutlineBranch } from "../api/client";

const mockedMergeSelectedMasterOutlineBranch = vi.mocked(mergeSelectedMasterOutlineBranch);

function resetSessionStore() {
  useSessionStore.setState({
    currentNovelId: "novel-1",
    currentPage: "master-outline-branch-detail",
    masterOutlineBranchDetailContext: null,
    language: "zh",
    theme: "light",
  });
}

describe("MasterOutlineBranchDetail", () => {
  beforeEach(() => {
    resetSessionStore();
  });

  afterEach(() => {
    mockedMergeSelectedMasterOutlineBranch.mockReset();
    resetSessionStore();
  });

  it("shows branch metadata and structured diff decisions", () => {
    useSessionStore.setState({
      masterOutlineBranchDetailContext: {
        id: "branch-1",
        label: "主角黑化线",
        status: "Active",
        parent_label: "九霄之巅",
        diff_summary: "第二卷改为主角主动复仇",
        conflict_count: 2,
        diff_items: [
          {
            kind: "outline_title",
            label: "总纲标题",
            before: "九霄之巅",
            after: "九霄之巅：黑化线",
          },
          {
            kind: "arc_title",
            label: "Arc 1",
            before: "深渊觉醒",
            after: "黑化复仇",
          },
        ],
      },
    });

    render(<MasterOutlineBranchDetail />);

    expect(screen.getByRole("heading", { name: "总纲分支详情页" })).toBeTruthy();
    expect(screen.getByText("分支：主角黑化线")).toBeTruthy();
    expect(screen.getByText("来源：九霄之巅")).toBeTruthy();
    expect(screen.getByText("状态：Active")).toBeTruthy();
    expect(screen.getByText("冲突：2 处")).toBeTruthy();
    expect(screen.getByText("第二卷改为主角主动复仇")).toBeTruthy();
    expect(screen.getByText("总纲标题")).toBeTruthy();
    expect(screen.getByText("主线：九霄之巅")).toBeTruthy();
    expect(screen.getByText("分支：九霄之巅：黑化线")).toBeTruthy();
    expect(screen.getByText("差异类型汇总")).toBeTruthy();
    expect(screen.getByText("变更 2")).toBeTruthy();
    expect(screen.getByText("outline_title · 1 项")).toBeTruthy();
    expect(screen.getByText("arc_title · 1 项")).toBeTruthy();
    expect(screen.getByText("已处理 0 / 2 项")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "总纲标题 采用分支" }));
    fireEvent.click(screen.getByRole("button", { name: "Arc 1 保留主线" }));

    expect(screen.getByText("总纲标题：采用分支")).toBeTruthy();
    expect(screen.getByText("Arc 1：保留主线")).toBeTruthy();
    expect(screen.getByText("已处理 2 / 2 项")).toBeTruthy();
  });

  it("summarizes added and removed branch diff items", () => {
    useSessionStore.setState({
      masterOutlineBranchDetailContext: {
        id: "branch-2",
        label: "删增支线",
        status: "Active",
        parent_label: "九霄之巅",
        diff_summary: "新增一个支线，移除一个旧支线",
        conflict_count: 2,
        diff_items: [
          {
            kind: "arc_title",
            label: "Arc 2",
            before: "",
            after: "新增秘境线",
          },
          {
            kind: "arc_title",
            label: "Arc 3",
            before: "旧宗门线",
            after: "",
          },
        ],
      },
    });

    render(<MasterOutlineBranchDetail />);

    expect(screen.getByText("新增 1")).toBeTruthy();
    expect(screen.getByText("删除 1")).toBeTruthy();
    expect(screen.getByText("arc_title · 2 项")).toBeTruthy();
  });

  it("previews selected branch merge decisions before submit", () => {
    useSessionStore.setState({
      masterOutlineBranchDetailContext: {
        id: "branch-1",
        label: "主角黑化线",
        status: "Active",
        parent_label: "九霄之巅",
        diff_summary: "第二卷改为主角主动复仇",
        conflict_count: 2,
        diff_items: [
          {
            kind: "outline_title",
            label: "总纲标题",
            before: "九霄之巅",
            after: "九霄之巅：黑化线",
          },
          {
            kind: "arc_title",
            label: "Arc 1",
            before: "深渊觉醒",
            after: "黑化复仇",
          },
        ],
      },
    });

    render(<MasterOutlineBranchDetail />);

    expect(screen.getByText("合并决策预览")).toBeTruthy();
    expect(screen.getByText("尚未选择任何差异项")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "总纲标题 采用分支" }));
    fireEvent.click(screen.getByRole("button", { name: "Arc 1 保留主线" }));

    expect(screen.getByText("总纲标题 → 九霄之巅：黑化线")).toBeTruthy();
    expect(screen.getByText("Arc 1 → 深渊觉醒")).toBeTruthy();
  });

  it("returns to plot lines when no branch context exists", () => {
    render(<MasterOutlineBranchDetail />);

    expect(screen.getByText("暂无总纲分支上下文")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "返回故事线" }));

    expect(useSessionStore.getState().currentPage).toBe("plot-lines");
  });

  it("submits selected merge decisions to the backend", async () => {
    useSessionStore.setState({
      masterOutlineBranchDetailContext: {
        id: "branch-1",
        label: "主角黑化线",
        status: "Active",
        parent_label: "九霄之巅",
        diff_summary: "第二卷改为主角主动复仇",
        conflict_count: 2,
        diff_items: [
          {
            kind: "outline_title",
            label: "总纲标题",
            before: "九霄之巅",
            after: "九霄之巅：黑化线",
          },
          {
            kind: "arc_title",
            label: "Arc 1",
            before: "深渊觉醒",
            after: "黑化复仇",
          },
        ],
      },
    });
    mockedMergeSelectedMasterOutlineBranch.mockResolvedValue({
      id: "branch-1",
      parent_outline_id: "outline-1",
      label: "主角黑化线",
      status: "Merged",
      merged_from_branch_id: "branch-1",
      created_at: "2026-07-01T00:01:00Z",
    });

    render(<MasterOutlineBranchDetail />);

    fireEvent.click(screen.getByRole("button", { name: "总纲标题 采用分支" }));
    fireEvent.click(screen.getByRole("button", { name: "Arc 1 保留主线" }));
    fireEvent.click(screen.getByRole("button", { name: "提交逐项合并" }));

    await waitFor(() => {
      expect(mockedMergeSelectedMasterOutlineBranch).toHaveBeenCalledWith("novel-1", "branch-1", {
        selections: [
          { kind: "outline_title", label: "总纲标题", decision: "use_branch" },
          { kind: "arc_title", label: "Arc 1", decision: "keep_main" },
        ],
      });
    });
    expect(useSessionStore.getState().currentPage).toBe("plot-lines");
  });
});
