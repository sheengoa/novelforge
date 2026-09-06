import { memo, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";

import { AgentRosterPopover } from "./AgentRosterPopover";
import { RevisionDiffPanel, type RevisionDiffHunk } from "./RevisionDiffPanel";
import type { AgentStatus } from "./AgentStatusIndicator";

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
  timestamp?: string;
  quote?: AgentQuote;
  command?: string | null;
  questions?: string[];
  quickReplies?: string[];
};
export type SendAgentMessagePayload = {
  text: string;
  quote: QuoteRef | null;
  command?: string | null;
};
export type AgentQuickReply = { id: string; label: string; value: string };
export type AgentDecisionCard = {
  id: string;
  title: string;
  body: string;
  agent_kind: string;
  actions: Array<{ id: string; action: string; label: string; tone: string }>;
};
export type NovelStartMode =
  "from_scratch" | "continue_existing" | "import_material";
export type SetupMode = "focused" | "detailed";

const noop = () => undefined;

type AgentChatPanelProps = {
  novelTitle?: string | null;
  chapterTitle?: string | null;
  hideTimestamps?: boolean;
  agents?: AgentStatus[];
  messages: AgentMessage[];
  pendingQuote: QuoteRef | null;
  isThinking: boolean;
  isLoadingMessages?: boolean;
  quickReplies?: AgentQuickReply[];
  decisionCards?: AgentDecisionCard[];
  onDecisionAction?: (cardId: string, actionId: string, action: string) => void;
  decisionMode?: string | null;
  decisionPending?: boolean;
  pendingDecisionActionId?: string | null;
  activeAgent?: string | null;
  activeOperation?: string | null;
  jobStatus?: string | null;
  startChoice?: NovelStartMode | null;
  setupChoice?: SetupMode | null;
  setupChoiceSelected?: boolean;
  onStartChoiceSelect?: (choice: NovelStartMode) => void;
  onSetupChoiceSelect?: (choice: SetupMode) => void;
  revisionDiffHunks?: RevisionDiffHunk[];
  onAcceptRevisionHunk?: (hunkId: string, afterOverride?: string) => void;
  onRevertRevisionHunk?: (hunkId: string) => void;
  onClearQuote: () => void;
  onSendMessage: (payload: SendAgentMessagePayload) => void;
};

function quoteText(quote: AgentQuote) {
  return typeof quote === "string" ? quote : quote.text;
}
function displayName(role: string) {
  return role.toLowerCase() === "user" || role.toLowerCase() === "me"
    ? "我"
    : "Director";
}
function parseMessageInput(value: string) {
  const text = value.trim();
  if (!text.startsWith("/")) return { text, command: null };
  const [command = "", ...rest] = text.split(/\s+/);
  return { text: rest.join(" ").trim() || text, command };
}
function sanitizeChoices(
  values: string[] | undefined,
  max: number,
  maxLength: number,
) {
  const seen = new Set<string>();
  return (values ?? [])
    .map((value) => value.trim())
    .filter((value) => {
      if (!value || value.length > maxLength || seen.has(value)) return false;
      seen.add(value);
      return true;
    })
    .slice(0, max);
}
function splitMessageBody(message: AgentMessage) {
  if (message.role.toLowerCase() === "user" || message.text.trim().length < 140)
    return [message.text];
  const paragraphs = message.text
    .split(/\n{2,}/)
    .map((part) => part.trim())
    .filter(Boolean);
  if (paragraphs.length > 1) return paragraphs;
  const sentences = message.text
    .split(/(?<=[。！？!?])\s*/u)
    .map((part) => part.trim())
    .filter(Boolean);
  if (sentences.length < 3) return [message.text];
  const groups: string[] = [];
  const groupSize = Math.ceil(sentences.length / 3);
  for (let index = 0; index < sentences.length; index += groupSize)
    groups.push(sentences.slice(index, index + groupSize).join(""));
  return groups;
}
function visibleMessages(messages: AgentMessage[]) {
  // PERF-12：key 使用稳定 id（消息 id 已含分段序号）；对潜在重复的源 id
  // 追加后缀保证唯一，避免 index key 导致的气泡失稳重挂载。
  const seenIds = new Set<string>();
  return messages
    .filter(
      (message) =>
        !(
          message.role.toLowerCase() === "user" &&
          message.text.startsWith("请替我决定当前这项选择并继续推进。")
        ),
    )
    .flatMap((message) => {
      const parts = splitMessageBody(message);
      return parts.map((text, index) => {
        let partId = `${message.id}-part-${index}`;
        while (seenIds.has(partId)) {
          partId = `${partId}~`;
        }
        seenIds.add(partId);
        return {
          message: { ...message, id: partId, text },
          sourceId: message.id,
          isLastPart: index === parts.length - 1,
        };
      });
    });
}

