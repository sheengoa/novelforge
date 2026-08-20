import { type CSSProperties, useEffect, useState } from "react";
import { Download, Network } from "lucide-react";

import {
  AgentChatPanel,
  type AgentQuickReply,
  type AgentMessage,
  type QuoteRef,
  type SendAgentMessagePayload,
} from "./AgentChatPanel";
import { AgentStatusIndicator, type AgentStatus } from "./AgentStatusIndicator";
import {
  StreamingManuscriptPanel,
  type ManuscriptAnnotation,
  type RelatedWorldRule,
} from "./StreamingManuscriptPanel";
import { RevisionDiffPanel, type RevisionDiffHunk } from "./RevisionDiffPanel";

export type { AgentMessage, SendAgentMessagePayload } from "./AgentChatPanel";
export type { AgentQuickReply } from "./AgentChatPanel";
export type { AgentStatus } from "./AgentStatusIndicator";
export type { ManuscriptAnnotation, RelatedWorldRule } from "./StreamingManuscriptPanel";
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

type SeriesWorkbenchProps = {
  novelTitle?: string | null;
  chapterTitle: string;
  chapterId?: string | null;
  manuscriptText: string;
  annotations: ManuscriptAnnotation[];
  messages: AgentMessage[];
  agents: AgentStatus[];
  wordCountTarget: {
    min: number;
    max: number;
  };
  outlineNodes?: WorkbenchOutlineNode[];
  hooks?: WorkbenchHook[];
  characters?: WorkbenchCharacter[];
  relatedWorldRules?: RelatedWorldRule[];
  revisionDiffHunks?: RevisionDiffHunk[];
  interruption?: GenerationInterruption | null;
  isMessagesLoading?: boolean;
  isManuscriptLoading?: boolean;
  isManuscriptStreaming?: boolean;
  quickReplies?: AgentQuickReply[];
  onOpenSettings?: () => void;
  onSendMessage: (payload: SendAgentMessagePayload) => void;
  onAcceptRevisionHunk?: (hunkId: string, afterOverride?: string) => void;
  onRevertRevisionHunk?: (hunkId: string) => void;
};

const SPLIT_STORAGE_KEY = "novelforge.workbench.splitPercent";
const DEFAULT_SPLIT_PERCENT = 40;
const MIN_SPLIT_PERCENT = 30;
const MAX_SPLIT_PERCENT = 60;

function chapterMarkdown(title: string, text: string): string {
  return `# ${title}\n\n${text.trimEnd()}\n`;
}

