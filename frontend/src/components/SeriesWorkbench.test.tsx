import { fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { SeriesWorkbench, type WorkbenchCharacter } from "./SeriesWorkbench";

describe("SeriesWorkbench", () => {
  afterEach(() => {
    localStorage.clear();
    vi.restoreAllMocks();
    vi.useRealTimers();
  });

  it("composes chat, status, and manuscript panels", () => {
    const onSendMessage = vi.fn();

    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨，林越盘膝坐于山巅。"
        chapterId="chapter-1"
        annotations={[]}
        messages={[
          {
            id: "m1",
            role: "Director",
            text: "准备写作。",
            timestamp: "12:00",
          },
        ]}
        agents={[{ kind: "Writer", status: "working" }]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onSendMessage={onSendMessage}
      />,
    );

    expect(screen.getByRole("heading", { name: "第一章 余烬" })).toBeTruthy();
    expect(screen.getByText("Director")).toBeTruthy();
    expect(screen.getByText("Writer")).toBeTruthy();

    const manuscript = screen.getByTestId("manuscript-text");
    const range = document.createRange();
    range.selectNodeContents(manuscript);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(range);

    fireEvent.mouseUp(manuscript);
    fireEvent.click(screen.getByRole("button", { name: "引用并修改" }));
    fireEvent.change(screen.getByLabelText("群聊输入"), {
      target: { value: "这段要更有压迫感" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    expect(onSendMessage).toHaveBeenCalledWith({
      text: "这段要更有压迫感",
      quote: {
        text: "夜色如墨，林越盘膝坐于山巅。",
        chapter_id: "chapter-1",
        start_char: 0,
      end_char: 14,
      },
      command: null,
    });
  });

  it("shows novel and chapter context in the chat header", () => {
    render(
      <SeriesWorkbench
        novelTitle="Ash Crown"
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onSendMessage={() => undefined}
      />,
    );

    expect(screen.getByText("Ash Crown")).toBeTruthy();
    expect(screen.getByText("当前章节：第一章 余烬")).toBeTruthy();
  });

  it("clears manuscript quote highlight when the pending quote is removed", () => {
    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨，林越盘膝坐于山巅。"
        chapterId="chapter-1"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onSendMessage={() => undefined}
      />,
    );

    const manuscript = screen.getByTestId("manuscript-text");
    const range = document.createRange();
    range.selectNodeContents(manuscript);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(range);

    fireEvent.mouseUp(manuscript);
    fireEvent.click(screen.getByRole("button", { name: "引用并修改" }));
    expect(screen.getByTestId("quote-highlight")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "移除引用" }));

    expect(screen.queryByTestId("quote-highlight")).toBeNull();
  });

  it("switches right panel tabs with Ctrl+1/2/3", () => {
    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onSendMessage={() => undefined}
      />,
    );

    const rightPanelTabs = screen.getByRole("tablist", { name: "右侧面板" });
    fireEvent.keyDown(window, { key: "2", ctrlKey: true });
    expect(within(rightPanelTabs).getByRole("tab", { selected: true }).textContent).toBe(
      "钩子/伏笔",
    );

    fireEvent.keyDown(window, { key: "3", ctrlKey: true });
    expect(within(rightPanelTabs).getByRole("tab", { selected: true }).textContent).toBe(
      "人物速览",
    );
  });

  it("prevents browser default actions for right panel shortcuts", () => {
    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onSendMessage={() => undefined}
      />,
    );

    const rightPanelTabs = screen.getByRole("tablist", { name: "右侧面板" });
    const event = new KeyboardEvent("keydown", {
      key: "2",
      ctrlKey: true,
      bubbles: true,
      cancelable: true,
    });

    fireEvent(window, event);

    expect(event.defaultPrevented).toBe(true);
    expect(within(rightPanelTabs).getByRole("tab", { selected: true }).textContent).toBe(
      "钩子/伏笔",
    );
  });

  it("passes manuscript loading state to the preview panel", () => {
    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        isManuscriptLoading
        onSendMessage={() => undefined}
      />,
    );

    expect(screen.getByRole("status").textContent).toContain("正文加载中");
    expect(screen.getAllByTestId("manuscript-skeleton-line")).toHaveLength(3);
    expect(screen.queryByText("夜色如墨")).toBeNull();
  });

  it("passes manuscript streaming state to the preview panel", async () => {
    vi.useFakeTimers();

    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        isManuscriptStreaming
        onSendMessage={() => undefined}
      />,
    );

    const manuscript = screen.getByTestId("manuscript-text");
    expect(manuscript.textContent).toBe("");

    await vi.advanceTimersByTimeAsync(24);
    expect(manuscript.textContent).toBe("夜");

    vi.useRealTimers();
  });

  it("passes chat message loading state to the chat panel", () => {
    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        isMessagesLoading
        onSendMessage={() => undefined}
      />,
    );

    expect(screen.getByRole("status").textContent).toContain("消息加载中");
    expect(screen.getAllByTestId("message-skeleton-bubble")).toHaveLength(3);
  });

  it("shows chat welcome guidance when the workbench has no messages yet", () => {
    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onSendMessage={() => undefined}
      />,
    );

    expect(screen.getByText("欢迎进入 Agent 群聊")).toBeTruthy();
    expect(screen.getByText("可以直接描述本章意图，或用 /outline 展开大纲、/revise 发起返修。")).toBeTruthy();
  });

  it("passes Director quick replies into the chat input", () => {
    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        quickReplies={[
          {
            id: "intent",
            label: "补充本章意图",
            value: "本章要让主角第一次看见代价。",
          },
        ]}
        onSendMessage={() => undefined}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "补充本章意图" }));

    expect(screen.getByLabelText("群聊输入")).toHaveProperty(
      "value",
      "本章要让主角第一次看见代价。",
    );
  });

  it("exports the current chapter as markdown", () => {
    const createObjectURL = vi.fn().mockReturnValue("blob:chapter-export");
    const revokeObjectURL = vi.fn();
    const click = vi.fn();
    const appendChild = vi.fn();
    const remove = vi.fn();
    const originalCreateElement = document.createElement.bind(document);
    const originalAppendChild = document.body.appendChild.bind(document.body);
    const originalURL = globalThis.URL;
    const originalBlob = globalThis.Blob;
    const createdBlobs: Array<{ parts: BlobPart[]; options?: BlobPropertyBag }> = [];

    class TestBlob {
      constructor(parts: BlobPart[], options?: BlobPropertyBag) {
        createdBlobs.push({ parts, options });
      }
    }

    vi.stubGlobal("URL", {
      createObjectURL,
      revokeObjectURL,
    });
    vi.stubGlobal("Blob", TestBlob);
    vi.spyOn(document, "createElement").mockImplementation((tagName: string) => {
      if (tagName !== "a") {
        return originalCreateElement(tagName);
      }

      const link = originalCreateElement("a") as HTMLAnchorElement;
      vi.spyOn(link, "click").mockImplementation(click);
      vi.spyOn(link, "remove").mockImplementation(remove);
      return link;
    });
    vi.spyOn(document.body, "appendChild").mockImplementation((node) => {
      appendChild(node);
      return originalAppendChild(node);
    });

    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText={"夜色如墨\n林越盘膝坐于山巅。"}
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onSendMessage={() => undefined}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "导出本章 Markdown" }));

    expect(createdBlobs).toEqual([
      {
        parts: ["# 第一章 余烬\n\n夜色如墨\n林越盘膝坐于山巅。\n"],
        options: { type: "text/markdown;charset=utf-8" },
      },
    ]);
    const link = appendChild.mock.calls
      .map(([node]) => node)
      .find((node): node is HTMLAnchorElement => node instanceof HTMLAnchorElement);
    if (!link) {
      throw new Error("expected markdown export link");
    }
    expect(link.download).toBe("第一章-余烬.md");
    expect(click).toHaveBeenCalled();
    expect(remove).toHaveBeenCalled();
    expect(revokeObjectURL).toHaveBeenCalledWith("blob:chapter-export");

    vi.stubGlobal("URL", originalURL);
    vi.stubGlobal("Blob", originalBlob);
  });

  it("renders outline, hook, and character context in right panel tabs", () => {
    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        outlineNodes={[
          {
            id: "beat-1",
            title: "灰桥伏击",
            summary: "林越在灰桥遭遇第一次伏击。",
            status: "anchored",
          },
        ]}
        hooks={[
          {
            id: "hook-1",
            description: "灰桥石纹",
            status: "Planted",
          },
        ]}
        characters={[
          {
            id: "char-1",
            name: "林越",
            role: "主角",
            status: "Active",
          },
        ]}
        onSendMessage={() => undefined}
      />,
    );

    expect(screen.getByText("灰桥伏击")).toBeTruthy();
    expect(screen.getByText("林越在灰桥遭遇第一次伏击。")).toBeTruthy();

    const rightPanelTabs = screen.getByRole("tablist", { name: "右侧面板" });
    fireEvent.click(within(rightPanelTabs).getByRole("tab", { name: "钩子/伏笔" }));
    expect(screen.getByText("灰桥石纹")).toBeTruthy();
    expect(screen.getByText("Planted")).toBeTruthy();

    fireEvent.click(within(rightPanelTabs).getByRole("tab", { name: "人物速览" }));
    expect(screen.getByText("林越")).toBeTruthy();
    expect(screen.getByText("主角")).toBeTruthy();
    expect(screen.getByText("Active")).toBeTruthy();
  });

  it("renders chapter character relationships in the right panel", () => {
    const characters: Array<
      WorkbenchCharacter & {
        relationships: Array<{ target: string; type: string; description?: string }>;
      }
    > = [
      {
        id: "char-1",
        name: "林越",
        role: "主角",
        status: "Active",
        relationships: [{ target: "char-2", type: "盟友", description: "共同守护灰桥" }],
      },
      {
        id: "char-2",
        name: "苏瑶",
        role: "同伴",
        status: "Active",
        relationships: [],
      },
    ];

    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        characters={characters}
        onSendMessage={() => undefined}
      />,
    );

    const rightPanelTabs = screen.getByRole("tablist", { name: "右侧面板" });
    fireEvent.click(within(rightPanelTabs).getByRole("tab", { name: "人物速览" }));

    expect(screen.getByText("人物关系图")).toBeTruthy();
    expect(screen.getByText("林越 -> 苏瑶")).toBeTruthy();
    expect(screen.getByText("盟友：共同守护灰桥")).toBeTruthy();
  });

  it("renders outline nodes as a collapsible tree", () => {
    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        outlineNodes={[
          {
            id: "beat-1",
            title: "灰桥伏击",
            summary: "林越在灰桥遭遇第一次伏击。",
            status: "anchored",
            children: [
              {
                id: "scene-1",
                title: "伏击开场",
                summary: "灰桥石纹发光，敌人现身。",
                status: "floating",
              },
            ],
          },
        ]}
        onSendMessage={() => undefined}
      />,
    );

    expect(screen.getByText("伏击开场")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "折叠 灰桥伏击" }));

    expect(screen.queryByText("伏击开场")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "展开 灰桥伏击" }));

    expect(screen.getByText("伏击开场")).toBeTruthy();
  });

  it("marks placeholder characters with a dashed card border", () => {
    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        characters={[
          {
            id: "mentor-placeholder",
            name: "mentor_figure",
            role: "导师占位",
            status: "placeholder",
          },
        ]}
        onSendMessage={() => undefined}
      />,
    );

    const rightPanelTabs = screen.getByRole("tablist", { name: "右侧面板" });
    fireEvent.click(within(rightPanelTabs).getByRole("tab", { name: "人物速览" }));

    const characterCard = screen.getByTestId("context-card-mentor-placeholder");
    expect(characterCard.className).toContain("border-dashed");
    expect(screen.getByText("placeholder")).toBeTruthy();
  });

  it("shows revision diff tab and routes hunk decisions", () => {
    const onAcceptRevisionHunk = vi.fn();
    const onRevertRevisionHunk = vi.fn();

    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        revisionDiffHunks={[
          {
            id: "hunk-1",
            before: "林越还有退路。",
            after: "林越已经没有退路。",
          },
        ]}
        onSendMessage={() => undefined}
        onAcceptRevisionHunk={onAcceptRevisionHunk}
        onRevertRevisionHunk={onRevertRevisionHunk}
      />,
    );

    const rightPanelTabs = screen.getByRole("tablist", { name: "右侧面板" });
    fireEvent.keyDown(window, { key: "4", ctrlKey: true });
    expect(within(rightPanelTabs).getByRole("tab", { selected: true }).textContent).toBe(
      "返修 Diff",
    );
    expect(
      screen.getByText((_, element) => element?.textContent === "+ 林越已经没有退路。"),
    ).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "确认此段" }));
    fireEvent.click(screen.getByRole("button", { name: "回退此段" }));

    expect(onAcceptRevisionHunk).toHaveBeenCalledWith("hunk-1");
    expect(onRevertRevisionHunk).toHaveBeenCalledWith("hunk-1");
  });

  it("passes related world rules to the manuscript panel", () => {
    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        relatedWorldRules={[
          {
            id: "rule-1",
            description: "筑基期不可御空飞行",
            scope: "Hard",
            breakable: false,
          },
        ]}
        onSendMessage={() => undefined}
      />,
    );

    const manuscriptTabs = screen.getByRole("tablist", { name: "正文预览标签" });
    fireEvent.click(within(manuscriptTabs).getByRole("tab", { name: "世界规则" }));

    expect(screen.getByText("筑基期不可御空飞行")).toBeTruthy();
    expect(screen.getByText("不可打破")).toBeTruthy();
  });

  it("shows an active generation interruption in the manuscript panel", () => {
    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨，林越盘膝坐于山巅。"
        annotations={[]}
        messages={[]}
        agents={[{ kind: "Writer", status: "waiting" }]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        interruption={{ reason: "引用修改触发返修", position: 12 }}
        onSendMessage={() => undefined}
      />,
    );

    expect(screen.getByText("生成已中断，等待返修结果")).toBeTruthy();
    expect(screen.getByText("引用修改触发返修 · 位置 12")).toBeTruthy();
  });

  it("drags and persists the split panel width", () => {
    render(
      <SeriesWorkbench
        chapterTitle="第一章 余烬"
        manuscriptText="夜色如墨"
        annotations={[]}
        messages={[]}
        agents={[]}
        wordCountTarget={{ min: 7000, max: 10000 }}
        onSendMessage={() => undefined}
      />,
    );

    const layout = screen.getByTestId("series-workbench-layout");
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

    const splitter = screen.getByRole("separator", { name: "调整群聊与正文宽度" });
    fireEvent.pointerDown(splitter, { clientX: 400 });
    fireEvent.pointerMove(window, { clientX: 520 });
    fireEvent.pointerUp(window);

    expect(layout.style.gridTemplateColumns).toBe("52% 8px minmax(0, 1fr)");
    expect(localStorage.getItem("novelforge.workbench.splitPercent")).toBe("52");
  });
});