const MessageBubble = memo(function MessageBubble({
  message,
  hideTimestamp,
  showQuickReplies,
  quickRepliesDisabled,
  onQuickReply,
}: {
  message: AgentMessage;
  hideTimestamp: boolean;
  showQuickReplies: boolean;
  quickRepliesDisabled: boolean;
  onQuickReply: (reply: string) => void;
}) {
  const isUser = message.role.toLowerCase() === "user";
  const quickReplies =
    showQuickReplies && !isUser
      ? sanitizeChoices(message.quickReplies, 6, 24)
      : [];
  const questions = isUser ? [] : sanitizeChoices(message.questions, 3, 96);
  return (
    <article
      className={["flex gap-3", isUser ? "flex-row-reverse" : ""].join(" ")}
    >
      <span
        className={[
          "grid h-8 w-8 shrink-0 place-items-center rounded-full text-xs font-bold text-white",
          isUser ? "bg-[#8a8792]" : "bg-[#8f4d4f]",
        ].join(" ")}
      >
        {isUser ? "我" : "编"}
      </span>
      <div className={["max-w-[88%]", isUser ? "text-right" : ""].join(" ")}>
        <div className="mb-1 flex items-center gap-2 text-[11px] text-text-tertiary">
          <span className="font-semibold text-text-secondary">
            {displayName(message.role)}
          </span>
          {!hideTimestamp && message.timestamp ? <span>{message.timestamp}</span> : null}
        </div>
        <div
          className={[
            "rounded-[14px] border px-3.5 py-3 text-sm leading-6 shadow-[inset_0_1px_0_rgba(255,255,255,0.035)]",
            isUser
              ? "rounded-tr-[4px] border-white/[0.09] bg-white/[0.055] text-text-primary"
              : "rounded-tl-[4px] border-white/[0.07] bg-white/[0.025] text-text-secondary",
          ].join(" ")}
        >
          {message.quote ? (
            <blockquote className="mb-2 rounded-[10px] border border-dashed border-white/[0.1] bg-black/20 px-3 py-2 text-xs leading-5 text-text-tertiary">
              {quoteText(message.quote)}
            </blockquote>
          ) : null}
          {message.text}
          {quickReplies.length > 0 ? (
            <div
              data-testid="agent-message-quick-replies"
              className="mt-3 grid grid-cols-1 gap-2 border-t border-white/[0.08] pt-3"
            >
              {quickReplies.map((reply) => (
                <button
                  key={reply}
                  type="button"
                  data-testid="agent-message-quick-reply"
                  disabled={quickRepliesDisabled}
                  onClick={() => onQuickReply(reply)}
                  className="rounded-[12px] border border-white/[0.07] bg-white/[0.018] px-3 py-2 text-left text-xs font-semibold leading-5 text-text-secondary transition hover:border-white/[0.14] hover:bg-white/[0.04] disabled:cursor-not-allowed disabled:opacity-60"
                >
                  {reply}
                </button>
              ))}
            </div>
          ) : null}
          {questions.length > 0 ? (
            <div
              data-testid="agent-message-questions"
              className="mt-3 border-t border-white/[0.08] pt-3"
            >
              <p className="text-xs leading-5 text-text-tertiary">
                接下来需要你补充：{questions.join("；")}
              </p>
            </div>
          ) : null}
        </div>
      </div>
    </article>
  );
});

