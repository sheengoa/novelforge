import {
  type CSSProperties,
  type ReactNode,
  memo,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { Network, Plus, Trash2, Upload } from "lucide-react";

import {
  AgentChatPanel,
  type AgentQuickReply,
  type AgentMessage,
  type AgentDecisionCard,
  type QuoteRef,
  type SendAgentMessagePayload,
} from "./AgentChatPanel";
import type { NovelStartMode, SetupMode } from "./AgentChatPanel";
import type { AgentStatus } from "./AgentStatusIndicator";
import {
  StreamingManuscriptPanel,
  type ManuscriptAnnotation,
  type RelatedWorldRule,
} from "./StreamingManuscriptPanel";
import { RevisionDiffPanel, type RevisionDiffHunk } from "./RevisionDiffPanel";
import { PanelErrorBoundary } from "../app/PageErrorBoundary";
import { formatStatus, useI18n } from "../i18n";

export type { AgentMessage, SendAgentMessagePayload } from "./AgentChatPanel";
export type { AgentQuickReply } from "./AgentChatPanel";
export type { AgentDecisionCard } from "./AgentChatPanel";
export type { NovelStartMode, SetupMode } from "./AgentChatPanel";
export type { AgentStatus } from "./AgentStatusIndicator";
export type {
  ManuscriptAnnotation,
  RelatedWorldRule,
} from "./StreamingManuscriptPanel";
export type { RevisionDiffHunk } from "./RevisionDiffPanel";

type GenerationInterruption = {
  reason: string;
  position: number;
};

export type WorkbenchOutlineNode = {
  id: string;
  title: string;
  summary?: string;
  status?: string;
  children?: WorkbenchOutlineNode[];
};

export type WorkbenchHook = {
  id: string;
  description: string;
  status?: string;
};

export type WorkbenchCharacter = {
  id: string;
  name: string;
  role?: string;
  status?: string;
  relationships?: WorkbenchCharacterRelationship[];
};

export type WorkbenchCharacterRelationship = {
  target: string;
  type?: string;
  description?: string;
};

export type WorkbenchChapter = {
  id: string;
  index?: number;
  title: string;
  status?: string;
  content?: string | null;
};

type SeriesWorkbenchProps = {
  novelTitle?: string | null;
  chapterTitle: string;
  chapterId?: string | null;
  /**
   * 非流式回退正文（章节预览/草稿合并值），变化频率低。
   * 流式正文不再通过 props 传递，由 StreamingManuscriptPanel 直连 sessionStore（PERF-09）。
   */
  fallbackText?: string;
  /**
   * 当前正文非空白字符数：用于头部字数展示与默认工作区 tab 推导，
   * 由 Editor 在低频渲染时机（流式开始/结束等）以 getState 快照计算。
   */
  manuscriptCharCount?: number;
  annotations: ManuscriptAnnotation[];
  messages: AgentMessage[];
  agents: AgentStatus[];
  wordCountTarget: {
    min: number;
    max: number;
  };
  chapters?: WorkbenchChapter[];
  onSelectChapter?: (chapterId: string) => void;
  /** BIZ-07：章节管理操作。由 Editor 注入实际请求与状态更新。 */
  onCreateChapter?: () => void;
  onPublishChapterSnapshot?: (chapterId: string) => void;
  onDeleteChapter?: (chapterId: string) => void;
  /** 进行中的章节操作（用于禁用对应按钮，避免重复提交）。 */
  chapterActionPending?: "create" | "publish" | "delete" | null;
  onUpdateWordCountTarget?: (
    chapterId: string,
    target: { min: number; max: number },
  ) => Promise<void> | void;
  outlineNodes?: WorkbenchOutlineNode[];
  hooks?: WorkbenchHook[];
  characters?: WorkbenchCharacter[];
  relatedWorldRules?: RelatedWorldRule[];
  dossier?: Record<string, unknown>;
  context?: Record<string, unknown>;
  revisionDiffHunks?: RevisionDiffHunk[];
  interruption?: GenerationInterruption | null;
  isMessagesLoading?: boolean;
  isManuscriptLoading?: boolean;
  isManuscriptStreaming?: boolean;
  quickReplies?: AgentQuickReply[];
  decisionCards?: AgentDecisionCard[];
  onDecisionAction?: (cardId: string, actionId: string, action: string) => void;
  decisionMode?: string | null;
  decisionPending?: boolean;
  pendingDecisionActionId?: string | null;
  workflowStage?: string;
  chapterPlanStatus?: string | null;
  revisionPendingCount?: number;
  activeAgent?: string | null;
  activeOperation?: string | null;
  jobStatus?: string | null;
  startChoice?: NovelStartMode | null;
  setupChoice?: SetupMode | null;
  setupChoiceSelected?: boolean;
  onStartChoiceSelect?: (choice: NovelStartMode) => void;
  onSetupChoiceSelect?: (choice: SetupMode) => void;
  onActiveTabChange?: (
    tab: "dossier" | "chapter" | "writing" | "revision",
  ) => void;
  onSendMessage: (payload: SendAgentMessagePayload) => void;
  onAcceptRevisionHunk?: (hunkId: string, afterOverride?: string) => void;
  onRevertRevisionHunk?: (hunkId: string) => void;
};

const SPLIT_STORAGE_KEY = "novelforge.workbench.splitPercent";
const DEFAULT_SPLIT_PERCENT = 30;
const MIN_SPLIT_PERCENT = 30;
const MAX_SPLIT_PERCENT = 60;

const noop = () => undefined;

function defaultWorkspaceTab({
  workflowStage,
  dossier,
  chapterPlanStatus,
  hasManuscriptText,
  revisionPendingCount,
}: {
  workflowStage: string;
  dossier: Record<string, unknown>;
  chapterPlanStatus: string | null;
  hasManuscriptText: boolean;
  revisionPendingCount: number;
}): "dossier" | "chapter" | "writing" | "revision" {
  if (workflowStage === "revision_review" && revisionPendingCount > 0) {
    return "revision";
  }
  if (
    dossier.status !== "confirmed" ||
    (workflowStage === "setup_dossier" && chapterPlanStatus === null)
  ) {
    return "dossier";
  }
  if (chapterPlanStatus !== "confirmed") {
    return "chapter";
  }
  return hasManuscriptText ? "writing" : "chapter";
}

function loadSplitPercent(): number {
  const stored = Number.parseInt(
    window.localStorage.getItem(SPLIT_STORAGE_KEY) ?? "",
    10,
  );

  if (Number.isFinite(stored)) {
    return Math.min(MAX_SPLIT_PERCENT, Math.max(MIN_SPLIT_PERCENT, stored));
  }

  return DEFAULT_SPLIT_PERCENT;
}

export const SeriesWorkbench = memo(function SeriesWorkbench({
  novelTitle = null,
  chapterTitle,
  chapterId = null,
  fallbackText = "",
  manuscriptCharCount = 0,
  annotations,
  messages,
  agents,
  wordCountTarget,
  chapters = [],
  onSelectChapter,
  onCreateChapter,
  onPublishChapterSnapshot,
  onDeleteChapter,
  chapterActionPending = null,
  onUpdateWordCountTarget,
  outlineNodes = [],
  hooks = [],
  characters = [],
  relatedWorldRules = [],
  dossier = {},
  context = {},
  revisionDiffHunks = [],
  interruption = null,
  isMessagesLoading = false,
  isManuscriptLoading = false,
  isManuscriptStreaming = false,
  quickReplies = [],
  decisionCards = [],
  onDecisionAction,
  decisionMode = null,
  decisionPending = false,
  pendingDecisionActionId = null,
  workflowStage = "setup_dossier",
  chapterPlanStatus = null,
  revisionPendingCount = revisionDiffHunks.filter((hunk) => !hunk.action)
    .length,
  activeAgent = null,
  activeOperation = null,
  jobStatus = null,
  startChoice = null,
  setupChoice = null,
  setupChoiceSelected = false,
  onStartChoiceSelect,
  onSetupChoiceSelect,
  onActiveTabChange,
  onSendMessage,
  onAcceptRevisionHunk = noop,
  onRevertRevisionHunk = noop,
}: SeriesWorkbenchProps) {
  const { language, t } = useI18n();
  const [pendingQuote, setPendingQuote] = useState<QuoteRef | null>(null);
  const hasManuscriptText = manuscriptCharCount > 0;
  const initialTab = defaultWorkspaceTab({
    workflowStage,
    dossier,
    chapterPlanStatus,
    hasManuscriptText,
    revisionPendingCount,
  });
  const [activeTab, setActiveTab] = useState<
    "dossier" | "chapter" | "writing" | "revision"
  >(initialTab);
  function changeActiveTab(
    tab: "dossier" | "chapter" | "writing" | "revision",
  ) {
    setActiveTab(tab);
    onActiveTabChange?.(tab);
  }
  const previousDefaultTab = useRef(initialTab);
  const [splitPercent, setSplitPercent] = useState(loadSplitPercent);
  const [isDraggingSplit, setIsDraggingSplit] = useState(false);
  const [collapsedOutlineNodes, setCollapsedOutlineNodes] = useState<
    Record<string, boolean>
  >({});
  const [closedChapterIds, setClosedChapterIds] = useState<Set<string>>(
    () => new Set(),
  );
  const [wordCountPopoverOpen, setWordCountPopoverOpen] = useState(false);
  const [wordCountTargetDraft, setWordCountTargetDraft] =
    useState(wordCountTarget);
  const targetRange = `${wordCountTarget.min.toLocaleString()}-${wordCountTarget.max.toLocaleString()}`;
  const contextOverview = useMemo(
    () =>
      buildContextOverview({
        context,
        outlineNodes,
        hooks,
        characters,
        relatedWorldRules,
      }),
    [characters, context, hooks, outlineNodes, relatedWorldRules],
  );
  const visibleChapters = chapters.filter(
    (chapter) => !closedChapterIds.has(chapter.id),
  );

  useEffect(() => {
    setWordCountTargetDraft(wordCountTarget);
  }, [wordCountTarget]);

  useEffect(() => {
    const nextDefaultTab = defaultWorkspaceTab({
      workflowStage,
      dossier,
      chapterPlanStatus,
      hasManuscriptText,
      revisionPendingCount,
    });
    if (
      activeTab === previousDefaultTab.current &&
      nextDefaultTab !== activeTab
    ) {
      changeActiveTab(nextDefaultTab);
    }
    previousDefaultTab.current = nextDefaultTab;
  }, [
    activeTab,
    chapterPlanStatus,
    dossier,
    hasManuscriptText,
    revisionPendingCount,
    workflowStage,
  ]);

  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      if (!event.ctrlKey && !event.metaKey) {
        return;
      }

      if (event.key === "1") {
        event.preventDefault();
        changeActiveTab("dossier");
      } else if (event.key === "2") {
        event.preventDefault();
        changeActiveTab("chapter");
      } else if (event.key === "3") {
        event.preventDefault();
        changeActiveTab("writing");
      } else if (event.key === "4") {
        event.preventDefault();
        changeActiveTab("revision");
      }
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, []);

  useEffect(() => {
    if (!isDraggingSplit) {
      return undefined;
    }

    function handlePointerMove(event: PointerEvent) {
      const layout = document.querySelector<HTMLElement>(
        "[data-testid='novel-split-layout']",
      );
      const rect = layout?.getBoundingClientRect();

      if (!rect || rect.width <= 0) {
        return;
      }

      const nextPercent = Math.round(
        ((event.clientX - rect.left) / rect.width) * 100,
      );
      const clampedPercent = Math.min(
        MAX_SPLIT_PERCENT,
        Math.max(MIN_SPLIT_PERCENT, nextPercent),
      );
      setSplitPercent(clampedPercent);
      window.localStorage.setItem(SPLIT_STORAGE_KEY, String(clampedPercent));
    }

    function handlePointerUp() {
      setIsDraggingSplit(false);
    }

    window.addEventListener("pointermove", handlePointerMove);
    window.addEventListener("pointerup", handlePointerUp);
    return () => {
      window.removeEventListener("pointermove", handlePointerMove);
      window.removeEventListener("pointerup", handlePointerUp);
    };
  }, [isDraggingSplit]);

  // 传给 memo 化子组件的回调保持稳定引用（PERF-09）。
  const sendMessage = useCallback(
    (payload: SendAgentMessagePayload) => {
      onSendMessage(payload);
      setPendingQuote(null);
    },
    [onSendMessage],
  );

  const setPendingManuscriptQuote = useCallback(
    (quote: Omit<QuoteRef, "chapter_id">) => {
      setPendingQuote({
        ...quote,
        chapter_id: chapterId,
      });
    },
    [chapterId],
  );

  const clearPendingQuote = useCallback(() => setPendingQuote(null), []);

  async function saveWordCountTarget() {
    const min = Math.max(
      500,
      Math.round(Number(wordCountTargetDraft.min) || 500),
    );
    const max = Math.max(
      500,
      Math.round(Number(wordCountTargetDraft.max) || 500),
    );
    const normalized = { min: Math.min(min, max), max: Math.max(min, max) };
    try {
      if (chapterId) {
        await onUpdateWordCountTarget?.(chapterId, normalized);
      }
      setWordCountPopoverOpen(false);
    } catch {
      // Keep the popover open so the user can retry after a failed save.
    }
  }

  function closeChapter(chapterId: string) {
    if (visibleChapters.length <= 1) return;
    const index = visibleChapters.findIndex(
      (chapter) => chapter.id === chapterId,
    );
    const next = visibleChapters[index + 1] ?? visibleChapters[index - 1];
    setClosedChapterIds((current) => new Set(current).add(chapterId));
    if (next && onSelectChapter) onSelectChapter(next.id);
  }

  function toggleOutlineNode(nodeId: string) {
    setCollapsedOutlineNodes((current) => ({
      ...current,
      [nodeId]: !current[nodeId],
    }));
  }

  // 移动端不再强行切成两个半屏滚动窗（grid-rows-[1fr_1fr]，消息区会被压缩到
  // 几十像素导致 Director 开场消息不可见）：聊天行给足最小高度让消息列表可见，
  // 工作区行按内容自然展开；桌面端 lg 起仍走可拖拽分栏，视觉不变。
  return (
    <div
      data-testid="novel-split-layout"
      data-left-panel="Agent chat"
      data-right-panel="workspace"
      className="grid min-h-0 flex-1 grid-cols-1 grid-rows-[minmax(26rem,auto)_minmax(24rem,auto)] gap-3 lg:grid-rows-none lg:gap-0 lg:[grid-template-columns:var(--novel-split-columns)]"
      style={
        {
          "--novel-split-columns": `${splitPercent}% 8px minmax(0, 1fr)`,
        } as CSSProperties
      }
    >
      <aside className="min-h-0 min-w-0 overflow-hidden">
        {/* BIZ-08：聊天面板单独包一层内层边界，崩溃只降级该面板。 */}
        <PanelErrorBoundary>
          <AgentChatPanel
            messages={messages}
            hideTimestamps
            agents={agents}
            pendingQuote={pendingQuote}
            isThinking={agents.some((agent) => agent.status === "working")}
            isLoadingMessages={isMessagesLoading}
            quickReplies={quickReplies}
            decisionCards={decisionCards}
            onDecisionAction={onDecisionAction}
            decisionMode={decisionMode}
            decisionPending={decisionPending}
            pendingDecisionActionId={pendingDecisionActionId}
            activeAgent={activeAgent}
            activeOperation={activeOperation}
            jobStatus={jobStatus}
            startChoice={startChoice}
            setupChoice={setupChoice}
            setupChoiceSelected={setupChoiceSelected}
            onStartChoiceSelect={onStartChoiceSelect}
            onSetupChoiceSelect={onSetupChoiceSelect}
            onAcceptRevisionHunk={onAcceptRevisionHunk}
            onRevertRevisionHunk={onRevertRevisionHunk}
            onClearQuote={clearPendingQuote}
            onSendMessage={sendMessage}
          />
        </PanelErrorBoundary>
      </aside>
      <button
        type="button"
        aria-label="调整 Agent 群聊与正文 workspace 宽度"
        data-dragging={isDraggingSplit}
        onPointerDown={() => setIsDraggingSplit(true)}
        className="hidden cursor-col-resize rounded-full bg-white/[0.08] transition hover:bg-accent/60 lg:mx-[3.5px] lg:block"
      />
      <section className="min-h-0 min-w-0 overflow-hidden">
        <section
          data-testid="novel-right-workspace"
          data-section={activeTab}
          className="flex h-full min-h-0 flex-col overflow-hidden rounded-[18px] border border-white/[0.08] bg-[linear-gradient(180deg,rgba(255,255,255,0.036),rgba(255,255,255,0.012)),rgba(3,7,9,0.86)] shadow-[0_32px_110px_rgba(0,0,0,0.28),inset_0_1px_0_rgba(255,255,255,0.05)]"
        >
          <header className="flex flex-wrap items-center gap-2 border-b border-white/[0.08] px-4 py-3">
            <nav className="flex min-w-0 flex-wrap items-center gap-1.5">
              {[
                ["dossier", "档案"],
                ["chapter", "章节"],
                ["writing", "写作"],
                ["revision", "修订"],
              ].map(([key, label]) => (
                <button
                  key={key}
                  type="button"
                  aria-pressed={activeTab === key}
                  onClick={() => {
                    changeActiveTab(key as typeof activeTab);
                  }}
                  className={`h-9 rounded-full border px-3.5 text-xs font-semibold transition ${activeTab === key ? "border-white/[0.18] bg-white/[0.09] text-foreground shadow-[inset_0_1px_0_rgba(255,255,255,0.04)]" : "border-white/[0.075] bg-white/[0.016] text-text-tertiary hover:border-white/[0.16] hover:bg-white/[0.035] hover:text-foreground"}`}
                >
                  {label}
                </button>
              ))}
            </nav>
            <div className="relative ml-auto flex items-center gap-3 text-xs text-text-tertiary">
              <button
                type="button"
                data-testid="word-count-target"
                onClick={() => {
                  setWordCountTargetDraft(wordCountTarget);
                  setWordCountPopoverOpen((open) => !open);
                }}
                className="rounded-full px-2 py-1 transition hover:bg-white/[0.045] hover:text-foreground"
              >
                <strong className="font-semibold text-text-secondary">
                  {manuscriptCharCount.toLocaleString()}
                </strong>
                {" / "}
                {targetRange} 字
              </button>
              {wordCountPopoverOpen ? (
                <div
                  data-testid="word-count-popover"
                  className="absolute right-0 top-[calc(100%+8px)] z-30 w-64 rounded-[14px] border border-white/[0.1] bg-[#071013] p-4 text-left shadow-[0_24px_80px_rgba(0,0,0,0.38)]"
                >
                  <label
                    className="block text-xs font-semibold text-foreground"
                    htmlFor="word-min-target"
                  >
                    最低字数
                  </label>
                  <input
                    id="word-min-target"
                    type="number"
                    min={500}
                    max={100000}
                    step={500}
                    value={wordCountTargetDraft.min}
                    onChange={(event) =>
                      setWordCountTargetDraft((current) => ({
                        ...current,
                        min: Number(event.target.value),
                      }))
                    }
                    className="mt-2 h-9 w-full rounded-[8px] border border-white/[0.1] bg-black/20 px-3 text-sm text-foreground outline-none"
                  />
                  <label
                    className="mt-3 block text-xs font-semibold text-foreground"
                    htmlFor="word-max-target"
                  >
                    最高字数
                  </label>
                  <input
                    id="word-max-target"
                    type="number"
                    min={500}
                    max={100000}
                    step={500}
                    value={wordCountTargetDraft.max}
                    onChange={(event) =>
                      setWordCountTargetDraft((current) => ({
                        ...current,
                        max: Number(event.target.value),
                      }))
                    }
                    className="mt-2 h-9 w-full rounded-[8px] border border-white/[0.1] bg-black/20 px-3 text-sm text-foreground outline-none"
                  />
                  <p className="mt-2 text-xs leading-5 text-text-tertiary">
                    默认继承当前章节计划
                  </p>
                  <div className="mt-3 flex justify-end gap-2">
                    <button
                      type="button"
                      onClick={() => setWordCountPopoverOpen(false)}
                      className="h-8 rounded-full border border-white/[0.08] px-3 text-xs"
                    >
                      取消
                    </button>
                    <button
                      type="button"
                      onClick={() => void saveWordCountTarget()}
                      className="h-8 rounded-full bg-accent px-3 text-xs text-accent-foreground"
                    >
                      保存
                    </button>
                  </div>
                </div>
              ) : null}
              <span className="hidden rounded-full border border-white/[0.08] px-2.5 py-1 sm:inline-flex">
                {formatStatus(
                  language,
                  chapters.find((chapter) => chapter.id === chapterId)?.status ?? "draft",
                )}
              </span>
            </div>
          </header>
          {visibleChapters.length > 0 &&
          (activeTab === "chapter" || activeTab === "writing") ? (
            <div
              className="flex gap-2 overflow-x-auto border-b border-white/[0.08] px-4 py-2"
              data-lenis-prevent
            >
              {visibleChapters.map((chapter, index) => {
                const selected = chapter.id === chapterId;
                const label = `第${chapter.index ?? index + 1}章 · ${chapter.title.replace(/^第\d+章\s*[·：:]?\s*/, "")}`;
                return (
                  <div
                    key={chapter.id}
                    data-testid={`chapter-tab-${chapter.id}`}
                    className={`group flex h-9 shrink-0 items-center overflow-hidden rounded-full border text-[11px] font-semibold transition ${selected ? "border-white/[0.18] bg-white/[0.08] text-foreground" : "border-white/[0.07] bg-white/[0.014] text-text-tertiary hover:border-white/[0.14] hover:text-foreground"}`}
                  >
                    <button
                      type="button"
                      onClick={() => onSelectChapter?.(chapter.id)}
                      className="h-full min-w-0 px-3 text-left transition hover:text-foreground"
                    >
                      {label}
                    </button>
                    {/* BIZ-07：每章的发布快照操作，选中常显、悬停显现。 */}
                    {onPublishChapterSnapshot ? (
                      <button
                        type="button"
                        data-testid={`chapter-publish-${chapter.id}`}
                        aria-label={`${t("editor.publishSnapshot")}：${label}`}
                        title={t("editor.publishSnapshot")}
                        disabled={chapterActionPending !== null}
                        onClick={() => onPublishChapterSnapshot?.(chapter.id)}
                        className={`grid h-6 w-6 shrink-0 place-items-center rounded-full transition ${selected ? "text-text-tertiary hover:bg-white/[0.1] hover:text-foreground" : "text-text-tertiary opacity-0 hover:bg-white/[0.08] hover:text-foreground group-hover:opacity-100"} disabled:cursor-not-allowed disabled:opacity-40`}
                      >
                        <Upload aria-hidden="true" className="h-3.5 w-3.5" />
                      </button>
                    ) : null}
                    {/* BIZ-07：删除章节（带 confirm，由 Editor 侧实现）。 */}
                    {onDeleteChapter ? (
                      <button
                        type="button"
                        data-testid={`chapter-delete-${chapter.id}`}
                        aria-label={`${t("editor.deleteChapter")}：${label}`}
                        title={t("editor.deleteChapter")}
                        disabled={chapterActionPending !== null}
                        onClick={() => onDeleteChapter?.(chapter.id)}
                        className={`grid h-6 w-6 shrink-0 place-items-center rounded-full transition ${selected ? "text-text-tertiary hover:bg-blocker/40 hover:text-foreground" : "text-text-tertiary opacity-0 hover:bg-blocker/30 hover:text-foreground group-hover:opacity-100"} disabled:cursor-not-allowed disabled:opacity-40`}
                      >
                        <Trash2 aria-hidden="true" className="h-3.5 w-3.5" />
                      </button>
                    ) : null}
                    {visibleChapters.length > 1 ? (
                      <button
                        type="button"
                        data-testid="chapter-tab-close"
                        aria-label={`关闭${label}`}
                        onClick={() => closeChapter(chapter.id)}
                        className={`mr-1 grid h-6 w-6 shrink-0 place-items-center rounded-full text-[13px] leading-none transition ${selected ? "bg-white/[0.1] text-text-tertiary hover:bg-accent hover:text-[#050708]" : "text-text-tertiary hover:bg-white/[0.08] hover:text-foreground"}`}
                      >
                        ×
                      </button>
                    ) : null}
                  </div>
                );
              })}
              {/* BIZ-07：新建章节入口。 */}
              {onCreateChapter ? (
                <button
                  type="button"
                  data-testid="chapter-create"
                  onClick={onCreateChapter}
                  disabled={chapterActionPending !== null}
                  className="flex h-9 shrink-0 items-center gap-1 rounded-full border border-dashed border-white/[0.16] px-3 text-[11px] font-semibold text-text-tertiary transition hover:border-white/[0.28] hover:text-foreground disabled:cursor-not-allowed disabled:opacity-40"
                >
                  <Plus aria-hidden="true" className="h-3.5 w-3.5" />
                  {chapterActionPending === "create"
                    ? t("editor.chapterCreating")
                    : t("editor.newChapter")}
                </button>
              ) : null}
            </div>
          ) : null}

          <div
            className={`min-h-0 flex-1 overflow-auto ${activeTab === "writing" ? "p-3 lg:p-4" : "p-4"}`}
            data-lenis-prevent
          >
            {activeTab === "dossier" ? (
              <DossierWorkspace
                novelTitle={novelTitle}
                dossier={dossier}
                contextOverview={contextOverview}
                outlineNodes={outlineNodes}
                hooks={hooks}
                characters={characters}
                relatedWorldRules={relatedWorldRules}
              />
            ) : null}
            {activeTab === "chapter" ? (
              <div className="grid gap-4 xl:grid-cols-[minmax(0,0.78fr)_minmax(0,1.22fr)]">
                <ChapterPlanWorkspace hooks={hooks} dossier={dossier} />
                <OutlineWorkspace
                  nodes={outlineNodes}
                  collapsedNodes={collapsedOutlineNodes}
                  onToggleNode={toggleOutlineNode}
                />
              </div>
            ) : null}
            {activeTab === "writing" ? (
              /* BIZ-08：正文面板单独包一层内层边界，崩溃只降级该面板。 */
              <PanelErrorBoundary>
                <StreamingManuscriptPanel
                  chapterTitle={chapterTitle}
                  fallbackText={fallbackText}
                  chapterId={chapterId}
                  annotations={annotations}
                  wordCountTarget={wordCountTarget}
                  relatedWorldRules={relatedWorldRules}
                  onQuoteSelection={setPendingManuscriptQuote}
                  interruption={interruption}
                  isLoading={isManuscriptLoading}
                  isStreaming={isManuscriptStreaming}
                  highlightedQuoteText={pendingQuote?.text ?? null}
                />
              </PanelErrorBoundary>
            ) : null}
            {activeTab === "revision" ? (
              <div className="space-y-4">
                <RevisionWorkspace
                  hunks={revisionDiffHunks}
                  interruption={interruption}
                  onAccept={onAcceptRevisionHunk}
                  onRevert={onRevertRevisionHunk}
                />
              </div>
            ) : null}
          </div>
        </section>
      </section>
    </div>
  );
});

