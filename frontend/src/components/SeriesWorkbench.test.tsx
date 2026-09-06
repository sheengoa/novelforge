import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { SeriesWorkbench } from "./SeriesWorkbench";

const baseProps = {
  chapterTitle: "第一章 余烬",
  chapterId: "chapter-1",
  // PERF-09 之后流式正文由 StreamingManuscriptPanel 直连 sessionStore 获取，
  // 测试通过 fallbackText 提供非流式正文。
  fallbackText: "夜色如墨，林越盘膝坐于山巅。",
  annotations: [],
  messages: [
    { id: "m1", role: "Director", text: "准备写作。", timestamp: "12:00" },
  ],
  agents: [
    { kind: "Writer", status: "working" },
    { kind: "Continuity", status: "waiting" },
  ],
  wordCountTarget: { min: 1800, max: 2400 },
  onSendMessage: vi.fn(),
};

describe("SeriesWorkbench", () => {
  afterEach(() => {
    useSessionStore.setState({ liveGeneratedText: "" });
    localStorage.clear();
    vi.restoreAllMocks();
    vi.useRealTimers();
  });

  it("composes Director chat, workspace tabs, and internal Agent roster", () => {
    render(<SeriesWorkbench {...baseProps} />);

    expect(screen.getByRole("heading", { name: "Director 对话" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "档案" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "章节" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "写作" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "修订" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "内部协作" }));
    expect(screen.getByText("Writer")).toBeTruthy();
    expect(screen.getByText("Continuity")).toBeTruthy();
  });

  it("shows the dossier snapshot and context overview", () => {
    render(
      <SeriesWorkbench
        {...baseProps}
        dossier={{
          status: "confirmed",
          premise: "废墟上的继承者寻找失落的王冠。",
          genre: "奇幻",
          protagonist: "林越",
          core_conflict: "传承与代价",
          tone: "克制",
          pending_notes: ["王冠的代价"],
          pending_field_candidates: [],
        }}
        context={{
          chapter_count: 1,
          pending_interventions_total: 0,
          revision_hunks_total: 0,
          continuity_memory_total: 2,
        }}
      />,
    );

    expect(screen.getByTestId("setup-dossier-panel")).toBeTruthy();
    expect(screen.getByText("废墟上的继承者寻找失落的王冠。")).toBeTruthy();
    expect(screen.getByTestId("context-overview-board")).toBeTruthy();
    expect(screen.getByText("王冠的代价")).toBeTruthy();
  });

  it("switches to chapter planning and collapses outline nodes", () => {
    render(
      <SeriesWorkbench
        {...baseProps}
        outlineNodes={[
          {
            id: "arc-1",
            title: "第一章 · 雨停",
            summary: "主角回到旧城。",
            children: [{ id: "beat-1", title: "旧门开启", summary: "发现线索。" }],
          },
        ]}
        hooks={[{ id: "hook-1", description: "回收王冠伏笔", status: "待回收" }]}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "章节" }));
    expect(screen.getByTestId("chapter-plan-panel")).toBeTruthy();
    expect(screen.getByText("第一章 · 雨停")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "折叠 第一章 · 雨停" }));
    expect(screen.queryByText("旧门开启")).toBeNull();
  });

  it("renders manuscript annotations, world rules, and quote actions", () => {
    const onSendMessage = vi.fn();
    render(
      <SeriesWorkbench
        {...baseProps}
        agents={[
          { kind: "Writer", status: "waiting" },
          { kind: "Continuity", status: "waiting" },
        ]}
        onSendMessage={onSendMessage}
        relatedWorldRules={[{ id: "rule-1", description: "筑基期不可御空飞行", scope: "Hard", breakable: false }]}
        annotations={[
          {
            id: "annotation-1",
            start: 0,
            end: 5,
            severity: "important",
            agent: "Auditor",
            message: "需要补充代价。",
            suggestion: "让阻力更具体。",
          },
        ]}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "写作" }));
    expect(screen.getByText("正文预览")).toBeTruthy();
    fireEvent.click(screen.getByRole("tab", { name: "世界规则" }));
    expect(screen.getByText("筑基期不可御空飞行")).toBeTruthy();
    expect(screen.getByText("不可打破")).toBeTruthy();

    fireEvent.click(screen.getByRole("tab", { name: "正文" }));
    const manuscript = screen.getByTestId("manuscript-text");
    const range = document.createRange();
    range.selectNodeContents(manuscript);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(range);
    fireEvent.mouseUp(manuscript);
    fireEvent.click(screen.getByRole("button", { name: "引用并修改" }));
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "让这段更有压迫感" } });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    expect(onSendMessage).toHaveBeenCalledWith(
      expect.objectContaining({
        text: "让这段更有压迫感",
        quote: expect.objectContaining({ text: "夜色如墨，林越盘膝坐于山巅。" }),
      }),
    );
  });

  it("reviews revision hunks with the baseline Before/After actions", () => {
    const onAccept = vi.fn();
    const onRevert = vi.fn();
    render(
      <SeriesWorkbench
        {...baseProps}
        revisionDiffHunks={[
          {
            id: "hunk-1",
            before: "自己还有退路",
            after: "自己已经没有退路",
            instruction: "修正连续性",
          },
        ]}
        onAcceptRevisionHunk={onAccept}
        onRevertRevisionHunk={onRevert}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "修订" }));
    expect(screen.getByText("修订审查")).toBeTruthy();
    expect(screen.getByText("自己还有退路")).toBeTruthy();
    expect(screen.getByText("自己已经没有退路")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "应用到正文" }));
    expect(onAccept).toHaveBeenCalledWith("hunk-1");
  });

  it("supports loading, streaming, and interruption states", async () => {
    vi.useFakeTimers();
    const { rerender } = render(
      <SeriesWorkbench {...baseProps} fallbackText="" isManuscriptLoading />,
    );
    fireEvent.click(screen.getByRole("button", { name: "写作" }));
    expect(screen.getByRole("status").textContent).toContain("正文加载中");
    expect(screen.getAllByTestId("manuscript-skeleton-line")).toHaveLength(3);

    rerender(<SeriesWorkbench {...baseProps} isManuscriptStreaming />);
    await act(() => vi.advanceTimersByTimeAsync(24));
    expect(screen.getByTestId("manuscript-text").textContent).toContain("夜");

    rerender(
      <SeriesWorkbench
        {...baseProps}
        interruption={{ reason: "引用修改触发返修", position: 12 }}
      />,
    );
    expect(screen.getByText("生成已中断，等待返修结果")).toBeTruthy();
  });

  it("persists the draggable desktop split", () => {
    render(<SeriesWorkbench {...baseProps} />);
    const layout = screen.getByTestId("novel-split-layout");
    vi.spyOn(layout, "getBoundingClientRect").mockReturnValue({
      x: 0,
      y: 0,
      left: 0,
      top: 0,
      right: 1000,
      bottom: 680,
      width: 1000,
      height: 680,
      toJSON: () => ({}),
    });

    const splitter = screen.getByRole("button", { name: "调整 Agent 群聊与正文 workspace 宽度" });
    fireEvent.pointerDown(splitter, { clientX: 400 });
    fireEvent.pointerMove(window, { clientX: 520 });
    fireEvent.pointerUp(window);

    expect(layout.style.getPropertyValue("--novel-split-columns")).toBe("52% 8px minmax(0, 1fr)");
    expect(localStorage.getItem("novelforge.workbench.splitPercent")).toBe("52");
  });

  it("switches tabs with Ctrl+1 through Ctrl+4", () => {
    render(<SeriesWorkbench {...baseProps} />);
    fireEvent.keyDown(window, { key: "2", ctrlKey: true });
    expect(screen.getByRole("button", { name: "章节" }).getAttribute("aria-pressed")).toBe("true");
    fireEvent.keyDown(window, { key: "3", ctrlKey: true });
    expect(screen.getByRole("button", { name: "写作" }).getAttribute("aria-pressed")).toBe("true");
    fireEvent.keyDown(window, { key: "4", ctrlKey: true });
    expect(screen.getByRole("button", { name: "修订" }).getAttribute("aria-pressed")).toBe("true");
  });
});
