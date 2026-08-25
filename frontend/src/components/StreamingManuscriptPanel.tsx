import { type MouseEvent, useEffect, useMemo, useState } from "react";
import { clsx } from "clsx";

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
  text: string;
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

function renderAnnotatedText(
  text: string,
  annotations: ManuscriptAnnotation[],
  highlightedQuote: string | null,
  onActivateAnnotation: (annotation: ManuscriptAnnotation, quoteText: string) => void,
) {
  if (annotations.length === 0 && !highlightedQuote) {
    return text;
  }

  const sorted = [...annotations]
    .filter((annotation) => annotation.end > annotation.start)
    .sort((left, right) => left.start - right.start);
  const nodes: React.ReactNode[] = [];
  const quoteStart = highlightedQuote ? text.indexOf(highlightedQuote) : -1;
  const quoteEnd = quoteStart >= 0 && highlightedQuote ? quoteStart + highlightedQuote.length : -1;
  const boundaries = new Set([0, text.length]);

  for (const annotation of sorted) {
    boundaries.add(Math.max(0, Math.min(annotation.start, text.length)));
    boundaries.add(Math.max(0, Math.min(annotation.end, text.length)));
  }
  if (quoteStart >= 0) {
    boundaries.add(quoteStart);
    boundaries.add(quoteEnd);
  }

  const points = [...boundaries].sort((left, right) => left - right);

  for (let index = 0; index < points.length - 1; index += 1) {
    const start = points[index];
    const end = points[index + 1];
    if (start === end) {
      continue;
    }

    const annotation = sorted.find(
      (candidate) => start >= candidate.start && end <= candidate.end,
    );
    const isQuote = quoteStart >= 0 && start >= quoteStart && end <= quoteEnd;
    const chunk = text.slice(start, end);

    if (!annotation && !isQuote) {
      nodes.push(chunk);
      continue;
    }

    nodes.push(
      <mark
        key={`${start}-${end}`}
        data-testid={isQuote ? "quote-highlight" : `annotation-${annotation?.id}`}
        data-annotation-id={annotation?.id}
        tabIndex={annotation ? 0 : undefined}
        onMouseEnter={
          annotation
            ? () => onActivateAnnotation(annotation, text.slice(annotation.start, annotation.end))
            : undefined
        }
        onFocus={
          annotation
            ? () => onActivateAnnotation(annotation, text.slice(annotation.start, annotation.end))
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
          isQuote ? "quote-highlight border border-dashed border-risk bg-risk/10" : null,
        )}
      >
        {chunk}
      </mark>,
    );
  }

  return nodes;
}

export function StreamingManuscriptPanel({
  chapterTitle,
  text,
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

        return currentLength + 1;
      });
    }, 24);

    return () => window.clearInterval(timer);
  }, [isStreaming, text]);

  const visibleText = isStreaming ? text.slice(0, visibleTextLength) : text;
  const visibleAnnotations = useMemo(
    () =>
      annotations
        .filter((annotation) => annotation.start < visibleText.length)
        .map((annotation) => ({
          ...annotation,
          end: Math.min(annotation.end, visibleText.length),
        })),
    [annotations, visibleText.length],
  );
  const effectiveHighlightedQuote =
    highlightedQuoteText === undefined ? internalHighlightedQuote : highlightedQuoteText;
  const annotatedRender = useMemo(() => {
    const startedAt = typeof performance !== "undefined" ? performance.now() : 0;
    const content = renderAnnotatedText(
      visibleText,
      visibleAnnotations,
      effectiveHighlightedQuote,
      (annotation, quoteText) =>
        setActiveAnnotation({
          annotation,
          quoteText,
          startChar: annotation.start,
          endChar: annotation.end,
        }),
    );
    const endedAt = typeof performance !== "undefined" ? performance.now() : startedAt;
    return {
      content,
      renderDurationMs: Math.max(0, endedAt - startedAt),
    };
  }, [effectiveHighlightedQuote, visibleAnnotations, visibleText]);
  const annotatedText = annotatedRender.content;
  const wordCount = countWords(text);
  const navigableAnnotations = useMemo(
    () =>
      [...annotations]
        .filter((annotation) => annotation.end > annotation.start)
        .sort((left, right) => left.start - right.start),
    [annotations],
  );

  useEffect(() => {
    if (typeof window === "undefined") {
      return;
    }

    const state = (window.__novelforgePerformance ??= {});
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
  }, [annotatedRender.renderDurationMs, annotations.length, text.length, wordCount]);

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
          <h2 className="mt-2 text-xl font-semibold text-foreground">等待生成章节</h2>
        </header>
        <div data-testid="manuscript-canvas" className="relative min-h-0 flex-1 overflow-auto px-5 py-6 lg:px-8" data-lenis-prevent>
          <div className="mx-auto max-w-[820px] space-y-6">
            <p className="rounded-[14px] border border-dashed border-white/[0.08] px-4 py-5 text-sm text-muted-foreground">
              还没有章节正文，先生成一章。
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
            <p className="text-xs font-medium text-muted-foreground">正文预览</p>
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
            <span className="rounded-md bg-red-500/20 px-2 py-1">致命矛盾</span>
            <span className="rounded-md bg-yellow-400/25 px-2 py-1">警告</span>
            <span className="rounded-md bg-purple-500/20 px-2 py-1">世界规则</span>
            <span className="rounded-md bg-zinc-400/20 px-2 py-1">建议</span>
          </div>
          <div role="tablist" aria-label="正文预览标签" className="flex flex-wrap gap-2">
            <button
              type="button"
              role="tab"
              aria-selected={activeContentTab === "manuscript"}
              onClick={() => setActiveContentTab("manuscript")}
              className="focus-ring rounded-full border border-white/[0.075] px-3 py-1.5 text-[11px] font-semibold aria-selected:border-white/[0.18] aria-selected:bg-white/[0.09] aria-selected:text-foreground"
            >
              正文
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={activeContentTab === "world-rules"}
              onClick={() => setActiveContentTab("world-rules")}
              className="focus-ring rounded-full border border-white/[0.075] px-3 py-1.5 text-[11px] font-semibold aria-selected:border-white/[0.18] aria-selected:bg-white/[0.09] aria-selected:text-foreground"
            >
              世界规则
            </button>
          </div>
        </div>
      </div>

      {revisionDiff}

      {interruption ? (
        <div className="border-b border-risk/30 bg-risk/10 px-6 py-3">
          <p className="text-sm font-semibold text-risk">生成已中断，等待返修结果</p>
          <p className="mt-1 text-xs font-semibold text-muted-foreground">
            {interruption.reason} · 位置 {interruption.position}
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
              aria-label="正文"
              className="mx-auto max-w-3xl space-y-4 rounded-md border border-border bg-surface-raised p-5"
            >
              <span className="sr-only">正文加载中</span>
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
              aria-label="正文"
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
            aria-label="世界规则"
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
                      {rule.breakable ? "可打破" : "不可打破"}
                    </span>
                  </div>
                  <p className="mt-2 font-medium text-foreground">{rule.description}</p>
                </article>
              ))
            ) : (
              <p className="rounded-md border border-dashed border-border bg-background px-3 py-4 text-sm text-muted-foreground">
                本章暂无绑定世界规则
              </p>
            )}
          </div>
        )}

        {activeAnnotation && activeContentTab === "manuscript" ? (
          <aside
            role="dialog"
            aria-label="审查标记详情"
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
              引用 {activeAnnotation.annotation.id} 标记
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
            引用并修改
          </button>
        ) : null}
      </div>
    </section>
  );
}