function ContextPanel({
  title,
  emptyText,
  children,
}: {
  title: string;
  emptyText: string;
  children?: ReactNode;
}) {
  return (
    <section className="rounded-[14px] border border-white/[0.075] bg-white/[0.018] p-4">
      <h3 className="text-sm font-semibold text-foreground">{title}</h3>
      <div className="mt-3">
        {children ?? <p className="text-sm text-text-tertiary">{emptyText}</p>}
      </div>
    </section>
  );
}

function DossierWorkspace({
  novelTitle,
  dossier,
  contextOverview,
  outlineNodes,
  hooks,
  characters,
  relatedWorldRules,
}: {
  novelTitle: string | null;
  dossier: Record<string, unknown>;
  contextOverview: ContextOverview;
  outlineNodes: WorkbenchOutlineNode[];
  hooks: WorkbenchHook[];
  characters: WorkbenchCharacter[];
  relatedWorldRules: RelatedWorldRule[];
}) {
  const { t } = useI18n();
  const fields = [
    ["题材", readText(dossier.genre)],
    ["主角", readText(dossier.protagonist)],
    ["核心冲突", readText(dossier.core_conflict)],
    ["语气", readText(dossier.tone)],
  ];
  const requiredFields: Array<[string, unknown]> = [
    ["题材", dossier.genre],
    ["故事前提", dossier.premise],
    ["主角名称", dossier.protagonist],
    ["主角身份", dossier.protagonist_identity],
    ["主角目标", dossier.protagonist_goal],
    ["核心冲突", dossier.core_conflict],
    ["对抗方", dossier.antagonist],
    ["冲突目标", dossier.conflict_goal],
    ["失败代价", dossier.failure_stakes],
    ["时空背景", dossier.setting],
    ["内容边界", dossier.content_boundaries],
    ["世界约束", dossier.world_rules],
  ];
  const pendingNotes = readTextList(dossier.pending_notes);
  const fieldCandidates = readRecordList(dossier.pending_field_candidates);
  const confirmed = readText(dossier.status) === "confirmed";
  const missingFields = requiredFields
    .filter(([, value]) => !hasDossierValue(value))
    .map(([label]) => label);

  return (
    <div
      data-testid="dossier-workspace"
      data-density="overview-first"
      className="space-y-4"
    >
      <section data-testid="setup-dossier-panel">
        <div
          data-testid="dossier-summary-card"
          className="grid gap-5 rounded-[18px] border border-white/[0.1] bg-[linear-gradient(135deg,rgba(255,255,255,0.048),rgba(255,255,255,0.014)),rgba(0,0,0,0.18)] p-4 shadow-[inset_0_1px_0_rgba(255,255,255,0.05)] lg:grid-cols-[minmax(0,1fr)_220px] lg:p-5"
        >
          <div className="min-w-0">
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div className="min-w-0">
                <p className="text-[11px] font-semibold uppercase text-text-tertiary">
                  {t("dossier.snapshot")}
                </p>
                <h3 className="mt-1 text-base font-semibold text-text-primary">
                  档案
                </h3>
                <p className="mt-1 text-xs text-text-tertiary">当前设定快照</p>
              </div>
              <span className="rounded-full border border-white/[0.08] px-2.5 py-1 text-[11px] text-text-tertiary lg:hidden">
                {confirmed ? "已确认" : "待确认"}
              </span>
            </div>
            <p className="mt-4 text-sm leading-7 text-text-secondary">
              {readText(dossier.premise) ||
                "暂无题材前提，Director 会在对话中逐步整理这里。"}
            </p>
            <div className="mt-5 grid gap-2 sm:grid-cols-2 xl:grid-cols-4">
              {fields.map(([label, value]) => (
                <div
                  key={label}
                  className="min-w-0 rounded-[12px] border border-white/[0.06] bg-white/[0.012] px-3 py-3"
                >
                  <p className="text-[11px] text-text-tertiary">{label}</p>
                  <p className="mt-1 truncate text-sm font-semibold text-text-secondary">
                    {value || "未填写"}
                  </p>
                </div>
              ))}
            </div>
            <div
              data-testid="dossier-pending-notes"
              className="mt-4 rounded-[14px] border border-dashed border-white/[0.08] bg-black/10 px-3 py-3"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <h4 className="text-xs font-semibold text-text-secondary">
                  对话中已记录
                </h4>
                <span className="rounded-full border border-white/[0.08] px-2 py-0.5 text-[10px] text-text-tertiary">
                  {pendingNotes.length}
                </span>
              </div>
              {pendingNotes.length ? (
                <div className="mt-3 flex flex-wrap gap-2">
                  {pendingNotes.slice(0, 3).map((note, index) => (
                    <span
                      key={`${note}-${index}`}
                      className="rounded-full border border-white/[0.06] bg-white/[0.014] px-3 py-1.5 text-xs text-text-secondary"
                    >
                      {note}
                    </span>
                  ))}
                  {pendingNotes.length > 3 ? (
                    <span className="rounded-full border border-white/[0.06] bg-white/[0.014] px-3 py-1.5 text-xs text-text-tertiary">
                      +{pendingNotes.length - 3}
                    </span>
                  ) : null}
                </div>
              ) : (
                <p className="mt-3 text-sm text-text-tertiary">
                  暂无待确认条目
                </p>
              )}
            </div>
            {missingFields.length ? (
              <div
                data-testid="dossier-missing-fields"
                className="mt-3 rounded-[14px] border border-amber-300/20 bg-amber-300/[0.05] px-3 py-3"
              >
                <h4 className="text-xs font-semibold text-amber-100">
                  对话还需要继续
                </h4>
                <p className="mt-2 text-sm leading-6 text-amber-50/80">
                  {missingFields.join("、")}
                </p>
              </div>
            ) : null}
            <div
              data-testid="dossier-field-candidates"
              className="mt-3 rounded-[14px] border border-white/[0.07] bg-black/10 px-3 py-3"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <h4 className="text-xs font-semibold text-text-secondary">
                  字段候选
                </h4>
                <span className="rounded-full border border-white/[0.08] px-2 py-0.5 text-[10px] text-text-tertiary">
                  {fieldCandidates.length}
                </span>
              </div>
              {fieldCandidates.length ? (
                <div className="mt-3 grid gap-2 sm:grid-cols-2">
                  {fieldCandidates.slice(0, 4).map((candidate, index) => (
                    <div
                      key={`${readText(candidate.field)}-${index}`}
                      className="min-w-0 rounded-[12px] border border-white/[0.06] bg-white/[0.012] px-3 py-2"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <div className="truncate text-xs font-semibold text-text-secondary">
                          {readText(candidate.label) ||
                            readText(candidate.field)}
                        </div>
                        <span className="shrink-0 text-[10px] text-text-tertiary">
                          {formatConfidence(candidate.confidence)}
                        </span>
                      </div>
                      <div className="mt-1 truncate text-xs text-text-tertiary">
                        {readText(candidate.value)}
                      </div>
                    </div>
                  ))}
                </div>
              ) : (
                <p className="mt-3 text-sm text-text-tertiary">暂无字段候选</p>
              )}
            </div>
          </div>
          <aside className="flex flex-col justify-between rounded-[16px] border border-white/[0.07] bg-black/15 p-4">
            <div>
              <p className="text-xs text-text-tertiary">当前状态</p>
              <p className="mt-2 text-lg font-semibold text-foreground">
                {confirmed ? "已确认" : "待确认"}
              </p>
              <p className="mt-2 text-xs leading-5 text-text-tertiary">
                {confirmed
                  ? "已同步到章节规划上下文。"
                  : missingFields.length
                    ? `仍缺 ${missingFields.length} 项必要信息。`
                    : "信息已完整，Director 会继续推进。"}
              </p>
            </div>
            <p className="mt-5 rounded-[12px] border border-white/[0.06] bg-white/[0.012] px-3 py-3 text-xs leading-5 text-text-tertiary">
              {confirmed
                ? "档案已作为后续规划依据。"
                : "Director 会在对话中持续整理并更新档案。"}
            </p>
          </aside>
        </div>
      </section>
      <DossierContextOverview
        contextOverview={contextOverview}
        hooks={hooks}
        characters={characters}
        relatedWorldRules={relatedWorldRules}
        outlineNodes={outlineNodes}
      />
    </div>
  );
}

