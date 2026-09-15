import {
  type MouseEvent,
  memo,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { clsx } from "clsx";

import { useI18n } from "../i18n";
import { useSessionStore } from "../stores/sessionStore";

export type ManuscriptAnnotationSeverity =
  | "fatal"
  | "important"
  | "world_rule"
  | "suggestion";

export type ManuscriptAnnotation = {
  id: string;
  start: number;
  end: number;
  severity: ManuscriptAnnotationSeverity;
  agent: string;
  message: string;
  suggestion?: string;
};

export type RelatedWorldRule = {
  id?: string;
  description: string;
  scope?: string;
  breakable?: boolean;
};

export type ManuscriptQuoteRef = {
  text: string;
  start_char: number;
  end_char: number;
};

type WordCountTarget = {
  min: number;
  max: number;
};

type StreamingManuscriptPanelProps = {
  chapterTitle: string;
  /**
   * 非流式回退正文（章节预览/草稿合并值），变化频率低。
   * 流式正文不再通过 props 传递，由组件内部直接订阅 sessionStore（PERF-09）。
   */
  fallbackText?: string;
  /**
   * 当前章节 id：传入时对流式正文做章节门控（null 表示当前无章节，不显示流式正文）；
   * 未传入（undefined，独立使用/测试场景）则不做门控。
   */
  chapterId?: string | null;
  annotations: ManuscriptAnnotation[];
  wordCountTarget: WordCountTarget;
  onQuoteSelection: (quote: ManuscriptQuoteRef) => void;
  relatedWorldRules?: RelatedWorldRule[];
  revisionDiff?: React.ReactNode;
  interruption?: {
    reason: string;
    position: number;
  } | null;
  isLoading?: boolean;
  isStreaming?: boolean;
  highlightedQuoteText?: string | null;
};

type ManuscriptRenderMetric = {
  textLength: number;
  annotationCount: number;
  wordCount: number;
  renderDurationMs: number;
  renderedAt: number;
};

declare global {
  interface Window {
    __novelforgePerformance?: {
      manuscriptRenders?: ManuscriptRenderMetric[];
    };
  }
}

const severityClass: Record<ManuscriptAnnotationSeverity, string> = {
  fatal: "bg-red-500/20",
  important: "bg-yellow-400/25",
  world_rule: "bg-purple-500/20",
  suggestion: "bg-zinc-400/20",
};
const QUOTE_ACTION_WIDTH = 152;

function countWords(text: string): number {
  return Array.from(text).filter((char) => !/\s/.test(char)).length;
}

/**
 * 按 annotation / 引用高亮边界预切分的分段结构。
 * 仅在 annotations 引用或引用高亮范围变化时重建（PERF-10），
 * 打字机步进只做可见范围内的轻量拼装，不再每帧重排边界。
 */
type ManuscriptSegment = {
  key: string;
  start: number;
  end: number;
  annotation: ManuscriptAnnotation | null;
  isQuote: boolean;
};

function buildManuscriptSegments(
  annotations: ManuscriptAnnotation[],
  quoteRange: { start: number; end: number } | null,
): ManuscriptSegment[] {
  const sorted = [...annotations]
    .filter((annotation) => annotation.end > annotation.start)
    .sort((left, right) => left.start - right.start);

  if (sorted.length === 0 && !quoteRange) {
    return [];
  }

  const boundaries = new Set<number>([0]);
  for (const annotation of sorted) {
    boundaries.add(annotation.start);
    boundaries.add(annotation.end);
  }
  if (quoteRange) {
    boundaries.add(quoteRange.start);
    boundaries.add(quoteRange.end);
  }

  const points = [...boundaries].sort((left, right) => left - right);
  const segments: ManuscriptSegment[] = [];

  for (let index = 0; index < points.length - 1; index += 1) {
    const start = points[index];
    const end = points[index + 1];
    if (start === end) {
      continue;
    }

    const annotation =
      sorted.find(
        (candidate) => start >= candidate.start && end <= candidate.end,
      ) ?? null;
    const isQuote = Boolean(
      quoteRange && start >= quoteRange.start && end <= quoteRange.end,
    );

    segments.push({
      key: annotation
        ? `a-${annotation.id}-${start}`
        : isQuote
          ? `q-${start}`
          : `t-${start}`,
      start,
      end,
      annotation,
      isQuote,
    });
  }

  return segments;
}

// 打字机每 tick 前进的字符数（PERF-10）：由逐字符步进改为 chunk 步进，
// 在保持视觉平滑的同时把 2000 字的揭示帧数从 ~2000 帧降到 ~60 帧。
const TYPEWRITER_CHUNK_CHARS = 32;
// 字数缓存低频刷新间隔：打字机每累计约 20 个 tick（约 0.5s）重算一次可见文本
// 字数，避免流式期间头部字数恒为 0，同时不做逐帧 O(n) 统计。
const WORD_COUNT_REFRESH_TICKS = 20;

export const StreamingManuscriptPanel = memo(function StreamingManuscriptPanel({
  chapterTitle,
  fallbackText = "",
  chapterId,
  annotations,
  wordCountTarget,
  onQuoteSelection,
  relatedWorldRules = [],
  revisionDiff = null,
  interruption = null,
  isLoading = false,
  isStreaming = false,
  highlightedQuoteText,
}: StreamingManuscriptPanelProps) {
  const { t } = useI18n();
  // 流式正文订阅下沉（PERF-09）：面板直连 sessionStore，Editor 不再逐 token 重渲染。
  const liveGeneratedText = useSessionStore((state) => state.liveGeneratedText);
  const text =
    chapterId === undefined || chapterId
      ? liveGeneratedText || fallbackText
      : "";
  const [selectedText, setSelectedText] = useState<string | null>(null);
  const [quoteActionPosition, setQuoteActionPosition] = useState<{
    left: number;
    top: number;
  } | null>(null);
  const [internalHighlightedQuote, setInternalHighlightedQuote] = useState<string | null>(null);
  const [visibleTextLength, setVisibleTextLength] = useState(isStreaming ? 0 : text.length);
  const [activeAnnotation, setActiveAnnotation] = useState<{
    annotation: ManuscriptAnnotation;
    quoteText: string;
    startChar: number;
    endChar: number;
  } | null>(null);
  const [activeAnnotationIndex, setActiveAnnotationIndex] = useState(-1);
  const [activeContentTab, setActiveContentTab] = useState<"manuscript" | "world-rules">(
    "manuscript",
  );
  useEffect(() => {
    if (!isStreaming) {
      setVisibleTextLength(text.length);
      return undefined;
    }

    setVisibleTextLength((currentLength) => Math.min(currentLength, text.length));
    const timer = window.setInterval(() => {
      setVisibleTextLength((currentLength) => {
        if (currentLength >= text.length) {
          window.clearInterval(timer);
          return currentLength;
        }

        return Math.min(text.length, currentLength + TYPEWRITER_CHUNK_CHARS);
      });
    }, 24);

    return () => window.clearInterval(timer);
  }, [isStreaming, text]);

  const visibleEnd = isStreaming
    ? Math.min(visibleTextLength, text.length)
    : text.length;
  const effectiveHighlightedQuote =
    highlightedQuoteText === undefined ? internalHighlightedQuote : highlightedQuoteText;
  // 引用高亮范围依赖全文内容；未设置引用时该计算为 O(1)。
  const quoteRange = useMemo(() => {
    if (!effectiveHighlightedQuote) {
      return null;
    }
    const quoteStart = text.indexOf(effectiveHighlightedQuote);
    if (quoteStart < 0) {
      return null;
    }
    return {
      start: quoteStart,
      end: quoteStart + effectiveHighlightedQuote.length,
    };
  }, [effectiveHighlightedQuote, text]);
  // 分段结构只随 annotations 引用 / 引用高亮范围重建，打字机期间保持稳定。
  const segments = useMemo(
    () => buildManuscriptSegments(annotations, quoteRange),
    [annotations, quoteRange],
  );
  const activateAnnotation = useCallback(
    (annotation: ManuscriptAnnotation, quoteText: string) => {
      setActiveAnnotation({
        annotation,
        quoteText,
        startChar: annotation.start,
        endChar: annotation.end,
      });
    },
    [],
  );
  // 已渲染分段节点缓存：文本为追加式增长时直接复用旧节点，
  // 每 tick 只重建可见边界处的尾部片段，避免全文 O(n) 重切片。
  const renderCacheRef = useRef<{
    segments: ManuscriptSegment[];
    baseText: string;
    nodes: Map<string, React.ReactNode>;
  } | null>(null);
  const annotatedRender = useMemo(() => {
    const startedAt = typeof performance !== "undefined" ? performance.now() : 0;
    let content: React.ReactNode;

    if (segments.length === 0) {
      content = text.slice(0, visibleEnd);
    } else {
      const cache = renderCacheRef.current;
      let nodeCache: Map<string, React.ReactNode>;
      if (cache && cache.segments === segments && text.startsWith(cache.baseText)) {
        cache.baseText = text;
        nodeCache = cache.nodes;
      } else {
        nodeCache = new Map();
        renderCacheRef.current = { segments, baseText: text, nodes: nodeCache };
      }
      const nodes: React.ReactNode[] = [];
      let lastEnd = 0;

      for (const segment of segments) {
        const start = Math.min(Math.max(segment.start, 0), visibleEnd);
        const end = Math.min(Math.max(segment.end, 0), visibleEnd);
        if (start >= end) {
          break;
        }
        lastEnd = end;

        const cachedNode = nodeCache.get(segment.key);
        if (cachedNode !== undefined && segment.end <= visibleEnd) {
          nodes.push(cachedNode);
          continue;
        }

        const chunk = text.slice(start, end);
        if (!segment.annotation && !segment.isQuote) {
          if (segment.end <= visibleEnd) {
            nodeCache.set(segment.key, chunk);
          }
          nodes.push(chunk);
          continue;
        }

        const annotation = segment.annotation;
        const node = (
          <mark
            key={segment.key}
            data-testid={segment.isQuote ? "quote-highlight" : `annotation-${annotation?.id}`}
            data-annotation-id={annotation?.id}
            tabIndex={annotation ? 0 : undefined}
            onMouseEnter={
              annotation
                ? () =>
                    activateAnnotation(
                      annotation,
                      text.slice(
                        annotation.start,
                        Math.min(annotation.end, visibleEnd),
                      ),
                    )
                : undefined
            }
            onFocus={
              annotation
                ? () =>
                    activateAnnotation(
                      annotation,
                      text.slice(
                        annotation.start,
                        Math.min(annotation.end, visibleEnd),
                      ),
                    )
                : undefined
            }
            title={
              annotation
                ? `${annotation.agent}: ${annotation.message}${
                    annotation.suggestion ? `\n${annotation.suggestion}` : ""
                  }`
                : undefined
            }
            className={clsx(
              "rounded-sm px-0.5 text-foreground transition-[background-color,opacity] duration-300",
              annotation ? severityClass[annotation.severity] : null,
              segment.isQuote ? "quote-highlight border border-dashed border-risk bg-risk/10" : null,
            )}
          >
            {chunk}
          </mark>
        );

        if (segment.end <= visibleEnd) {
          nodeCache.set(segment.key, node);
        }
        nodes.push(node);
      }

      if (lastEnd < visibleEnd) {
        nodes.push(text.slice(lastEnd, visibleEnd));
      }
      content = nodes;
    }

    const endedAt = typeof performance !== "undefined" ? performance.now() : startedAt;
    return {
      content,
      renderDurationMs: Math.max(0, endedAt - startedAt),
    };
  }, [activateAnnotation, isStreaming, segments, text, visibleEnd]);
  const annotatedText = annotatedRender.content;
  // 字数统计（PERF-10）：流式打字机期间不逐帧重算——文本为追加式增长时沿用
  // 上次计数，并按 WORD_COUNT_REFRESH_TICKS 低频刷新（或打字机追平全文时刷新，
  // 保证流结束/揭示完成时收敛到准确值）；文本被整体替换（切章回退、定稿刷新）
  // 或非流式渲染时才全量重新统计。
  const wordCountCacheRef = useRef({ text: "", count: 0 });
  const wordCountTickRef = useRef(0);
  let wordCount: number;
  if (isStreaming && text.startsWith(wordCountCacheRef.current.text)) {
    wordCount = wordCountCacheRef.current.count;
    wordCountTickRef.current += 1;
    const typewriterCaughtUp = visibleEnd >= text.length;
    if (
      wordCountTickRef.current >= WORD_COUNT_REFRESH_TICKS ||
      (typewriterCaughtUp && wordCountCacheRef.current.text !== text)
    ) {
      wordCountTickRef.current = 0;
      wordCount = countWords(text.slice(0, visibleEnd));
      wordCountCacheRef.current = { text, count: wordCount };
    }
  } else {
    wordCount = countWords(text);
    wordCountCacheRef.current = { text, count: wordCount };
    wordCountTickRef.current = 0;
  }
  const navigableAnnotations = useMemo(
    () =>
      [...annotations]
        .filter((annotation) => annotation.end > annotation.start)
        .sort((left, right) => left.start - right.start),
    [annotations],
  );

  useEffect(() => {
    // 流式打字机期间逐帧记录会造成每帧写入，这里只在定稿渲染时采样（PERF-10）。
    if (typeof window === "undefined" || isStreaming) {
      return;
    }

    window.__novelforgePerformance ??= {};
    const state = window.__novelforgePerformance;
    const manuscriptRenders = state.manuscriptRenders ?? [];
    state.manuscriptRenders = [
      ...manuscriptRenders.slice(-49),
      {
        textLength: text.length,
        annotationCount: annotations.length,
        wordCount,
        renderDurationMs: annotatedRender.renderDurationMs,
        renderedAt: typeof performance !== "undefined" ? performance.now() : Date.now(),
      },
    ];
  }, [
    annotatedRender.renderDurationMs,
    annotations.length,
    isStreaming,
    text.length,
    wordCount,
  ]);

  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      if (
        !event.altKey ||
        (event.key !== "ArrowDown" && event.key !== "ArrowUp") ||
        activeContentTab !== "manuscript" ||
        navigableAnnotations.length === 0
      ) {
        return;
      }

      event.preventDefault();
      const direction = event.key === "ArrowDown" ? 1 : -1;
      const nextIndex =
        activeAnnotationIndex < 0
          ? direction > 0
            ? 0
            : navigableAnnotations.length - 1
          : (activeAnnotationIndex + direction + navigableAnnotations.length) %
            navigableAnnotations.length;
      const annotation = navigableAnnotations[nextIndex];
      const quoteText = text.slice(annotation.start, annotation.end);

      setActiveAnnotationIndex(nextIndex);
      setActiveAnnotation({
        annotation,
        quoteText,
        startChar: annotation.start,
        endChar: annotation.end,
      });
      document.querySelector<HTMLElement>(`[data-annotation-id="${annotation.id}"]`)?.focus();
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [activeAnnotationIndex, activeContentTab, navigableAnnotations, text]);

  function captureSelection(event: MouseEvent<HTMLDivElement>) {
    const selection = window.getSelection();
    const nextSelectedText = selection?.toString().trim() ?? "";

    if (nextSelectedText.length < 5) {
      setSelectedText(null);
      setQuoteActionPosition(null);
      return;
    }

    const bounds = event.currentTarget.parentElement?.getBoundingClientRect();
    const maxLeft = Math.max(8, (bounds?.width ?? QUOTE_ACTION_WIDTH) - QUOTE_ACTION_WIDTH);
    const relativeLeft = bounds ? event.clientX - bounds.left : event.clientX;
    const relativeTop = bounds ? event.clientY - bounds.top : event.clientY;

    setSelectedText(nextSelectedText);
    setQuoteActionPosition({
      left: Math.min(maxLeft, Math.max(8, Math.round(relativeLeft))),
      top: Math.max(8, Math.round(relativeTop)),
    });
  }

  function quoteSelection() {
    if (!selectedText) {
      return;
    }

    setInternalHighlightedQuote(selectedText);
    const startChar = text.indexOf(selectedText);
    onQuoteSelection({
      text: selectedText,
      start_char: Math.max(0, startChar),
      end_char: Math.max(0, startChar) + selectedText.length,
    });
  }

  function quoteAnnotation() {
    if (!activeAnnotation) {
      return;
    }

    setInternalHighlightedQuote(activeAnnotation.quoteText);
    onQuoteSelection({
      text: activeAnnotation.quoteText,
      start_char: activeAnnotation.startChar,
      end_char: activeAnnotation.endChar,
    });
  }

  if (!isLoading && !isStreaming && text.trim().length === 0) {
    return (
      <section data-testid="streaming-manuscript" className="flex h-full min-h-0 flex-col overflow-hidden rounded-[18px] border border-white/[0.08] bg-[#060a0c]/78 shadow-[inset_0_1px_0_rgba(255,255,255,0.04)]">
        <header className="shrink-0 border-b border-white/[0.08] px-6 py-5">
          <p className="text-[11px] uppercase tracking-[0.18em] text-muted-foreground">
            Manuscript · {"chapter-draft"}
          </p>
          <h2 className="mt-2 text-xl font-semibold text-foreground">{t("manuscript.awaitingGeneration")}</h2>
        </header>
        <div data-testid="manuscript-canvas" className="relative min-h-0 flex-1 overflow-auto px-5 py-6 lg:px-8" data-lenis-prevent>
          <div className="mx-auto max-w-[820px] space-y-6">
            <p className="rounded-[14px] border border-dashed border-white/[0.08] px-4 py-5 text-sm text-muted-foreground">
              {t("manuscript.emptyBody")}
            </p>
          </div>
        </div>
      </section>
    );
  }

  return (
    <section className="flex min-h-[520px] flex-col overflow-hidden rounded-[14px] border border-white/[0.075] bg-[#090d11]">
      <header className="border-b border-white/[0.08] bg-white/[0.018] px-4 py-4 sm:px-6">
        <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
          <div className="min-w-0">
            <p className="text-xs font-medium text-muted-foreground">{t("manuscript.previewLabel")}</p>
            <h1 className="mt-1 text-lg font-semibold">{chapterTitle}</h1>
          </div>
          <div className="min-w-44">
            <p className="text-right text-sm font-semibold">
              {wordCount} / {wordCountTarget.min}-{wordCountTarget.max}
            </p>
            <div className="mt-2 h-1.5 overflow-hidden rounded-full bg-white/[0.055]">
              <div
                className="h-full rounded-full bg-[#dce7eb]"
                style={{
                  width: `${Math.min(100, (wordCount / Math.max(wordCountTarget.min, 1)) * 100)}%`,
                }}
              />
            </div>
          </div>
        </div>
      </header>

      <div className="border-b border-white/[0.08] bg-white/[0.012] px-4 py-3 sm:px-6">
        <div className="flex flex-col gap-3 xl:flex-row xl:items-center xl:justify-between">
          <div className="flex flex-wrap gap-2 text-xs font-semibold text-muted-foreground">
            <span className="rounded-md bg-red-500/20 px-2 py-1">{t("manuscript.legendFatal")}</span>
            <span className="rounded-md bg-yellow-400/25 px-2 py-1">{t("manuscript.legendWarning")}</span>
            <span className="rounded-md bg-purple-500/20 px-2 py-1">{t("manuscript.legendWorldRule")}</span>
            <span className="rounded-md bg-zinc-400/20 px-2 py-1">{t("manuscript.legendSuggestion")}</span>
          </div>
          <div role="tablist" aria-label={t("manuscript.tabsAria")} className="flex flex-wrap gap-2">
            <button
              type="button"
              role="tab"
              aria-selected={activeContentTab === "manuscript"}
              onClick={() => setActiveContentTab("manuscript")}
              className="focus-ring rounded-full border border-white/[0.075] px-3 py-1.5 text-[11px] font-semibold aria-selected:border-white/[0.18] aria-selected:bg-white/[0.09] aria-selected:text-foreground"
            >
              {t("manuscript.tabManuscript")}
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={activeContentTab === "world-rules"}
              onClick={() => setActiveContentTab("world-rules")}
              className="focus-ring rounded-full border border-white/[0.075] px-3 py-1.5 text-[11px] font-semibold aria-selected:border-white/[0.18] aria-selected:bg-white/[0.09] aria-selected:text-foreground"
            >
              {t("manuscript.tabWorldRules")}
            </button>
          </div>
        </div>
      </div>

      {revisionDiff}

      {interruption ? (
        <div className="border-b border-risk/30 bg-risk/10 px-6 py-3">
          <p className="text-sm font-semibold text-risk">{t("manuscript.interrupted")}</p>
          <p className="mt-1 text-xs font-semibold text-muted-foreground">
            {t("manuscript.interruptionDetail", {
              reason: interruption.reason,
              position: interruption.position,
            })}
          </p>
        </div>
      ) : null}

      <div
        data-testid="manuscript-content-panel"
        className="relative flex-1 overflow-auto p-4 sm:p-6"
      >
        {activeContentTab === "manuscript" ? (
          isLoading ? (
            <div
              role="status"
              aria-label={t("manuscript.manuscriptAria")}
              className="mx-auto max-w-3xl space-y-4 rounded-md border border-border bg-surface-raised p-5"
            >
              <span className="sr-only">{t("manuscript.loadingManuscript")}</span>
              {[0, 1, 2].map((line) => (
                <div
                  key={line}
                  data-testid="manuscript-skeleton-line"
                  className={clsx(
                    "h-5 animate-pulse rounded-full bg-muted",
                    line === 0 && "w-11/12",
                    line === 1 && "w-full",
                    line === 2 && "w-2/3",
                  )}
                />
              ))}
            </div>
          ) : (
            <div
              role="tabpanel"
              aria-label={t("manuscript.manuscriptAria")}
              data-testid="manuscript-text"
              onMouseUp={captureSelection}
              className="mx-auto max-w-3xl whitespace-pre-wrap font-serif text-[17px] leading-9 text-foreground"
            >
              {annotatedText}
            </div>
          )
        ) : (
          <div
            role="tabpanel"
            aria-label={t("manuscript.tabWorldRules")}
            className="mx-auto max-w-3xl space-y-3 text-sm"
          >
            {relatedWorldRules.length > 0 ? (
              relatedWorldRules.map((rule, index) => (
                <article
                  key={rule.id ?? `${rule.description}-${index}`}
                  className="rounded-md border border-border bg-surface px-4 py-3"
                >
                  <div className="flex flex-wrap items-center gap-2">
                    {rule.scope ? (
                      <span className="rounded-md bg-purple-500/20 px-2 py-1 text-xs font-semibold">
                        {rule.scope}
                      </span>
                    ) : null}
                    <span className="rounded-md bg-muted px-2 py-1 text-xs font-semibold text-muted-foreground">
                      {rule.breakable ? t("manuscript.breakable") : t("manuscript.notBreakable")}
                    </span>
                  </div>
                  <p className="mt-2 font-medium text-foreground">{rule.description}</p>
                </article>
              ))
            ) : (
              <p className="rounded-md border border-dashed border-border bg-background px-3 py-4 text-sm text-muted-foreground">
                {t("manuscript.noWorldRules")}
              </p>
            )}
          </div>
        )}

        {activeAnnotation && activeContentTab === "manuscript" ? (
          <aside
            role="dialog"
            aria-label={t("manuscript.annotationDialogAria")}
            className="sticky bottom-4 left-6 mt-4 max-w-md rounded-md border border-border bg-surface px-4 py-3 text-sm shadow"
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <p className="font-semibold text-foreground">{activeAnnotation.annotation.agent}</p>
              <span className="rounded-md bg-muted px-2 py-1 text-xs font-semibold text-muted-foreground">
                {activeAnnotation.annotation.severity}
              </span>
            </div>
            <p className="mt-2 text-foreground">{activeAnnotation.annotation.message}</p>
            {activeAnnotation.annotation.suggestion ? (
              <p className="mt-1 text-muted-foreground">{activeAnnotation.annotation.suggestion}</p>
            ) : null}
            <button
              type="button"
              onClick={quoteAnnotation}
              className="focus-ring mt-3 rounded-md border border-border px-3 py-1 text-xs font-semibold"
            >
              {t("manuscript.quoteAnnotation", { id: activeAnnotation.annotation.id })}
            </button>
          </aside>
        ) : null}

        {selectedText && activeContentTab === "manuscript" ? (
          <button
            type="button"
            onClick={quoteSelection}
            className="focus-ring absolute rounded-md bg-accent px-3 py-2 text-sm font-semibold text-accent-foreground shadow"
            style={
              quoteActionPosition
                ? {
                    left: `${quoteActionPosition.left}px`,
                    top: `${quoteActionPosition.top}px`,
                  }
                : undefined
            }
          >
            {t("manuscript.quoteAndRevise")}
          </button>
        ) : null}
      </div>
    </section>
  );
});
