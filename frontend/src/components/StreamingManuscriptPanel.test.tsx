import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import {
  StreamingManuscriptPanel,
  type ManuscriptAnnotation,
} from "./StreamingManuscriptPanel";

const annotations: ManuscriptAnnotation[] = [
  {
    id: "fatal",
    start: 0,
    end: 2,
    severity: "fatal",
    agent: "Continuity",
    message: "人物关系矛盾",
    suggestion: "修正称谓",
  },
  {
    id: "important",
    start: 3,
    end: 5,
    severity: "important",
    agent: "Auditor",
    message: "战斗状态不一致",
  },
  {
    id: "world",
    start: 6,
    end: 8,
    severity: "world_rule",
    agent: "Auditor",
    message: "违反世界规则",
  },
  {
    id: "suggestion",
    start: 9,
    end: 11,
    severity: "suggestion",
    agent: "Polisher",
    message: "可优化措辞",
  },
];

// PERF-09 之后流式正文由面板直连 sessionStore 获取，测试通过该辅助函数提供正文。
function setLiveText(text: string) {
  useSessionStore.setState({ liveGeneratedText: text });
}

describe("StreamingManuscriptPanel", () => {
  afterEach(() => {
    setLiveText("");
    delete (window as typeof window & { __novelforgePerformance?: unknown }).__novelforgePerformance;
    vi.useRealTimers();
  });

  it("renders manuscript text with severity highlight classes", () => {
    setLiveText("甲乙 丙丁 戊己 庚辛");
    render(
      <StreamingManuscriptPanel
        chapterTitle="第一章 余烬"
        annotations={annotations}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onQuoteSelection={() => undefined}
      />,
    );

    expect(screen.getByRole("heading", { name: "第一章 余烬" })).toBeTruthy();
    expect(screen.getByText("8 / 7000-10000")).toBeTruthy();
    expect(screen.getByTestId("annotation-fatal").classList.contains("bg-red-500/20")).toBe(true);
    expect(screen.getByTestId("annotation-important").classList.contains("bg-yellow-400/25")).toBe(
      true,
    );
    expect(screen.getByTestId("annotation-world").classList.contains("bg-purple-500/20")).toBe(
      true,
    );
    expect(screen.getByTestId("annotation-suggestion").classList.contains("bg-zinc-400/20")).toBe(
      true,
    );
  });

  it("uses the frozen empty manuscript state without legacy preview controls", () => {
    setLiveText("");
    render(
      <StreamingManuscriptPanel
        chapterTitle="未命名章节"
        annotations={[]}
        wordCountTarget={{ min: 1800, max: 2400 }}
        onQuoteSelection={() => undefined}
      />,
    );

    expect(screen.getByTestId("streaming-manuscript")).toBeTruthy();
    expect(screen.getByText((_, element) => element?.textContent === "Manuscript · chapter-draft")).toBeTruthy();
    expect(screen.getByText("等待生成章节")).toBeTruthy();
    expect(screen.getByText("还没有章节正文，先生成一章。")).toBeTruthy();
    expect(screen.queryByText("正文预览")).toBeNull();
    expect(screen.queryByText("未命名章节")).toBeNull();
  });

  it("animates annotation highlights with 300ms opacity and background transitions", () => {
    setLiveText("甲乙 丙丁");
    render(
      <StreamingManuscriptPanel
        chapterTitle="第一章 余烬"
        annotations={[annotations[0]]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onQuoteSelection={() => undefined}
      />,
    );

    const annotation = screen.getByTestId("annotation-fatal");

    expect(annotation.classList.contains("duration-300")).toBe(true);
    expect(annotation.classList.contains("transition-[background-color,opacity]")).toBe(true);
  });

  it("shows a manuscript loading skeleton before text is ready", () => {
    setLiveText("夜色如墨，林越盘膝坐于山巅。");
    render(
      <StreamingManuscriptPanel
        chapterTitle="第一章 余烬"
        annotations={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onQuoteSelection={() => undefined}
        isLoading
      />,
    );

    expect(screen.getByRole("status").textContent).toContain("正文加载中");
    expect(screen.getAllByTestId("manuscript-skeleton-line")).toHaveLength(3);
    expect(screen.queryByText("夜色如墨，林越盘膝坐于山巅。")).toBeNull();
  });

  it("reveals streaming manuscript text progressively in chunks", async () => {
    vi.useFakeTimers();

    // PERF-10：打字机由逐字符改为每 tick 前进 32 字符的 chunk 步进。
    const fullText = "夜色如墨".repeat(20);
    setLiveText(fullText);
    render(
      <StreamingManuscriptPanel
        chapterTitle="第一章 余烬"
        annotations={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onQuoteSelection={() => undefined}
        isStreaming
      />,
    );

    const manuscript = screen.getByTestId("manuscript-text");
    expect(manuscript.textContent).toBe("");

    await act(() => vi.advanceTimersByTimeAsync(24));
    expect(manuscript.textContent).toBe(fullText.slice(0, 32));
    expect(screen.queryByText(fullText)).toBeNull();

    await act(() => vi.advanceTimersByTimeAsync(96));
    expect(manuscript.textContent).toBe(fullText);
  });

  it("shows annotation details and lets users quote an annotation", () => {
    const onQuoteSelection = vi.fn();

    setLiveText("甲乙 丙丁 戊己 庚辛");
    render(
      <StreamingManuscriptPanel
        chapterTitle="第一章 余烬"
        annotations={annotations}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onQuoteSelection={onQuoteSelection}
      />,
    );

    fireEvent.mouseEnter(screen.getByTestId("annotation-fatal"));

    expect(screen.getByRole("dialog", { name: "审查标记详情" })).toBeTruthy();
    expect(screen.getByText("Continuity")).toBeTruthy();
    expect(screen.getByText("人物关系矛盾")).toBeTruthy();
    expect(screen.getByText("修正称谓")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "引用 fatal 标记" }));

    expect(onQuoteSelection).toHaveBeenCalledWith({
      text: "甲乙",
      start_char: 0,
      end_char: 2,
    });
    expect(screen.getByTestId("quote-highlight").textContent).toBe("甲乙");
  });

  it("jumps between annotation marks with Alt+Arrow shortcuts", () => {
    setLiveText("甲乙 丙丁 戊己 庚辛");
    render(
      <StreamingManuscriptPanel
        chapterTitle="第一章 余烬"
        annotations={annotations}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onQuoteSelection={() => undefined}
      />,
    );

    fireEvent.keyDown(window, { key: "ArrowDown", altKey: true });
    expect(document.activeElement).toBe(screen.getByTestId("annotation-fatal"));
    expect(screen.getByRole("dialog", { name: "审查标记详情" }).textContent).toContain(
      "人物关系矛盾",
    );

    fireEvent.keyDown(window, { key: "ArrowDown", altKey: true });
    expect(document.activeElement).toBe(screen.getByTestId("annotation-important"));
    expect(screen.getByRole("dialog", { name: "审查标记详情" }).textContent).toContain(
      "战斗状态不一致",
    );

    fireEvent.keyDown(window, { key: "ArrowUp", altKey: true });
    expect(document.activeElement).toBe(screen.getByTestId("annotation-fatal"));
    expect(screen.getByRole("dialog", { name: "审查标记详情" }).textContent).toContain(
      "人物关系矛盾",
    );
  });

  it("shows related world rules in a manuscript tab", () => {
    setLiveText("夜色如墨，林越盘膝坐于山巅。");
    render(
      <StreamingManuscriptPanel
        chapterTitle="第一章 余烬"
        annotations={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onQuoteSelection={() => undefined}
        relatedWorldRules={[
          {
            id: "rule-1",
            description: "筑基期不可御空飞行",
            scope: "Hard",
            breakable: false,
          },
        ]}
      />,
    );

    fireEvent.click(screen.getByRole("tab", { name: "世界规则" }));

    expect(screen.getByRole("tabpanel", { name: "世界规则" })).toBeTruthy();
    expect(screen.getByText("筑基期不可御空飞行")).toBeTruthy();
    expect(screen.getByText("Hard")).toBeTruthy();
    expect(screen.getByText("不可打破")).toBeTruthy();
  });

  it("quotes the selected manuscript text", () => {
    const onQuoteSelection = vi.fn();

    setLiveText("夜色如墨，林越盘膝坐于山巅。");
    render(
      <StreamingManuscriptPanel
        chapterTitle="第一章 余烬"
        annotations={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onQuoteSelection={onQuoteSelection}
      />,
    );

    const manuscript = screen.getByTestId("manuscript-text");
    const range = document.createRange();
    range.selectNodeContents(manuscript);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(range);

    fireEvent.mouseUp(manuscript);
    fireEvent.click(screen.getByRole("button", { name: "引用并修改" }));

    expect(onQuoteSelection).toHaveBeenCalledWith({
      text: "夜色如墨，林越盘膝坐于山巅。",
      start_char: 0,
      end_char: 14,
    });
    const quoteHighlight = screen.getByTestId("quote-highlight");
    expect(screen.getByTestId("manuscript-text").contains(quoteHighlight)).toBe(true);
    expect(quoteHighlight.className).toContain("border-dashed");
  });

  it("positions the quote action near the mouse and clamps it inside the panel", () => {
    setLiveText("夜色如墨，林越盘膝坐于山巅。");
    render(
      <StreamingManuscriptPanel
        chapterTitle="第一章 余烬"
        annotations={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onQuoteSelection={() => undefined}
      />,
    );

    const panel = screen.getByTestId("manuscript-content-panel");
    vi.spyOn(panel, "getBoundingClientRect").mockReturnValue({
      x: 0,
      y: 0,
      left: 0,
      top: 0,
      right: 360,
      bottom: 640,
      width: 360,
      height: 640,
      toJSON: () => ({}),
    });
    const manuscript = screen.getByTestId("manuscript-text");
    const range = document.createRange();
    range.selectNodeContents(manuscript);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(range);

    fireEvent.mouseUp(manuscript, { clientX: 352, clientY: 120 });

    const quoteButton = screen.getByRole("button", { name: "引用并修改" });
    expect(quoteButton.className).toContain("absolute");
    expect(quoteButton.style.left).toBe("208px");
    expect(quoteButton.style.top).toBe("120px");
  });

  it("keeps quote highlight inside annotated manuscript text", () => {
    setLiveText("夜色如墨，林越盘膝坐于山巅。");
    render(
      <StreamingManuscriptPanel
        chapterTitle="第一章 余烬"
        annotations={[
          {
            id: "lead",
            start: 0,
            end: 4,
            severity: "important",
            agent: "Auditor",
            message: "开头提示",
          },
        ]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onQuoteSelection={() => undefined}
      />,
    );

    const manuscript = screen.getByTestId("manuscript-text");
    const textNode = manuscript.childNodes[1];
    const range = document.createRange();
    range.setStart(textNode, 1);
    range.setEnd(textNode, 6);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(range);

    fireEvent.mouseUp(manuscript);
    fireEvent.click(screen.getByRole("button", { name: "引用并修改" }));

    const quoteHighlight = screen.getByTestId("quote-highlight");
    expect(manuscript.contains(quoteHighlight)).toBe(true);
    expect(quoteHighlight.textContent).toBe("林越盘膝坐");
  });

  it("overlays quote highlight on annotated text", () => {
    setLiveText("夜色如墨，林越盘膝坐于山巅。");
    render(
      <StreamingManuscriptPanel
        chapterTitle="第一章 余烬"
        annotations={[
          {
            id: "lead",
            start: 0,
            end: 5,
            severity: "important",
            agent: "Auditor",
            message: "开头提示",
          },
        ]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onQuoteSelection={() => undefined}
      />,
    );

    const manuscript = screen.getByTestId("manuscript-text");
    const annotation = screen.getByTestId("annotation-lead");
    const range = document.createRange();
    range.selectNodeContents(annotation);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(range);

    fireEvent.mouseUp(manuscript);
    fireEvent.click(screen.getByRole("button", { name: "引用并修改" }));

    const quoteHighlight = screen.getByTestId("quote-highlight");
    expect(manuscript.contains(quoteHighlight)).toBe(true);
    expect(quoteHighlight.textContent).toBe("夜色如墨，");
    expect(quoteHighlight.className).toContain("bg-yellow-400/25");
    expect(quoteHighlight.className).toContain("border-dashed");
  });

  it("keeps generated text quotable after stream interruption", () => {
    const onQuoteSelection = vi.fn();

    setLiveText("夜色如墨，林越盘膝坐于山巅。");
    render(
      <StreamingManuscriptPanel
        chapterTitle="第一章 余烬"
        annotations={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        interruption={{
          reason: "user_quote_revise",
          position: 12,
        }}
        onQuoteSelection={onQuoteSelection}
      />,
    );

    expect(screen.getByText("生成已中断，等待返修结果")).toBeTruthy();
    expect(screen.getByText("user_quote_revise · 位置 12")).toBeTruthy();

    const manuscript = screen.getByTestId("manuscript-text");
    const range = document.createRange();
    range.selectNodeContents(manuscript);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(range);

    fireEvent.mouseUp(manuscript);
    fireEvent.click(screen.getByRole("button", { name: "引用并修改" }));

    expect(onQuoteSelection).toHaveBeenCalledWith({
      text: "夜色如墨，林越盘膝坐于山巅。",
      start_char: 0,
      end_char: 14,
    });
  });

  it("renders a large manuscript with sparse annotations", () => {
    const paragraph = "夜色如墨，林越盘膝坐于山巅，灵气沿经脉缓缓归元。\n";
    const text = paragraph.repeat(400);
    const largeAnnotations: ManuscriptAnnotation[] = [
      {
        id: "large-start",
        start: 0,
        end: 4,
        severity: "important",
        agent: "Auditor",
        message: "开篇节奏提示",
      },
      {
        id: "large-mid",
        start: paragraph.length * 200,
        end: paragraph.length * 200 + 4,
        severity: "world_rule",
        agent: "Auditor",
        message: "世界规则提示",
      },
      {
        id: "large-end",
        start: text.length - 4,
        end: text.length,
        severity: "suggestion",
        agent: "Polisher",
        message: "收束提示",
      },
    ];

    setLiveText(text);
    render(
      <StreamingManuscriptPanel
        chapterTitle="压力测试章"
        annotations={largeAnnotations}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onQuoteSelection={() => undefined}
      />,
    );

    expect(screen.getByTestId("manuscript-text").textContent).toBe(text);
    expect(screen.getByTestId("annotation-large-start")).toBeTruthy();
    expect(screen.getByTestId("annotation-large-mid")).toBeTruthy();
    expect(screen.getByTestId("annotation-large-end")).toBeTruthy();
  });

  it("records fine-grained manuscript render metrics", async () => {
    setLiveText("甲乙 丙丁 戊己 庚辛");
    render(
      <StreamingManuscriptPanel
        chapterTitle="第一章 余烬"
        annotations={annotations}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onQuoteSelection={() => undefined}
      />,
    );

    await waitFor(() => {
      const metrics = (
        window as typeof window & {
          __novelforgePerformance?: {
            manuscriptRenders?: Array<{
              textLength: number;
              annotationCount: number;
              wordCount: number;
              renderDurationMs: number;
            }>;
          };
        }
      ).__novelforgePerformance?.manuscriptRenders;
      const latestMetric = metrics?.[metrics.length - 1];
      expect(latestMetric).toMatchObject({
        textLength: 11,
        annotationCount: 4,
        wordCount: 8,
      });
      expect(latestMetric?.renderDurationMs).toEqual(expect.any(Number));
    });
  });
});