type ContextOverview = {
  chapterCount: number;
  pendingInterventions: number;
  revisionHunks: number;
  continuityMemory: number;
  plotline: string;
};

function buildContextOverview({
  context,
  outlineNodes,
  hooks,
  characters,
  relatedWorldRules,
}: {
  context: Record<string, unknown>;
  outlineNodes: WorkbenchOutlineNode[];
  hooks: WorkbenchHook[];
  characters: WorkbenchCharacter[];
  relatedWorldRules: RelatedWorldRule[];
}): ContextOverview {
  return {
    chapterCount: readNumber(context.chapter_count) ?? outlineNodes.length,
    pendingInterventions: readNumber(context.pending_interventions_total) ?? 0,
    revisionHunks: readNumber(context.revision_hunks_total) ?? 0,
    continuityMemory: readNumber(context.continuity_memory_total) ?? 0,
    plotline:
      readText(readFirstRecord(context.plotlines)?.title) ||
      readText(readFirstRecord(context.plotlines)?.name) ||
      (hooks.length > 0
        ? hooks[0].description
        : characters.length || relatedWorldRules.length
          ? "围绕当前章节的已写内容继续推进，优先保持人物动机与伏笔回收一致。"
          : "生成章节后，主线摘要会在这里出现。"),
  };
}

