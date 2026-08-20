import { Send, Settings2, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import { RevisionDiffPanel, type RevisionDiffHunk } from "./RevisionDiffPanel";

export type QuoteRef = {
  text: string;
  chapter_id?: string | null;
  start_char?: number | null;
  end_char?: number | null;
};

export type AgentQuote = string | QuoteRef;

export type AgentMessage = {
  id: string;
  role: string;
  text: string;
  timestamp: string;
  quote?: AgentQuote;
  command?: string | null;
};

export type SendAgentMessagePayload = {
  text: string;
  quote: QuoteRef | null;
  command?: string | null;
};

export type AgentQuickReply = {
  id: string;
  label: string;
  value: string;
};

type AgentChatPanelProps = {
  novelTitle?: string | null;
  chapterTitle?: string | null;
  onOpenSettings?: () => void;
  messages: AgentMessage[];
  pendingQuote: QuoteRef | null;
  isThinking: boolean;
  isLoadingMessages?: boolean;
  quickReplies?: AgentQuickReply[];
  revisionDiffHunks?: RevisionDiffHunk[];
  onAcceptRevisionHunk?: (hunkId: string, afterOverride?: string) => void;
  onRevertRevisionHunk?: (hunkId: string) => void;
  onClearQuote: () => void;
  onSendMessage: (payload: SendAgentMessagePayload) => void;
};

function AgentAvatar({ role }: { role: string }) {
  return (
    <div
      aria-hidden="true"
      className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full border border-border bg-surface-raised text-xs font-bold text-foreground"
    >
      {role.slice(0, 1).toUpperCase()}
    </div>
  );
}

function quoteText(quote: AgentQuote): string {
  return typeof quote === "string" ? quote : quote.text;
}

function QuoteBlock({ quote }: { quote: AgentQuote }) {
  return (
    <div className="mb-3 rounded-md border border-risk/40 bg-risk/10 px-3 py-2 text-sm leading-6">
      <p className="text-xs font-semibold text-risk-foreground">引用段落</p>
      <p className="mt-1 line-clamp-3 whitespace-pre-wrap text-muted-foreground">
        {quoteText(quote)}
      </p>
    </div>
  );
}

function parseMessageInput(value: string): { text: string; command: string | null } {
  const text = value.trim();
  if (!text.startsWith("/")) {
    return { text, command: null };
  }

  const [command = "", ...rest] = text.split(/\s+/);
  const remainingText = rest.join(" ").trim();

  return {
    text: remainingText || text,
    command,
  };
}

function ThinkingIndicator() {
  return (
    <div className="ml-12 flex items-center gap-2 text-sm font-semibold text-muted-foreground">
      <span>思考中</span>
      <span aria-hidden="true" className="flex items-center gap-1">
        {[0, 1, 2].map((index) => (
          <span
            key={index}
            data-testid="thinking-dot"
            className="h-1.5 w-1.5 animate-pulse rounded-full bg-muted-foreground"
            style={{ animationDelay: `${index * 150}ms` }}
          />
        ))}
      </span>
    </div>
  );
}

function messagesInTimelineOrder(messages: AgentMessage[]): AgentMessage[] {
  return messages
    .map((message, index) => ({ message, index }))
    .sort((left, right) => {
      const timestampOrder = left.message.timestamp.localeCompare(right.message.timestamp);
      return timestampOrder === 0 ? left.index - right.index : timestampOrder;
    })
    .map((entry) => entry.message);
}

function MessageSkeletons() {
  return (
    <div role="status" className="space-y-4" aria-label="消息">
      <span className="sr-only">消息加载中</span>
      {[0, 1, 2].map((index) => (
        <div key={index} className="flex gap-3">
          <div
            aria-hidden="true"
            className="h-9 w-9 shrink-0 animate-pulse rounded-md bg-muted"
          />
          <div
            data-testid="message-skeleton-bubble"
            className="min-w-0 flex-1 rounded-md border border-border bg-background p-3"
          >
            <div className="h-3 w-24 animate-pulse rounded-full bg-muted" />
            <div className="mt-3 h-4 w-full animate-pulse rounded-full bg-muted" />
            <div className="mt-2 h-4 w-2/3 animate-pulse rounded-full bg-muted" />
          </div>
        </div>
      ))}
    </div>
  );
}

function EmptyChatState() {
  return (
    <div className="rounded-md border border-dashed border-border bg-background px-4 py-5 text-sm">
      <p className="font-semibold text-foreground">欢迎进入 Agent 群聊</p>
      <p className="mt-2 leading-6 text-muted-foreground">
        可以直接描述本章意图，或用 /outline 展开大纲、/revise 发起返修。
      </p>
    </div>
  );
}

export function AgentChatPanel({
  novelTitle = null,
  chapterTitle = null,
  onOpenSettings,
  messages,
  pendingQuote,
  isThinking,
  isLoadingMessages = false,
  quickReplies = [],
  revisionDiffHunks = [],
  onAcceptRevisionHunk = () => undefined,
  onRevertRevisionHunk = () => undefined,
  onClearQuote,
  onSendMessage,
}: AgentChatPanelProps) {
  const [input, setInput] = useState("");
  const endRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  const timelineMessages = useMemo(() => messagesInTimelineOrder(messages), [messages]);

  useEffect(() => {
    endRef.current?.scrollIntoView?.({ block: "end", behavior: "smooth" });
  }, [messages.length, isThinking]);

  function submitMessage() {
    const { text, command } = parseMessageInput(input);

    if (!text) {
      return;
    }

    onSendMessage({ text, quote: pendingQuote, command });
    setInput("");
  }

  return (
    <section className="flex min-h-[560px] flex-col border-b border-border bg-surface font-sans lg:border-b-0 lg:border-r">
      <div className="border-b border-border px-4 py-4 sm:px-5">
        <div className="flex items-center gap-2">
          <span aria-hidden="true" className="h-1.5 w-1.5 rounded-full bg-accent" />
          <p className="text-base font-semibold">Director 对话</p>
        </div>
        <div className="mt-1 flex items-start justify-between gap-3">
          <div>
            <h2 className="text-sm font-normal text-muted-foreground">群聊协作 · Director 统一沟通，内部 Agent 负责执行</h2>
            {novelTitle ? <p className="sr-only">{novelTitle}</p> : null}
          </div>
          {onOpenSettings ? (
            <button
              type="button"
              aria-label="打开工作台设置"
              onClick={onOpenSettings}
              className="focus-ring flex h-8 w-8 shrink-0 items-center justify-center rounded-md border border-border text-muted-foreground hover:bg-surface-raised hover:text-foreground"
            >
              <Settings2 aria-hidden="true" className="h-4 w-4" />
            </button>
          ) : null}
        </div>
        {chapterTitle ? (
          <p className="mt-2 text-xs text-muted-foreground">当前章节：{chapterTitle}</p>
        ) : null}
      </div>

      <div className="flex-1 space-y-4 overflow-y-auto px-4 py-4 sm:px-5">
        {isLoadingMessages ? (
          <MessageSkeletons />
        ) : messages.length === 0 ? (
          <EmptyChatState />
        ) : (
          timelineMessages.map((message) => (
            <article
              key={message.id}
              data-testid={`agent-message-${message.id}`}
              className="flex animate-[message-slide-in_180ms_ease-out] gap-3"
            >
              <AgentAvatar role={message.role} />
              <div className="min-w-0 flex-1">
                <div className="flex items-baseline gap-2">
                  <p className="text-sm font-semibold">{message.role}</p>
                  <time className="text-xs text-muted-foreground">{message.timestamp}</time>
                </div>
                <div className="mt-2 rounded-xl border border-border bg-background p-3">
                  {message.quote ? <QuoteBlock quote={message.quote} /> : null}
                  <p className="whitespace-pre-wrap text-sm leading-6">{message.text}</p>
                </div>
              </div>
            </article>
          ))
        )}

        {!isLoadingMessages && revisionDiffHunks.length > 0 ? (
          <RevisionDiffPanel
            hunks={revisionDiffHunks}
            onAccept={onAcceptRevisionHunk}
            onRevert={onRevertRevisionHunk}
          />
        ) : null}

        {isThinking ? (
          <ThinkingIndicator />
        ) : null}
        <div ref={endRef} aria-hidden="true" />
      </div>

      <div className="border-t border-border p-4">
        {quickReplies.length > 0 ? (
          <div className="mb-3 flex flex-wrap gap-2" aria-label="快捷输入">
            {quickReplies.map((reply) => (
              <button
                key={reply.id}
                type="button"
                onClick={() => {
                  setInput(reply.value);
                  inputRef.current?.focus();
                }}
                className="focus-ring rounded-full border border-border bg-surface-raised px-3 py-1.5 text-xs font-semibold text-muted-foreground hover:bg-accent hover:text-accent-foreground"
              >
                {reply.label}
              </button>
            ))}
          </div>
        ) : null}

        {pendingQuote ? (
          <div className="mb-3 rounded-md border border-risk/40 bg-risk/10 px-3 py-2">
            <div className="flex items-center justify-between gap-3">
              <p className="text-xs font-semibold text-risk-foreground">引用段落</p>
              <button
                type="button"
                aria-label="移除引用"
                onClick={onClearQuote}
                className="focus-ring flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-surface-raised hover:text-foreground"
              >
                <X aria-hidden="true" className="h-4 w-4" />
              </button>
            </div>
            <p className="mt-1 line-clamp-3 max-h-24 overflow-auto whitespace-pre-wrap text-sm leading-6 text-muted-foreground">
              {quoteText(pendingQuote)}
            </p>
          </div>
        ) : null}

        <div className="flex gap-2">
          <label htmlFor="agent-chat-input" className="sr-only">
            群聊输入
          </label>
          <textarea
            ref={inputRef}
            id="agent-chat-input"
            aria-label="群聊输入"
            value={input}
            onChange={(event) => setInput(event.target.value)}
            onKeyDown={(event) => {
              if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
                event.preventDefault();
                submitMessage();
              }
            }}
            placeholder="输入指令或与 Agent 讨论"
            className="focus-ring min-h-12 flex-1 resize-none rounded-[22px] border border-border bg-background px-4 py-3 text-sm leading-6"
          />
          <button
            type="button"
            aria-label="发送"
            onClick={submitMessage}
            className="focus-ring flex h-12 w-12 shrink-0 items-center justify-center rounded-full bg-accent text-accent-foreground disabled:cursor-not-allowed disabled:opacity-50"
            disabled={!input.trim()}
          >
            <Send aria-hidden="true" className="h-4 w-4" />
          </button>
        </div>
      </div>
    </section>
  );
}
