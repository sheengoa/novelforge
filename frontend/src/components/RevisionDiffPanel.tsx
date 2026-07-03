import { useEffect, useRef, useState } from "react";

export type RevisionDiffHunk = {
  id: string;
  before: string;
  after: string;
};

type HunkDecision = "accepted" | "reverted";
type DiffViewMode = "inline" | "side-by-side";
type HunkFilter = "all" | "pending" | "accepted" | "reverted";

type RevisionDiffPanelProps = {
  hunks: RevisionDiffHunk[];
  onAccept: (hunkId: string, afterOverride?: string) => void;
  onRevert: (hunkId: string) => void;
};

type InlineDiff = {
  prefix: string;
  beforeChanged: string;
  afterChanged: string;
  suffix: string;
};

function computeInlineDiff(before: string, after: string): InlineDiff {
  let prefixLength = 0;
  const maxPrefix = Math.min(before.length, after.length);
  while (prefixLength < maxPrefix && before[prefixLength] === after[prefixLength]) {
    prefixLength += 1;
  }

  let suffixLength = 0;
  const maxSuffix = Math.min(before.length - prefixLength, after.length - prefixLength);
  while (
    suffixLength < maxSuffix &&
    before[before.length - 1 - suffixLength] === after[after.length - 1 - suffixLength]
  ) {
    suffixLength += 1;
  }

  if (suffixLength > 0 && before.length - prefixLength - suffixLength <= 1) {
    suffixLength -= 1;
  }

  return {
    prefix: before.slice(0, prefixLength),
    beforeChanged: before.slice(prefixLength, before.length - suffixLength),
    afterChanged: after.slice(prefixLength, after.length - suffixLength),
    suffix: before.slice(before.length - suffixLength),
  };
}