function DossierContextOverview({
  contextOverview,
  hooks,
  characters,
  relatedWorldRules,
  outlineNodes,
}: {
  contextOverview: ContextOverview;
  hooks: WorkbenchHook[];
  characters: WorkbenchCharacter[];
  relatedWorldRules: RelatedWorldRule[];
  outlineNodes: WorkbenchOutlineNode[];
}) {
  return (
    <section
      data-testid="context-overview-board"
      className="rounded-[18px] border border-white/[0.08] bg-[linear-gradient(135deg,rgba(255,255,255,0.036),rgba(255,255,255,0.012)),rgba(0,0,0,0.16)] p-4 shadow-[inset_0_1px_0_rgba(255,255,255,0.04)] lg:p-5"
    >
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="min-w-0">
          <p className="text-[11px] font-semibold uppercase text-text-tertiary">
            Context Overview
          </p>
          <h3 className="mt-1 text-base font-semibold text-foreground">
            上下文概览
          </h3>
          <p className="mt-1 max-w-2xl text-xs leading-5 text-text-tertiary">
            把写作时最容易分散的设定、人物、剧情线和伏笔压缩到一屏内扫读。
          </p>
        </div>
        <div className="grid grid-cols-3 gap-2 text-right">
          <Metric label="已写章节" value={contextOverview.chapterCount} />
          <Metric label="待处理" value={contextOverview.pendingInterventions} />
          <Metric label="返修片段" value={contextOverview.revisionHunks} />
        </div>
      </div>
      <div className="mt-5 grid gap-4 xl:grid-cols-[minmax(0,0.92fr)_minmax(0,1.08fr)]">
        <div className="space-y-4">
          <OverviewSection title="世界规则" subtitle="硬约束、地点与历史一致性">
            {relatedWorldRules.length ? (
              <div className="space-y-2">
                {relatedWorldRules.slice(0, 4).map((rule, index) => (
                  <OverviewLine
                    key={rule.id ?? `${rule.description}-${index}`}
                    value={rule.description}
                  />
                ))}
              </div>
            ) : (
              <EmptyLine>
                暂无世界规则，确认档案或生成章节后会聚合到这里。
              </EmptyLine>
            )}
          </OverviewSection>
          <OverviewSection
            title="人物状态"
            subtitle="当前章节上下文里的角色状态"
          >
            {characters.length ? (
              <>
                <div className="grid gap-2 sm:grid-cols-2">
                  {characters.slice(0, 4).map((character) => (
                    <div
                      key={character.id}
                      data-testid={`context-card-${character.id}`}
                      className={`min-w-0 rounded-[12px] border bg-white/[0.012] px-3 py-3 ${isPlaceholderCharacter(character.status) ? "border-dashed border-muted-foreground" : "border-white/[0.06]"}`}
                    >
                      <p className="truncate text-sm font-semibold text-foreground">
                        {character.name}
                      </p>
                      <p className="mt-1 text-xs text-text-tertiary">
                        {character.status || "已进入当前章节上下文"}
                      </p>
                    </div>
                  ))}
                </div>
                <WorkbenchCharacterRelationshipGraph characters={characters} />
              </>
            ) : (
              <EmptyLine>
                章节生成后，这里会展示从正文中派生的人物线索。
              </EmptyLine>
            )}
          </OverviewSection>
        </div>
        <div className="space-y-4">
          <OverviewSection
            title="主线推进"
            subtitle="已写内容、偏差风险和连续性记忆"
          >
            <div className="grid gap-2 sm:grid-cols-3">
              <CompactStat
                label="当前章节"
                value={outlineNodes[0]?.title ?? "待生成"}
              />
              <CompactStat
                label="待处理风险"
                value={String(contextOverview.pendingInterventions)}
              />
              <CompactStat
                label="连续性记忆"
                value={String(contextOverview.continuityMemory)}
              />
            </div>
            <p className="mt-3 rounded-[12px] border border-white/[0.06] bg-white/[0.012] px-3 py-3 text-sm leading-6 text-text-secondary">
              {contextOverview.plotline}
            </p>
          </OverviewSection>
          <OverviewSection
            title="伏笔回收"
            subtitle="从总纲、剧情线与当前章节聚合"
          >
            {hooks.length ? (
              <div className="space-y-2">
                {hooks.slice(0, 6).map((hook) => (
                  <div
                    key={hook.id}
                    data-testid="hook-checklist-row"
                    className="grid grid-cols-[10px_minmax(0,1fr)_auto] items-center gap-3 rounded-[12px] border border-white/[0.06] bg-white/[0.012] px-3 py-2.5"
                  >
                    <span className="h-1.5 w-1.5 rounded-full bg-[#a995c7] shadow-[0_0_14px_rgba(169,149,199,0.2)]" />
                    <p className="min-w-0 truncate text-sm text-text-secondary">
                      {hook.description}
                    </p>
                    <span className="rounded-full border border-white/[0.08] px-2.5 py-1 text-[11px] text-text-tertiary">
                      {hook.status || "待回收"}
                    </span>
                  </div>
                ))}
              </div>
            ) : (
              <EmptyLine>
                大纲或章节正文出现伏笔后，这里会展示待回收、本章回收和已回收状态。
              </EmptyLine>
            )}
          </OverviewSection>
        </div>
      </div>
    </section>
  );
}

