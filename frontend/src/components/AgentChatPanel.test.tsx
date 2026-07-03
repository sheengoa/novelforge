import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { AgentChatPanel, type AgentMessage } from "./AgentChatPanel";
import type { RevisionDiffHunk } from "./RevisionDiffPanel";

const messages: AgentMessage[] = [
  {
    id: "msg-director",
    role: "Director",
    text: "我会先锁定本章意图。",
    timestamp: "12:00",
  },
  {
    id: "msg-user",
    role: "User",
    text: "把这段改得更燃一些",
    timestamp: "12:01",
    quote: "修道之路，从来不是你争我夺。",
  },
];

const revisionHunks: RevisionDiffHunk[] = [
  {
    id: "hunk-chat-1",
    before: "林越还有退路。",
    after: "林越已经没有退路。",
  },
];

describe("AgentChatPanel", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders agent messages with role, timestamp, and quote", () => {
    render(
      <AgentChatPanel
        messages={messages}
        pendingQuote={null}
        isThinking={false}
        onClearQuote={() => undefined}
        onSendMessage={() => undefined}
      />,
    );

    expect(screen.getByText("Director")).toBeTruthy();
    expect(screen.getByText("12:00")).toBeTruthy();
    expect(screen.getByText("我会先锁定本章意图。")).toBeTruthy();
    expect(screen.getByText("引用段落")).toBeTruthy();
    expect(screen.getByText("修道之路，从来不是你争我夺。")).toBeTruthy();
  });

  it("renders message bubbles with a bottom slide-in animation", () => {
    render(
      <AgentChatPanel
        messages={messages}
        pendingQuote={null}
        isThinking={false}
        onClearQuote={() => undefined}
        onSendMessage={() => undefined}
      />,
    );

    expect(screen.getByTestId("agent-message-msg-director").className).toContain(
      "animate-[message-slide-in_180ms_ease-out]",
    );
  });

  it("renders chat messages in timestamp order", () => {
    render(
      <AgentChatPanel
        messages={[
          {
            id: "msg-late",
            role: "Writer",
            text: "后到消息",
            timestamp: "12:03",
          },
          {
            id: "msg-early",
            role: "Director",
            text: "先到消息",
            timestamp: "12:01",
          },
        ]}
        pendingQuote={null}
        isThinking={false}
        onClearQuote={() => undefined}
        onSendMessage={() => undefined}
      />,
    );

    const renderedMessages = screen.getAllByTestId(/^agent-message-/);
    expect(renderedMessages.map((message) => message.textContent)).toEqual([
      expect.stringContaining("先到消息"),
      expect.stringContaining("后到消息"),
    ]);
  });

  it("keeps agent chat typography explicitly sans-serif", () => {
    const { container } = render(
      <AgentChatPanel
        messages={messages}
        pendingQuote={null}
        isThinking={false}
        onClearQuote={() => undefined}
        onSendMessage={() => undefined}
      />,
    );

    expect(container.firstElementChild?.classList.contains("font-sans")).toBe(true);
  });

  it("sends text with the pending quote and clears input", () => {
    const onSendMessage = vi.fn();

    render(
      <AgentChatPanel
        messages={messages}
        pendingQuote={{
          text: "夜色如墨，林越盘膝坐于山巅。",
          chapter_id: "chapter-1",
          start_char: 0,
          end_char: 14,
        }}
        isThinking={true}
        onClearQuote={() => undefined}
        onSendMessage={onSendMessage}
      />,
    );

    expect(screen.getByText("思考中")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("群聊输入"), {
      target: { value: "改成更强的压迫感" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    expect(onSendMessage).toHaveBeenCalledWith({
      text: "改成更强的压迫感",
      quote: {
        text: "夜色如墨，林越盘膝坐于山巅。",
        chapter_id: "chapter-1",
        start_char: 0,
        end_char: 14,
      },
      command: null,
    });
    expect(screen.getByLabelText("群聊输入")).toHaveProperty("value", "");
  });

  it("parses slash commands before sending messages", () => {
    const onSendMessage = vi.fn();

    render(
      <AgentChatPanel
        messages={messages}
        pendingQuote={null}
        isThinking={false}
        onClearQuote={() => undefined}
        onSendMessage={onSendMessage}
      />,
    );

    fireEvent.change(screen.getByLabelText("群聊输入"), {
      target: { value: "/revise 把这段改得更克制" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    expect(onSendMessage).toHaveBeenCalledWith({
      text: "把这段改得更克制",
      quote: null,
      command: "/revise",
    });
  });

  it("fills the input from Director quick replies without sending immediately", () => {
    const onSendMessage = vi.fn();

    render(
      <AgentChatPanel
        messages={messages}
        pendingQuote={null}
        isThinking={false}
        quickReplies={[
          {
            id: "outline",
            label: "展开下一章大纲",
            value: "/outline 展开下一章场景大纲",
          },
        ]}
        onClearQuote={() => undefined}
        onSendMessage={onSendMessage}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "展开下一章大纲" }));

    expect(screen.getByLabelText("群聊输入")).toHaveProperty(
      "value",
      "/outline 展开下一章场景大纲",
    );
    expect(onSendMessage).not.toHaveBeenCalled();
  });

  it("scrolls to the newest message when the message stream changes", () => {
    const scrollIntoView = vi.fn();
    Element.prototype.scrollIntoView = scrollIntoView;
    const { rerender } = render(
      <AgentChatPanel
        messages={messages}
        pendingQuote={null}
        isThinking={false}
        onClearQuote={() => undefined}
        onSendMessage={() => undefined}
      />,
    );

    rerender(
      <AgentChatPanel
        messages={[
          ...messages,
          {
            id: "msg-writer",
            role: "Writer",
            text: "本章正文已经完成。",
            timestamp: "12:02",
          },
        ]}
        pendingQuote={null}
        isThinking={false}
        onClearQuote={() => undefined}
        onSendMessage={() => undefined}
      />,
    );

    expect(scrollIntoView).toHaveBeenLastCalledWith({
      block: "end",
      behavior: "smooth",
    });
  });

  it("shows an animated thinking indicator while agents are working", () => {
    render(
      <AgentChatPanel
        messages={messages}
        pendingQuote={null}
        isThinking={true}
        onClearQuote={() => undefined}
        onSendMessage={() => undefined}
      />,
    );

    expect(screen.getByText("思考中")).toBeTruthy();
    expect(screen.getAllByTestId("thinking-dot")).toHaveLength(3);
  });

  it("shows revision diff hunks inside the chat stream and routes decisions", () => {
    const onAcceptRevisionHunk = vi.fn();
    const onRevertRevisionHunk = vi.fn();

    render(
      <AgentChatPanel
        messages={messages}
        pendingQuote={null}
        isThinking={false}
        revisionDiffHunks={revisionHunks}
        onAcceptRevisionHunk={onAcceptRevisionHunk}
        onRevertRevisionHunk={onRevertRevisionHunk}
        onClearQuote={() => undefined}
        onSendMessage={() => undefined}
      />,
    );

    expect(screen.getByText("返修 Diff")).toBeTruthy();
    expect(
      screen.getByText((_, element) => element?.textContent === "+ 林越已经没有退路。"),
    ).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "确认此段" }));
    fireEvent.click(screen.getByRole("button", { name: "回退此段" }));

    expect(onAcceptRevisionHunk).toHaveBeenCalledWith("hunk-chat-1");
    expect(onRevertRevisionHunk).toHaveBeenCalledWith("hunk-chat-1");
  });

  it("shows message skeletons while chat history is loading", () => {
    render(
      <AgentChatPanel
        messages={[]}
        pendingQuote={null}
        isThinking={false}
        isLoadingMessages
        onClearQuote={() => undefined}
        onSendMessage={() => undefined}
      />,
    );

    expect(screen.getByRole("status").textContent).toContain("消息加载中");
    expect(screen.getAllByTestId("message-skeleton-bubble")).toHaveLength(3);
    expect(screen.queryByText("我会先锁定本章意图。")).toBeNull();
  });

  it("shows a welcome empty state before any chat message exists", () => {
    render(
      <AgentChatPanel
        messages={[]}
        pendingQuote={null}
        isThinking={false}
        onClearQuote={() => undefined}
        onSendMessage={() => undefined}
      />,
    );

    expect(screen.getByText("欢迎进入 Agent 群聊")).toBeTruthy();
    expect(screen.getByText("可以直接描述本章意图，或用 /outline 展开大纲、/revise 发起返修。")).toBeTruthy();
    expect(screen.queryByTestId("message-skeleton-bubble")).toBeNull();
  });
});