function OpeningChoiceShell({
  stage,
  testId,
  children,
  isExiting = false,
}: {
  stage: string;
  testId: string;
  children: ReactNode;
  isExiting?: boolean;
}) {
  return (
    <article
      data-testid={testId}
      className={[
        "flex gap-3 transition duration-300 ease-out",
        isExiting ? "-translate-y-1 opacity-0" : "translate-y-0 opacity-100",
      ].join(" ")}
    >
      <span className="grid h-8 w-8 shrink-0 place-items-center rounded-full bg-[#8f4d4f] text-xs font-bold text-white">
        编
      </span>
      <div className="max-w-[88%]">
        <div className="mb-1 flex items-center gap-2 text-[11px] text-text-tertiary">
          <span className="font-semibold text-text-secondary">Director</span>
          <span>{stage}</span>
        </div>
        <div className="rounded-[14px] rounded-tl-[4px] border border-white/[0.07] bg-white/[0.025] px-3.5 py-3 text-sm leading-6 text-text-secondary shadow-[inset_0_1px_0_rgba(255,255,255,0.035)]">
          {children}
        </div>
      </div>
    </article>
  );
}
function ChoiceButton({
  testId,
  title,
  description,
  disabled,
  onClick,
}: {
  testId: string;
  title: string;
  description: string;
  disabled: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      data-testid={testId}
      disabled={disabled}
      onClick={onClick}
      className={[
        "rounded-[12px] border border-white/[0.07] bg-white/[0.018] px-3 py-2 text-left transition hover:border-white/[0.14] hover:bg-white/[0.04]",
        disabled ? "cursor-not-allowed opacity-60" : "",
      ].join(" ")}
    >
      <span className="block text-xs font-semibold text-text-secondary">
        {title}
      </span>
      <span className="mt-1 block text-[11px] leading-4 text-text-tertiary">
        {description}
      </span>
    </button>
  );
}
function OpeningStartMessage({
  disabled,
  onSelect,
}: {
  disabled: boolean;
  onSelect: (choice: NovelStartMode) => void;
}) {
  return (
    <OpeningChoiceShell stage="如何开始" testId="start-choice-message">
      <p>这本书你想怎么开始？</p>
      <div
        data-testid="start-choice-actions"
        className="mt-3 grid grid-cols-1 gap-2"
      >
        <ChoiceButton
          testId="start-choice-from-scratch"
          title="从零开书"
          description="从题材、主角和核心冲突开始搭建"
          disabled={disabled}
          onClick={() => onSelect("from_scratch")}
        />
        <ChoiceButton
          testId="start-choice-continue-existing"
          title="续写已有内容"
          description="基于已有正文继续规划和写作"
          disabled={disabled}
          onClick={() => onSelect("continue_existing")}
        />
        <ChoiceButton
          testId="start-choice-import-material"
          title="导入设定或章节"
          description="先整理已有设定、章节或素材"
          disabled={disabled}
          onClick={() => onSelect("import_material")}
        />
      </div>
    </OpeningChoiceShell>
  );
}
function OpeningSetupMessage({
  disabled,
  isExiting,
  onSelect,
}: {
  disabled: boolean;
  isExiting: boolean;
  onSelect: (choice: SetupMode) => void;
}) {
  return (
    <OpeningChoiceShell
      stage="开书准备"
      testId="setup-choice-message"
      isExiting={isExiting}
    >
      <p>开书前我先确认沟通节奏：你想先抓重点，还是把设定拆细聊清楚？</p>
      <div
        data-testid="setup-choice-actions"
        className={[
          "mt-3 grid grid-cols-1 gap-2 overflow-hidden transition-[max-height,opacity,transform,margin] duration-300 ease-out sm:grid-cols-2",
          isExiting
            ? "mt-0 max-h-0 -translate-y-1 opacity-0"
            : "max-h-44 opacity-100",
        ].join(" ")}
      >
        <ChoiceButton
          testId="setup-choice-focused"
          title="重点沟通"
          description="先定题材、主角和核心冲突"
          disabled={disabled}
          onClick={() => onSelect("focused")}
        />
        <ChoiceButton
          testId="setup-choice-detailed"
          title="详细沟通"
          description="逐项拆世界观、人设和剧情线"
          disabled={disabled}
          onClick={() => onSelect("detailed")}
        />
      </div>
    </OpeningChoiceShell>
  );
}