function ChapterPlanWorkspace({
  hooks,
  dossier,
}: {
  hooks: WorkbenchHook[];
  dossier: Record<string, unknown>;
}) {
  const confirmed = readText(dossier.status) === "confirmed";
  const fields = [
    ["视角", readText(dossier.protagonist)],
    ["目标", hooks[0]?.description],
    ["冲突", readText(dossier.core_conflict)],
    [
      "信息释放",
      hooks
        .slice(1, 3)
        .map((hook) => hook.description)
        .join("；"),
    ],
    [
      "结尾钩子",
      hooks.length > 0 ? hooks[hooks.length - 1].description : undefined,
    ],
  ];
  const hasPlan = hooks.length > 0 || Boolean(readText(dossier.core_conflict));
  return (
    <section data-testid="chapter-plan-panel" className="space-y-3">
      <div className="rounded-[14px] border border-white/[0.08] bg-white/[0.018] p-4 shadow-[inset_0_1px_0_rgba(255,255,255,0.03)]">
        <div className="mb-3 flex flex-wrap items-start justify-between gap-3">
          <h3 className="text-sm font-semibold text-foreground">章节计划</h3>
          <span className="rounded-full border border-white/[0.08] px-2.5 py-1 text-[11px] text-text-tertiary">
            {confirmed ? "已确认" : "待确认"}
          </span>
        </div>
        {hasPlan ? (
          <div className="space-y-2">
            {fields.map(([label, value]) => (
              <div
                key={label}
                className="grid grid-cols-[72px_minmax(0,1fr)] gap-2 text-sm"
              >
                <span className="text-text-tertiary">{label}</span>
                <span className="min-w-0 whitespace-pre-wrap leading-6 text-text-secondary">
                  {value || "未填写"}
                </span>
              </div>
            ))}
          </div>
        ) : (
          <p className="text-sm leading-6 text-text-tertiary">
            {confirmed ? "等待左侧生成章节计划。" : "等待档案确认。"}
          </p>
        )}
        <p className="mt-3 rounded-[12px] border border-white/[0.06] bg-white/[0.012] px-3 py-3 text-xs leading-5 text-text-tertiary">
          {confirmed
            ? "计划已确认，可进入正文写作。"
            : "等待左侧确认后进入正文写作。"}
        </p>
      </div>
    </section>
  );
}