export function RevisionDiffPanel({ hunks, onAccept, onRevert }: RevisionDiffPanelProps) {
  const [decisions, setDecisions] = useState<Record<string, HunkDecision>>({});
  const [candidateEdits, setCandidateEdits] = useState<Record<string, string>>({});
  const [mergeOverrides, setMergeOverrides] = useState<Record<string, string>>({});
  const [activeHunkIndex, setActiveHunkIndex] = useState(0);
  const [viewMode, setViewMode] = useState<DiffViewMode>("inline");
  const [hunkFilter, setHunkFilter] = useState<HunkFilter>("all");
  const activeHunkRef = useRef<HTMLElement | null>(null);
  const mergedPreview = hunks.map((hunk) => {
    if (decisions[hunk.id] === "accepted") {
      return mergeOverrides[hunk.id] ?? candidateEdits[hunk.id] ?? hunk.after;
    }
    return hunk.before;
  });
  const filteredHunks = hunks.filter((hunk) => {
    const decision = decisions[hunk.id];
    if (hunkFilter === "all") {
      return true;
    }
    if (hunkFilter === "pending") {
      return decision === undefined;
    }
    return decision === hunkFilter;
  });
  const activeHunkIndexInRange =
    filteredHunks.length === 0 ? 0 : Math.min(activeHunkIndex, filteredHunks.length - 1);
  const activeHunk = filteredHunks[activeHunkIndexInRange];

  useEffect(() => {
    activeHunkRef.current?.scrollIntoView?.({
      block: "nearest",
      behavior: "smooth",
    });
  }, [activeHunk?.id]);

  function acceptHunk(hunk: RevisionDiffHunk) {
    const editedAfter = candidateEdits[hunk.id];
    if (editedAfter !== undefined && editedAfter !== hunk.after) {
      onAccept(hunk.id, editedAfter);
    } else {
      onAccept(hunk.id);
    }
    setDecisions((current) => ({ ...current, [hunk.id]: "accepted" }));
    setMergeOverrides((current) => {
      const { [hunk.id]: _, ...remaining } = current;
      return remaining;
    });
  }

  function keepBothHunk(hunk: RevisionDiffHunk) {
    const candidateAfter = candidateEdits[hunk.id] ?? hunk.after;
    const combined = hunk.before === candidateAfter ? hunk.before : `${hunk.before}\n${candidateAfter}`;
    onAccept(hunk.id, combined);
    setMergeOverrides((current) => ({ ...current, [hunk.id]: combined }));
    setDecisions((current) => ({ ...current, [hunk.id]: "accepted" }));
  }

  function revertHunk(hunkId: string) {
    onRevert(hunkId);
    setDecisions((current) => ({ ...current, [hunkId]: "reverted" }));
  }

  function acceptAll() {
    filteredHunks.forEach((hunk) => acceptHunk(hunk));
  }

  function revertAll() {
    filteredHunks.forEach((hunk) => {
      if (decisions[hunk.id] !== "accepted") {
        revertHunk(hunk.id);
      }
    });
  }

  function goToPreviousHunk() {
    setActiveHunkIndex((current) => Math.max(0, current - 1));
  }

  function goToNextHunk() {
    setActiveHunkIndex((current) => Math.min(filteredHunks.length - 1, current + 1));
  }

  function setFilter(filter: HunkFilter) {
    setHunkFilter(filter);
    setActiveHunkIndex(0);
  }

  return (
    <section
      aria-label="返修 Diff 面板"
      tabIndex={0}
      onKeyDown={(event) => {
        if (event.target instanceof HTMLTextAreaElement) {
          return;
        }
        if (!event.altKey) {
          const isMergeShortcut = event.ctrlKey || event.metaKey;
          if (!isMergeShortcut || activeHunk === undefined) {
            return;
          }
          if (event.key === "Enter" && decisions[activeHunk.id] !== "accepted") {
            event.preventDefault();
            acceptHunk(activeHunk);
          }
          if (event.key === "Backspace" && decisions[activeHunk.id] !== "reverted") {
            event.preventDefault();
            revertHunk(activeHunk.id);
          }
          return;
        }
        if (event.key === "ArrowDown") {
          event.preventDefault();
          goToNextHunk();
        }
        if (event.key === "ArrowUp") {
          event.preventDefault();
          goToPreviousHunk();
        }
      }}
      className="border-b border-border bg-surface px-6 py-4"
    >
      <div className="mb-3 flex items-center justify-between gap-3">
        <div>
          <p className="text-xs font-semibold uppercase text-muted-foreground">返修对比</p>
          <h2 className="mt-1 text-base font-semibold">返修 Diff</h2>
        </div>
        <div className="flex flex-wrap items-center justify-end gap-2">
          {hunks.length > 0 ? (
            <>
              <button
                type="button"
                onClick={() => setViewMode("inline")}
                aria-current={viewMode === "inline" ? "true" : undefined}
                className="focus-ring rounded-md border border-border px-3 py-1 text-xs font-semibold aria-current:bg-muted"
              >
                内联视图
              </button>
              <button
                type="button"
                onClick={() => setViewMode("side-by-side")}
                aria-current={viewMode === "side-by-side" ? "true" : undefined}
                className="focus-ring rounded-md border border-border px-3 py-1 text-xs font-semibold aria-current:bg-muted"
              >
                并排视图
              </button>
              <button
                type="button"
                onClick={() => setFilter("all")}
                aria-current={hunkFilter === "all" ? "true" : undefined}
                className="focus-ring rounded-md border border-border px-3 py-1 text-xs font-semibold aria-current:bg-muted"
              >
                全部差异
              </button>
              <button
                type="button"
                onClick={() => setFilter("pending")}
                aria-current={hunkFilter === "pending" ? "true" : undefined}
                className="focus-ring rounded-md border border-border px-3 py-1 text-xs font-semibold aria-current:bg-muted"
              >
                仅待处理
              </button>
              <button
                type="button"
                onClick={() => setFilter("accepted")}
                aria-current={hunkFilter === "accepted" ? "true" : undefined}
                className="focus-ring rounded-md border border-border px-3 py-1 text-xs font-semibold aria-current:bg-muted"
              >
                仅已确认
              </button>
              <button
                type="button"
                onClick={() => setFilter("reverted")}
                aria-current={hunkFilter === "reverted" ? "true" : undefined}
                className="focus-ring rounded-md border border-border px-3 py-1 text-xs font-semibold aria-current:bg-muted"
              >
                仅已回退
              </button>
              <button
                type="button"
                onClick={goToPreviousHunk}
                disabled={activeHunkIndexInRange === 0}
                className="focus-ring rounded-md border border-border px-3 py-1 text-xs font-semibold"
              >
                上一处
              </button>
              <span className="rounded-md bg-muted px-2 py-1 text-xs font-semibold text-muted-foreground">
                {filteredHunks.length === 0 ? 0 : activeHunkIndexInRange + 1} /{" "}
                {filteredHunks.length}
              </span>
              <button
                type="button"
                onClick={goToNextHunk}
                disabled={activeHunkIndexInRange >= filteredHunks.length - 1}
                className="focus-ring rounded-md border border-border px-3 py-1 text-xs font-semibold"
              >
                下一处
              </button>
              <button
                type="button"
                onClick={revertAll}
                className="focus-ring rounded-md border border-border px-3 py-1 text-xs font-semibold"
              >
                全部回退
              </button>
              <button
                type="button"
                onClick={acceptAll}
                className="focus-ring rounded-md bg-accent px-3 py-1 text-xs font-semibold text-accent-foreground"
              >
                全部确认
              </button>
            </>
          ) : null}
          <span className="rounded-md bg-muted px-2 py-1 text-xs font-semibold text-muted-foreground">
            {filteredHunks.length} 段
          </span>
        </div>
      </div>

      {hunks.length === 0 ? (
        <p className="rounded-md border border-dashed border-border bg-background px-3 py-4 text-sm text-muted-foreground">
          暂无返修差异
        </p>
      ) : filteredHunks.length === 0 ? (
        <p className="rounded-md border border-dashed border-border bg-background px-3 py-4 text-sm text-muted-foreground">
          当前筛选下暂无返修差异
        </p>
      ) : (
        <div className="space-y-3">
          <div className="rounded-md border border-border bg-background px-3 py-2">
            <p className="text-xs font-semibold text-muted-foreground">合并结果预览</p>
            <div
              aria-label="合并结果预览"
              className="mt-2 whitespace-pre-wrap rounded-md bg-surface px-3 py-2 font-mono text-sm leading-7 text-foreground"
            >
              {mergedPreview.join("\n")}
            </div>
          </div>
          {filteredHunks.map((hunk, index) => {
            const candidateAfter = candidateEdits[hunk.id] ?? hunk.after;
            const inlineDiff = computeInlineDiff(hunk.before, candidateAfter);
            const isActive = index === activeHunkIndexInRange;

            return (
              <article
                key={hunk.id}
                ref={isActive ? activeHunkRef : null}
                data-testid={`revision-hunk-${hunk.id}`}
                aria-current={isActive ? "true" : undefined}
                className={`overflow-hidden rounded-md border ${
                  isActive ? "border-accent shadow-sm" : "border-border"
                }`}
              >
                <div className="flex items-center justify-between border-b border-border bg-background px-3 py-2">
                  <span className="font-mono text-xs font-semibold text-muted-foreground">
                    {hunk.id}
                  </span>
                  <span className="rounded-md bg-muted px-2 py-1 text-xs font-semibold text-muted-foreground">
                    {decisions[hunk.id] === "accepted"
                      ? "已确认"
                      : decisions[hunk.id] === "reverted"
                        ? "已回退"
                        : "待处理"}
                  </span>
                </div>
                {viewMode === "side-by-side" ? (
                  <div className="grid gap-px bg-border text-sm leading-7 md:grid-cols-2">
                    <div className="bg-red-500/10">
                      <p className="border-b border-border px-3 py-1 text-xs font-semibold text-muted-foreground">
                        原文
                      </p>
                      <p className="px-3 py-2 font-mono text-red-900 dark:text-red-100">
                        {hunk.before}
                      </p>
                    </div>
                    <div className="bg-green-500/10">
                      <p className="border-b border-border px-3 py-1 text-xs font-semibold text-muted-foreground">
                        改写
                      </p>
                      <p className="px-3 py-2 font-mono text-green-900 dark:text-green-100">
                        {candidateAfter}
                      </p>
                    </div>
                  </div>
                ) : (
                  <div className="grid text-sm leading-7">
                    <p className="bg-red-500/15 px-3 py-2 font-mono text-red-900 dark:text-red-100">
                      - {inlineDiff.prefix}
                      <span className="rounded bg-red-500/25 px-0.5 line-through">
                        {inlineDiff.beforeChanged}
                      </span>
                      {inlineDiff.suffix}
                    </p>
                    <p className="bg-green-500/15 px-3 py-2 font-mono text-green-900 dark:text-green-100">
                      + {inlineDiff.prefix}
                      <span className="rounded bg-green-500/25 px-0.5">
                        {inlineDiff.afterChanged}
                      </span>
                      {inlineDiff.suffix}
                    </p>
                  </div>
                )}
                <label className="block border-t border-border bg-background px-3 py-2 text-xs font-semibold text-muted-foreground">
                  编辑 {hunk.id} 候选文本
                  <textarea
                    value={candidateAfter}
                    onChange={(event) =>
                      setCandidateEdits((current) => ({
                        ...current,
                        [hunk.id]: event.target.value,
                      }))
                    }
                    className="focus-ring mt-2 min-h-20 w-full resize-y rounded-md border border-border bg-surface px-3 py-2 font-mono text-sm leading-6 text-foreground"
                  />
                </label>
                <div className="flex flex-wrap justify-end gap-2 border-t border-border bg-background px-3 py-2">
                  <button
                    type="button"
                    onClick={() => revertHunk(hunk.id)}
                    disabled={decisions[hunk.id] === "reverted"}
                    className="focus-ring rounded-md border border-border px-3 py-1 text-xs font-semibold"
                  >
                    回退此段
                  </button>
                  <button
                    type="button"
                    onClick={() => keepBothHunk(hunk)}
                    disabled={decisions[hunk.id] === "accepted"}
                    className="focus-ring rounded-md border border-border px-3 py-1 text-xs font-semibold"
                  >
                    保留两者
                  </button>
                  <button
                    type="button"
                    onClick={() => acceptHunk(hunk)}
                    disabled={decisions[hunk.id] === "accepted"}
                    className="focus-ring rounded-md bg-accent px-3 py-1 text-xs font-semibold text-accent-foreground"
                  >
                    确认此段
                  </button>
                </div>
              </article>
            );
          })}
        </div>
      )}
    </section>
  );
}