function markdownFilename(title: string): string {
  const normalized = title
    .trim()
    .replace(/[\\/:*?"<>|]+/g, "")
    .replace(/\s+/g, "-");

  return `${normalized || "chapter"}.md`;
}

function triggerMarkdownDownload(filename: string, content: string) {
  const blob = new Blob([content], { type: "text/markdown;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");

  link.href = url;
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  link.remove();
  URL.revokeObjectURL(url);
}

function loadSplitPercent(): number {
  const stored = Number.parseInt(window.localStorage.getItem(SPLIT_STORAGE_KEY) ?? "", 10);

  if (Number.isFinite(stored)) {
    return Math.min(MAX_SPLIT_PERCENT, Math.max(MIN_SPLIT_PERCENT, stored));
  }

  return DEFAULT_SPLIT_PERCENT;
}

export function SeriesWorkbench({
  novelTitle = null,
  chapterTitle,
  chapterId = null,
  manuscriptText,
  annotations,
  messages,
  agents,
  wordCountTarget,
  outlineNodes = [],
  hooks = [],
  characters = [],
  relatedWorldRules = [],
  revisionDiffHunks = [],
  interruption = null,
  isMessagesLoading = false,
  isManuscriptLoading = false,
  isManuscriptStreaming = false,
  quickReplies = [],
  onOpenSettings,
  onSendMessage,
  onAcceptRevisionHunk = () => undefined,
  onRevertRevisionHunk = () => undefined,
}: SeriesWorkbenchProps) {
  const [pendingQuote, setPendingQuote] = useState<QuoteRef | null>(null);
  const [activeTab, setActiveTab] = useState<"outline" | "hooks" | "characters" | "diff">(
    "outline",
  );
  const [splitPercent, setSplitPercent] = useState(loadSplitPercent);
  const [isDraggingSplit, setIsDraggingSplit] = useState(false);
  const [collapsedOutlineNodes, setCollapsedOutlineNodes] = useState<Record<string, boolean>>({});

  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      if (!event.ctrlKey && !event.metaKey) {
        return;
      }

      if (event.key === "1") {
        event.preventDefault();
        setActiveTab("outline");
      } else if (event.key === "2") {
        event.preventDefault();
        setActiveTab("hooks");
      } else if (event.key === "3") {
        event.preventDefault();
        setActiveTab("characters");
      } else if (event.key === "4") {
        event.preventDefault();
        setActiveTab("diff");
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
      const layout = document.querySelector<HTMLElement>("[data-testid='series-workbench-layout']");
      const rect = layout?.getBoundingClientRect();

      if (!rect || rect.width <= 0) {
        return;
      }

      const nextPercent = Math.round(((event.clientX - rect.left) / rect.width) * 100);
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

  function sendMessage(payload: SendAgentMessagePayload) {
    onSendMessage(payload);
    setPendingQuote(null);
  }

  function setPendingManuscriptQuote(quote: Omit<QuoteRef, "chapter_id">) {
    setPendingQuote({
      ...quote,
      chapter_id: chapterId,
    });
  }

  function exportChapterMarkdown() {
    triggerMarkdownDownload(
      markdownFilename(chapterTitle),
      chapterMarkdown(chapterTitle, manuscriptText),
    );
  }

  function toggleOutlineNode(nodeId: string) {
    setCollapsedOutlineNodes((current) => ({
      ...current,
      [nodeId]: !current[nodeId],
    }));
  }

  return (
    <div className="overflow-hidden rounded-[18px] border border-border bg-surface shadow-[0_28px_80px_hsl(var(--shadow)/0.22)]">
      <div className="border-b border-border bg-surface px-4 py-3 sm:px-5">
        <div className="flex flex-col gap-3 xl:flex-row xl:items-center xl:justify-between">
          <AgentStatusIndicator agents={agents} />
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={exportChapterMarkdown}
              className="focus-ring inline-flex items-center gap-1 rounded-md border border-border px-3 py-1 text-xs font-semibold"
            >
              <Download aria-hidden="true" className="h-3.5 w-3.5" />
              导出本章 Markdown
            </button>
            <div className="flex flex-wrap gap-2" role="tablist" aria-label="右侧面板">
              {[
                ["outline", "大纲节点"],
                ["hooks", "钩子/伏笔"],
                ["characters", "人物速览"],
                ["diff", "返修 Diff"],
              ].map(([key, label]) => (
                <button
                  key={key}
                  type="button"
                  role="tab"
                  aria-selected={activeTab === key}
                  onClick={() => setActiveTab(key as typeof activeTab)}
                  className="focus-ring rounded-md border border-border px-3 py-1 text-xs font-semibold aria-selected:bg-accent aria-selected:text-accent-foreground"
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
        </div>
      </div>
      <div className="border-b border-border bg-background px-4 py-2.5 text-sm text-muted-foreground sm:px-5">
        {activeTab === "outline" ? (
          <OutlineTree
            nodes={outlineNodes}
            collapsedNodes={collapsedOutlineNodes}
            onToggleNode={toggleOutlineNode}
          />
        ) : activeTab === "hooks" ? (
          <ContextList
            emptyText="暂无本章钩子或伏笔"
            items={hooks.map((hook) => ({
              id: hook.id,
              title: hook.description,
              meta: hook.status,
            }))}
          />
        ) : activeTab === "characters" ? (
          <CharacterContextPanel characters={characters} />
        ) : (
          "返修 Diff"
        )}
      </div>
      <div
        data-testid="series-workbench-layout"
        className="grid min-h-[560px] grid-cols-1 lg:grid-cols-[var(--workbench-left)_8px_minmax(0,1fr)]"
        style={{
          "--workbench-left": `${splitPercent}%`,
          gridTemplateColumns: `${splitPercent}% 8px minmax(0, 1fr)`,
        } as CSSProperties}
      >
        <AgentChatPanel
          novelTitle={novelTitle}
          chapterTitle={chapterTitle}
          onOpenSettings={onOpenSettings}
          messages={messages}
          pendingQuote={pendingQuote}
          isThinking={agents.some((agent) => agent.status === "working")}
          isLoadingMessages={isMessagesLoading}
          quickReplies={quickReplies}
          revisionDiffHunks={activeTab === "diff" ? [] : revisionDiffHunks}
          onAcceptRevisionHunk={onAcceptRevisionHunk}
          onRevertRevisionHunk={onRevertRevisionHunk}
          onClearQuote={() => setPendingQuote(null)}
          onSendMessage={sendMessage}
        />
        <button
          type="button"
          role="separator"
          aria-label="调整群聊与正文宽度"
          aria-orientation="vertical"
          aria-valuemin={MIN_SPLIT_PERCENT}
          aria-valuemax={MAX_SPLIT_PERCENT}
          aria-valuenow={splitPercent}
          onPointerDown={() => setIsDraggingSplit(true)}
          className="hidden cursor-col-resize border-x border-border bg-muted transition hover:bg-accent/30 lg:block"
        />
        <StreamingManuscriptPanel
          chapterTitle={chapterTitle}
          text={manuscriptText}
          annotations={annotations}
          wordCountTarget={wordCountTarget}
          relatedWorldRules={relatedWorldRules}
          onQuoteSelection={setPendingManuscriptQuote}
          interruption={interruption}
          isLoading={isManuscriptLoading}
          isStreaming={isManuscriptStreaming}
          highlightedQuoteText={pendingQuote?.text ?? null}
          revisionDiff={
            activeTab === "diff" ? (
              <RevisionDiffPanel
                hunks={revisionDiffHunks}
                onAccept={onAcceptRevisionHunk}
                onRevert={onRevertRevisionHunk}
              />
            ) : null
          }
        />
      </div>
    </div>
  );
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
          {node.summary ? <p className="mt-1 leading-6">{node.summary}</p> : null}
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

function CharacterContextPanel({ characters }: { characters: WorkbenchCharacter[] }) {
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
          variant: isPlaceholderCharacter(character.status) ? "placeholder" : undefined,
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
        <Network aria-hidden="true" className="h-4 w-4 text-muted-foreground" />
        人物关系图
      </div>
      {edges.length === 0 ? (
        <p className="mt-2 rounded-md bg-muted px-3 py-2 text-sm text-muted-foreground">
          暂无人物关系
        </p>
      ) : (
        <div className="mt-2 grid gap-2 md:grid-cols-2 xl:grid-cols-3">
          {edges.map((edge) => (
            <div key={edge.id} className="rounded-md bg-muted px-3 py-2 text-sm">
              <p className="font-semibold text-foreground">
                {edge.source} -&gt; {edge.target}
              </p>
              <p className="mt-1 text-xs text-muted-foreground">
                {edge.description ? `${edge.type}：${edge.description}` : edge.type}
              </p>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

function workbenchCharacterRelationshipEdges(characters: WorkbenchCharacter[]) {
  const nameById = new Map(characters.map((character) => [character.id, character.name]));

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
            item.variant === "placeholder" ? "border-dashed border-muted-foreground" : "border-border"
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
          {item.summary ? <p className="mt-1 leading-6">{item.summary}</p> : null}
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
  return normalized.includes("placeholder") || normalized.includes("unresolved") || status.includes("占位");
}