function OutlineWorkspace({
  nodes,
  collapsedNodes,
  onToggleNode,
}: {
  nodes: WorkbenchOutlineNode[];
  collapsedNodes: Record<string, boolean>;
  onToggleNode: (nodeId: string) => void;
}) {
  const [view, setView] = useState<"chapter" | "master">("chapter");
  const visibleNodes = view === "chapter" ? nodes.slice(0, 1) : nodes;
  return (
    <section className="space-y-3">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h3 className="text-sm font-semibold text-foreground">
            {view === "master" ? "总纲全貌" : "当前章节大纲"}
          </h3>
          <p className="mt-1 text-xs text-muted-foreground">
            {view === "master"
              ? `${nodes.length} 个章节节点`
              : nodes[0]?.title
                ? `${nodes[0].title} · 章节目标与返修节点`
                : "生成章节后，显示当前章节的 Arc / Beat"}
          </p>
        </div>
        <button
          type="button"
          onClick={() =>
            setView((current) => (current === "master" ? "chapter" : "master"))
          }
          className="rounded-full border border-white/[0.08] px-3 py-1.5 text-xs font-semibold text-muted-foreground transition hover:border-white/[0.16] hover:text-foreground"
        >
          {view === "master" ? "返回当前章" : "查看总纲"}
        </button>
      </div>
      {visibleNodes.length ? (
        <OutlineTree
          nodes={visibleNodes}
          collapsedNodes={collapsedNodes}
          onToggleNode={onToggleNode}
        />
      ) : (
        <EmptyLine>
          {view === "master"
            ? "生成首章后，总纲面板会展示章节推进顺序。"
            : "当前还没有章节大纲。"}
        </EmptyLine>
      )}
    </section>
  );
}