export const AgentChatPanel = memo(function AgentChatPanel({
  agents = [],
  messages,
  hideTimestamps = false,
  pendingQuote,
  isThinking,
  isLoadingMessages = false,
  quickReplies = [],
  decisionCards = [],
  onDecisionAction,
  decisionMode = null,
  decisionPending = false,
  pendingDecisionActionId = null,
  activeAgent = null,
  activeOperation = null,
  jobStatus = null,
  startChoice = null,
  setupChoiceSelected = false,
  onStartChoiceSelect,
  onSetupChoiceSelect,
  revisionDiffHunks = [],
  onAcceptRevisionHunk = noop,
  onRevertRevisionHunk = noop,
  onClearQuote,
  onSendMessage,
}: AgentChatPanelProps) {
  const [input, setInput] = useState("");
  const [rosterOpen, setRosterOpen] = useState(false);
  const [exitingSetupChoice, setExitingSetupChoice] =
    useState<SetupMode | null>(null);
  const endRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  // PERF-12：过滤 + 正文分段只在消息列表变化时重算，不随面板每渲染全量正则切分。
  const messageParts = useMemo(() => visibleMessages(messages), [messages]);
  const latestAgentMessageId = useMemo(
    () =>
      [...messages]
        .reverse()
        .find((message) => message.role.toLowerCase() !== "user")?.id,
    [messages],
  );
  const agentExecutionPending =
    isThinking || jobStatus === "queued" || jobStatus === "running";
  const openingFlowEnabled = onStartChoiceSelect !== undefined;
  const openingInputHint =
    startChoice === null
      ? "请先选择开书方式。"
      : startChoice === "from_scratch" && !setupChoiceSelected
        ? "请先选择沟通方式。"
        : startChoice === "continue_existing"
          ? "输入前文摘要或粘贴已有章节"
          : startChoice === "import_material"
            ? "粘贴设定、片段或章节材料"
            : "输入指令或与 Agent 讨论";
  const blockedByOpeningFlow =
    openingFlowEnabled &&
    (startChoice === null ||
      (startChoice === "from_scratch" && !setupChoiceSelected));
  const inputDisabled =
    agentExecutionPending || decisionPending || blockedByOpeningFlow;
  const textInputDisabled = agentExecutionPending || decisionPending;
  const setupRequirementText =
    startChoice === null
      ? "请先选择开书方式"
      : !setupChoiceSelected
        ? "请先选择沟通方式"
        : "";
  const latestMessage = messages[messages.length - 1];
  const showMessageChoices =
    !inputDisabled &&
    latestMessage &&
    latestMessage.role.toLowerCase() !== "user" &&
    (sanitizeChoices(latestMessage.quickReplies, 6, 24).length > 0 ||
      sanitizeChoices(latestMessage.questions, 3, 96).length > 0);
  useEffect(() => {
    if (messages.some((message) => message.role.toLowerCase() === "user"))
      endRef.current?.scrollIntoView?.({ block: "end", behavior: "smooth" });
  }, [messages.length, isThinking]);
  // 传给 memo 化 MessageBubble 的回调保持稳定引用（PERF-12）。
  const submitMessage = useCallback(() => {
    const parsed = parseMessageInput(input);
    if (!parsed.text || inputDisabled) return;
    onSendMessage({
      text: parsed.text,
      quote: pendingQuote,
      command: parsed.command,
    });
    setInput("");
  }, [input, inputDisabled, onSendMessage, pendingQuote]);
  const submitQuickReply = useCallback(
    (reply: string) => {
      if (!reply.trim() || inputDisabled) return;
      onSendMessage({ text: reply.trim(), quote: pendingQuote, command: null });
      setInput("");
    },
    [inputDisabled, onSendMessage, pendingQuote],
  );
  function selectSetupChoice(choice: SetupMode) {
    if (setupChoiceSelected || exitingSetupChoice) return;
    setExitingSetupChoice(choice);
    onSetupChoiceSelect?.(choice);
    window.setTimeout(() => setExitingSetupChoice(null), 420);
  }
  return (
    <section
      data-testid="agent-chat-panel"
      className="flex h-full min-h-0 flex-col overflow-hidden rounded-[18px] border border-white/[0.08] bg-[linear-gradient(180deg,rgba(255,255,255,0.036),rgba(255,255,255,0.012)),rgba(3,7,9,0.86)] shadow-[0_32px_110px_rgba(0,0,0,0.28),inset_0_1px_0_rgba(255,255,255,0.05)]"
    >
      <header className="flex items-center justify-between gap-3 border-b border-white/[0.08] px-4 py-3">
        <div className="min-w-0">
          <h2 className="flex items-center gap-2 text-sm font-semibold text-text-primary">
            <span className="h-1.5 w-1.5 rounded-full bg-text-accent shadow-[0_0_16px_rgba(220,232,237,0.24)]" />
            Director 对话
          </h2>
          <p className="mt-1 text-xs text-text-tertiary">
            Director 统一沟通，内部 Agent 负责执行
          </p>
          {decisionMode ? (
            <p
              data-testid="decision-mode-status"
              className="mt-2 inline-flex rounded-full border border-white/[0.08] bg-white/[0.018] px-2.5 py-1 text-[11px] text-text-tertiary"
            >
              决策方式：
              {decisionMode === "auto_progress"
                ? "后续全由你决策"
                : decisionMode === "ask_each_time"
                  ? "逐项确认"
                  : "关键节点再问我"}
            </p>
          ) : null}
          {jobStatus && ["queued", "running", "blocked"].includes(jobStatus) ? (
            <p
              data-testid="agent-execution-status"
              className="mt-2 flex items-center gap-2 text-[11px] text-text-secondary"
            >
              <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-text-accent" />
              {jobStatus === "queued"
                ? "任务已排队"
                : jobStatus === "blocked"
                  ? "等待确认"
                  : "正在执行"}
              {activeAgent ? ` · ${activeAgent}` : ""}
              {activeOperation ? ` · ${activeOperation}` : ""}
            </p>
          ) : isThinking ? (
            <p
              data-testid="agent-execution-status"
              className="mt-2 flex items-center gap-2 text-[11px] text-text-secondary"
            >
              <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-text-accent" />
              正在执行 · 等待下一阶段
            </p>
          ) : null}
        </div>
        <div className="relative shrink-0">
          <button
            type="button"
            onClick={() => setRosterOpen(true)}
            className="rounded-full border border-white/[0.08] bg-white/[0.018] px-3 py-1.5 text-xs font-semibold text-text-tertiary transition hover:border-white/[0.16] hover:bg-white/[0.035] hover:text-text-primary"
          >
            内部协作
          </button>
          {rosterOpen ? (
            <>
              <button
                type="button"
                aria-label="关闭 Agent 状态面板"
                className="fixed inset-0 z-30 cursor-default"
                onPointerDown={() => setRosterOpen(false)}
              />
              <AgentRosterPopover
                agents={agents}
                onClose={() => setRosterOpen(false)}
              />
            </>
          ) : null}
        </div>
      </header>
      <div
        className="min-h-0 flex-1 space-y-3 overflow-auto px-4 py-4"
        data-lenis-prevent
      >
        {isLoadingMessages ? (
          <div role="status" className="space-y-3" aria-label="消息">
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
        ) : (
          messageParts.map(
            ({ message, sourceId, isLastPart }) => (
              <MessageBubble
                key={message.id}
                message={message}
                hideTimestamp={hideTimestamps}
                showQuickReplies={Boolean(
                  showMessageChoices &&
                  sourceId === latestAgentMessageId &&
                  isLastPart,
                )}
                quickRepliesDisabled={inputDisabled}
                onQuickReply={submitQuickReply}
              />
            ),
          )
        )}
        {!isLoadingMessages && revisionDiffHunks.length > 0 ? (
          <RevisionDiffPanel
            hunks={revisionDiffHunks}
            onAccept={onAcceptRevisionHunk}
            onRevert={onRevertRevisionHunk}
          />
        ) : null}
        {isThinking ? (
          <div data-testid="agent-typing-indicator" className="flex gap-3">
            <span className="grid h-8 w-8 shrink-0 place-items-center rounded-full bg-[#8f4d4f] text-xs font-bold text-white">
              编
            </span>
            <div className="max-w-[88%]">
              <div className="mb-1 flex items-center gap-2 text-[11px] text-text-tertiary">
                <span className="font-semibold text-text-secondary">
                  Director
                </span>
                <span>正在输入</span>
              </div>
              <div className="rounded-[14px] rounded-tl-[4px] border border-white/[0.07] bg-white/[0.025] px-3.5 py-3 text-sm leading-6 text-text-secondary">
                <span className="inline-flex items-center gap-1.5">
                  <span>
                    {jobStatus === "running"
                      ? "Director 正在执行当前任务"
                      : "思考中"}
                  </span>
                  <span className="inline-flex gap-1">
                    <span
                      data-testid="thinking-dot"
                      className="h-1.5 w-1.5 animate-bounce rounded-full bg-text-secondary/70 [animation-delay:-0.2s]"
                    />
                    <span
                      data-testid="thinking-dot"
                      className="h-1.5 w-1.5 animate-bounce rounded-full bg-text-secondary/70 [animation-delay:-0.1s]"
                    />
                    <span
                      data-testid="thinking-dot"
                      className="h-1.5 w-1.5 animate-bounce rounded-full bg-text-secondary/70"
                    />
                  </span>
                </span>
              </div>
            </div>
          </div>
        ) : null}
        {decisionCards.map((card) => (
          <article
            key={card.id}
            data-testid={`decision-card-${card.id}`}
            className="rounded-[14px] border border-white/[0.1] bg-white/[0.035] p-3"
          >
            <p className="text-xs font-semibold text-text-primary">
              {card.title}
            </p>
            <p className="mt-2 whitespace-pre-wrap text-sm leading-6 text-text-secondary">
              {card.body}
            </p>
            <div className="mt-3 grid gap-2 border-t border-white/[0.08] pt-3 sm:flex sm:flex-wrap">
              {card.actions.map((action) => (
                <button
                  key={action.id}
                  type="button"
                  disabled={decisionPending}
                  onClick={() =>
                    onDecisionAction?.(card.id, action.id, action.action)
                  }
                  className={
                    action.tone === "primary"
                      ? "rounded-[10px] bg-text-accent px-3 py-2 text-xs font-semibold text-[#050708] disabled:cursor-not-allowed disabled:opacity-50"
                      : "rounded-[10px] border border-white/[0.1] px-3 py-2 text-xs font-semibold text-text-tertiary hover:border-white/[0.18] hover:text-text-primary disabled:cursor-not-allowed disabled:opacity-50"
                  }
                >
                  {decisionPending && pendingDecisionActionId === action.id
                    ? "正在提交..."
                    : action.label}
                </button>
              ))}
            </div>
          </article>
        ))}
        {!isLoadingMessages && startChoice === null && onStartChoiceSelect ? (
          <OpeningStartMessage
            disabled={agentExecutionPending}
            onSelect={onStartChoiceSelect}
          />
        ) : null}
        {startChoice === "from_scratch" &&
        (!setupChoiceSelected || exitingSetupChoice !== null) &&
        onSetupChoiceSelect ? (
          <OpeningSetupMessage
            disabled={agentExecutionPending || exitingSetupChoice !== null}
            isExiting={exitingSetupChoice !== null}
            onSelect={selectSetupChoice}
          />
        ) : null}
        <div ref={endRef} />
      </div>
      <div className="border-t border-white/[0.08] px-4 py-3">
        {quickReplies.length > 0 ? (
          <div className="mb-3 flex flex-wrap gap-1.5">
            {quickReplies.map((reply) => (
              <button
                key={reply.id}
                type="button"
                disabled={inputDisabled}
                onClick={() => {
                  setInput(reply.value);
                  inputRef.current?.focus();
                }}
                className="rounded-full border border-white/[0.075] bg-white/[0.014] px-3 py-1.5 text-[11px] font-semibold text-text-tertiary transition hover:border-white/[0.16] hover:text-text-primary disabled:cursor-not-allowed disabled:opacity-50"
              >
                {reply.label}
              </button>
            ))}
          </div>
        ) : null}
        {pendingQuote ? (
          <div className="mb-3 grid grid-cols-[3px_minmax(0,1fr)_24px] gap-3 rounded-[13px] border border-white/[0.08] bg-white/[0.022] p-3 text-xs leading-5 text-text-tertiary">
            <span className="rounded-full bg-text-accent/70" />
            <p className="min-w-0 truncate">
              引用返修：{quoteText(pendingQuote)}
            </p>
            <button
              type="button"
              aria-label="清除引用返修"
              onClick={onClearQuote}
              className="grid h-6 w-6 place-items-center rounded-full border border-white/[0.08] text-text-tertiary transition hover:border-white/[0.16] hover:text-text-primary"
            >
              ×
            </button>
          </div>
        ) : null}
        <div className="flex gap-2">
          <input
            ref={inputRef}
            value={input}
            onChange={(event) => setInput(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                submitMessage();
              }
            }}
            placeholder={pendingQuote ? "输入引用返修指令" : openingInputHint}
            disabled={textInputDisabled}
            className="min-w-0 flex-1 rounded-full border border-white/[0.08] bg-black/20 px-4 py-2.5 text-sm text-text-secondary outline-none transition focus:border-white/[0.18]"
          />
          <button
            type="button"
            onClick={submitMessage}
            title={inputDisabled && !isThinking ? setupRequirementText : undefined}
            className="btn-primary h-10 rounded-full px-4 text-xs disabled:cursor-not-allowed disabled:opacity-60"
            disabled={inputDisabled}
          >
            发送
          </button>
        </div>
        {blockedByOpeningFlow ? (
          <p className="mt-2 text-[11px] leading-4 text-text-tertiary">
            {setupRequirementText}。
          </p>
        ) : null}
      </div>
    </section>
  );
});