function RevisionWorkspace({
  hunks,
  interruption,
  onAccept,
  onRevert,
}: {
  hunks: RevisionDiffHunk[];
  interruption: GenerationInterruption | null;
  onAccept: (hunkId: string, afterOverride?: string) => void;
  onRevert: (hunkId: string) => void;
}) {
  return (
    <>
      <RevisionDiffPanel
        hunks={hunks}
        onAccept={onAccept}
        onRevert={onRevert}
      />
      <InterventionDrawer interruption={interruption} />
    </>
  );
}

function InterventionDrawer({
  interruption,
}: {
  interruption: GenerationInterruption | null;
}) {
  return (
    <aside
      data-testid="intervention-drawer"
      className="rounded-[18px] border border-white/[0.08] bg-white/[0.018]"
    >
      <header className="border-b border-white/[0.08] px-5 py-4">
        <p className="text-[11px] uppercase tracking-[0.18em] text-text-tertiary">
          Human gate
        </p>
        <h2 className="mt-1 text-base font-semibold text-foreground">
          人工介入
        </h2>
        <p className="mt-2 text-xs text-text-tertiary">
          {interruption
            ? "任务暂停，等待你处理返修决策。"
            : "当前没有阻塞中的人工介入。"}
        </p>
      </header>
      <div className="p-4">
        {interruption ? (
          <article className="rounded-[14px] border border-white/[0.08] bg-[#05090b]/80 p-4">
            <div className="flex items-start justify-between gap-3">
              <div>
                <p className="text-sm font-semibold text-foreground">
                  生成中断
                </p>
                <p className="mt-1 text-xs text-text-tertiary">
                  位置 {interruption.position}
                </p>
              </div>
              <span className="rounded-full border border-white/[0.08] px-2 py-1 text-[11px] text-text-tertiary">
                暂停
              </span>
            </div>
            <p className="mt-3 text-sm leading-6 text-text-secondary">
              {interruption.reason}
            </p>
          </article>
        ) : (
          <p className="rounded-[14px] border border-dashed border-white/[0.08] px-4 py-5 text-sm text-text-tertiary">
            质量门禁、返修冲突、世界观冲突都会汇入这里。
          </p>
        )}
      </div>
    </aside>
  );
}

function Metric({ label, value }: { label: string; value: number }) {
  return (
    <div className="min-w-[72px] rounded-[12px] border border-white/[0.06] bg-white/[0.018] px-3 py-2">
      <p className="text-sm font-semibold text-foreground">{value}</p>
      <p className="mt-0.5 text-[10px] text-text-tertiary">{label}</p>
    </div>
  );
}
function CompactStat({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0 rounded-[12px] border border-white/[0.06] bg-black/10 px-3 py-3">
      <p className="truncate text-sm font-semibold text-foreground">{value}</p>
      <p className="mt-1 text-[11px] text-text-tertiary">{label}</p>
    </div>
  );
}
function OverviewSection({
  title,
  subtitle,
  children,
}: {
  title: string;
  subtitle: string;
  children: ReactNode;
}) {
  return (
    <section className="rounded-[16px] border border-white/[0.07] bg-black/[0.12] p-4">
      <div className="mb-3">
        <h4 className="text-sm font-semibold text-foreground">{title}</h4>
        <p className="mt-1 text-xs text-text-tertiary">{subtitle}</p>
      </div>
      {children}
    </section>
  );
}
function OverviewLine({ value }: { value: string }) {
  return (
    <p className="rounded-[12px] border border-white/[0.06] bg-white/[0.012] px-3 py-2.5 text-sm leading-6 text-text-secondary">
      {value}
    </p>
  );
}
function EmptyLine({ children }: { children: ReactNode }) {
  return (
    <p className="rounded-[12px] border border-dashed border-white/[0.08] px-3 py-3 text-sm leading-6 text-text-tertiary">
      {children}
    </p>
  );
}

function readText(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}
function readNumber(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}
function readRecordList(value: unknown): Record<string, unknown>[] {
  return Array.isArray(value)
    ? value.filter(
        (item): item is Record<string, unknown> =>
          Boolean(item) && typeof item === "object" && !Array.isArray(item),
      )
    : [];
}
function readFirstRecord(value: unknown): Record<string, unknown> | null {
  return readRecordList(value)[0] ?? null;
}
function readTextList(value: unknown): string[] {
  return Array.isArray(value)
    ? value
        .filter(
          (item): item is string =>
            typeof item === "string" && item.trim().length > 0,
        )
        .map((item) => item.trim())
    : [];
}
function formatConfidence(value: unknown): string {
  return typeof value === "number" && Number.isFinite(value)
    ? `${Math.round(value * 100)}%`
    : "";
}

function OutlineTree({
  nodes,
  collapsedNodes,
  onToggleNode,
}: {
  nodes: WorkbenchOutlineNode[];
  collapsedNodes: Record<string, boolean>;
  onToggleNode: (nodeId: string) => void;
}) {
  if (nodes.length === 0) {
    return <p>暂无本章大纲节点</p>;
  }

  return (
    <div className="space-y-2">
      {nodes.map((node) => (
        <OutlineTreeNode
          key={node.id}
          node={node}
          collapsedNodes={collapsedNodes}
          onToggleNode={onToggleNode}
        />
      ))}
    </div>
  );
}

function OutlineTreeNode({
  node,
  collapsedNodes,
  onToggleNode,
}: {
  node: WorkbenchOutlineNode;
  collapsedNodes: Record<string, boolean>;
  onToggleNode: (nodeId: string) => void;
}) {
  const children = node.children ?? [];
  const isCollapsed = collapsedNodes[node.id] === true;

  return (
    <article
      data-testid={`outline-node-${node.id}`}
      className={`rounded-md border bg-surface px-3 py-2 ${outlineNodeBorderClass(node.status)}`}
    >
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <p className="font-semibold text-foreground">{node.title}</p>
          {node.summary ? (
            <p className="mt-1 leading-6">{node.summary}</p>
          ) : null}
        </div>
        <div className="flex shrink-0 items-center gap-2">
          {node.status ? (
            <span className="rounded-md bg-muted px-2 py-0.5 text-xs font-semibold">
              {node.status}
            </span>
          ) : null}
          {children.length > 0 ? (
            <button
              type="button"
              aria-label={`${isCollapsed ? "展开" : "折叠"} ${node.title}`}
              onClick={() => onToggleNode(node.id)}
              className="focus-ring rounded-md border border-border px-2 py-0.5 text-xs font-semibold text-foreground"
            >
              {isCollapsed ? "展开" : "折叠"}
            </button>
          ) : null}
        </div>
      </div>
      {!isCollapsed && children.length > 0 ? (
        <div className="mt-2 space-y-2 border-l border-border pl-3">
          {children.map((child) => (
            <OutlineTreeNode
              key={child.id}
              node={child}
              collapsedNodes={collapsedNodes}
              onToggleNode={onToggleNode}
            />
          ))}
        </div>
      ) : null}
    </article>
  );
}

function outlineNodeBorderClass(status: string | undefined) {
  const normalized = status?.toLowerCase() ?? "";

  if (normalized.includes("anchored")) {
    return "border-accent/60";
  }

  if (normalized.includes("floating")) {
    return "border-dashed border-muted-foreground";
  }

  return "border-border";
}

function CharacterContextPanel({
  characters,
}: {
  characters: WorkbenchCharacter[];
}) {
  if (characters.length === 0) {
    return <p>暂无本章人物信息</p>;
  }

  return (
    <div className="space-y-3">
      <ContextList
        emptyText="暂无本章人物信息"
        items={characters.map((character) => ({
          id: character.id,
          title: character.name,
          summary: character.role,
          meta: character.status,
          variant: isPlaceholderCharacter(character.status)
            ? "placeholder"
            : undefined,
        }))}
      />
      <WorkbenchCharacterRelationshipGraph characters={characters} />
    </div>
  );
}

function WorkbenchCharacterRelationshipGraph({
  characters,
}: {
  characters: WorkbenchCharacter[];
}) {
  const edges = workbenchCharacterRelationshipEdges(characters);

  return (
    <div className="rounded-md border border-border bg-surface px-3 py-2">
      <div className="flex items-center gap-2 text-sm font-semibold text-foreground">
        <Network aria-hidden="true" className="h-4 w-4 text-text-tertiary" />
        人物关系图
      </div>
      {edges.length === 0 ? (
        <p className="mt-2 rounded-md bg-muted px-3 py-2 text-sm text-text-tertiary">
          暂无人物关系
        </p>
      ) : (
        <div className="mt-2 grid gap-2 md:grid-cols-2 xl:grid-cols-3">
          {edges.map((edge) => (
            <div
              key={edge.id}
              className="rounded-md bg-muted px-3 py-2 text-sm"
            >
              <p className="font-semibold text-foreground">
                {edge.source} -&gt; {edge.target}
              </p>
              <p className="mt-1 text-xs text-text-tertiary">
                {edge.description
                  ? `${edge.type}：${edge.description}`
                  : edge.type}
              </p>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

function workbenchCharacterRelationshipEdges(characters: WorkbenchCharacter[]) {
  const nameById = new Map(
    characters.map((character) => [character.id, character.name]),
  );

  return characters.flatMap((character) =>
    (character.relationships ?? [])
      .filter((relationship) => relationship.target.trim())
      .map((relationship, index) => {
        const target = nameById.get(relationship.target) ?? relationship.target;
        return {
          id: `${character.id}-${relationship.target}-${index}`,
          source: character.name,
          target,
          type: relationship.type?.trim() || "关系",
          description: relationship.description?.trim() || undefined,
        };
      }),
  );
}

function ContextList({
  items,
  emptyText,
}: {
  items: Array<{
    id: string;
    title: string;
    summary?: string;
    meta?: string;
    variant?: "placeholder";
  }>;
  emptyText: string;
}) {
  if (items.length === 0) {
    return <p>{emptyText}</p>;
  }

  return (
    <div className="grid gap-2 md:grid-cols-2 xl:grid-cols-3">
      {items.map((item) => (
        <article
          key={item.id}
          data-testid={`context-card-${item.id}`}
          className={`rounded-md border bg-surface px-3 py-2 ${
            item.variant === "placeholder"
              ? "border-dashed border-muted-foreground"
              : "border-border"
          }`}
        >
          <div className="flex items-start justify-between gap-2">
            <p className="font-semibold text-foreground">{item.title}</p>
            {item.meta ? (
              <span className="shrink-0 rounded-md bg-muted px-2 py-0.5 text-xs font-semibold">
                {item.meta}
              </span>
            ) : null}
          </div>
          {item.summary ? (
            <p className="mt-1 leading-6">{item.summary}</p>
          ) : null}
        </article>
      ))}
    </div>
  );
}

function isPlaceholderCharacter(status: string | undefined) {
  if (!status) {
    return false;
  }

  const normalized = status.toLowerCase();
  return (
    normalized.includes("placeholder") ||
    normalized.includes("unresolved") ||
    status.includes("占位")
  );
}

function hasDossierValue(value: unknown) {
  if (Array.isArray(value)) {
    return value.length > 0;
  }
  return typeof value === "string" ? value.trim().length > 0 : Boolean(value);
}
