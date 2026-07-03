import { ArrowLeft, GitBranch } from "lucide-react";
import { useState } from "react";

import { mergeSelectedMasterOutlineBranch } from "../api/client";
import { useSessionStore, type MasterOutlineBranchDetailContext } from "../stores/sessionStore";

type BranchDiffDecision = "use_branch" | "keep_main";

export function MasterOutlineBranchDetail() {
  const context = useSessionStore((state) => state.masterOutlineBranchDetailContext);
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const setCurrentPage = useSessionStore((state) => state.setCurrentPage);
  const [decisions, setDecisions] = useState<Record<string, BranchDiffDecision>>({});
  const [submitError, setSubmitError] = useState<string | null>(null);
  const diffItems = context?.diff_items ?? [];
  const resolvedCount = diffItems.filter((item) => decisions[diffDecisionKey(item)]).length;
  const diffSummary = summarizeDiffItems(diffItems);
  const diffGroups = groupDiffItemsByKind(diffItems);
  const decisionPreviewItems = diffItems.flatMap((item) => {
    const decision = decisions[diffDecisionKey(item)];
    if (!decision) {
      return [];
    }
    return [
      {
        key: diffDecisionKey(item),
        label: item.label,
        value: decision === "use_branch" ? item.after || "删除" : item.before || "新增",
      },
    ];
  });

  function setDecision(
    item: NonNullable<MasterOutlineBranchDetailContext["diff_items"]>[number],
    decision: BranchDiffDecision,
  ) {
    setDecisions((current) => ({
      ...current,
      [diffDecisionKey(item)]: decision,
    }));
  }

  async function handleSubmitSelectedMerge() {
    if (!currentNovelId || !context) {
      return;
    }

    const selections = diffItems.flatMap((item) => {
      const decision = decisions[diffDecisionKey(item)];
      return decision ? [{ kind: item.kind, label: item.label, decision }] : [];
    });

    try {
      setSubmitError(null);
      await mergeSelectedMasterOutlineBranch(currentNovelId, context.id, { selections });
      setCurrentPage("plot-lines");
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : "无法提交逐项合并");
    }
  }

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <section className="flex flex-col gap-4 border-b border-border pb-6 sm:flex-row sm:items-end sm:justify-between">
        <div className="min-w-0">
          <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
            <GitBranch aria-hidden="true" className="h-4 w-4" />
            总纲分支
          </div>
          <h1 className="mt-2 text-3xl font-semibold leading-tight sm:text-4xl">
            总纲分支详情页
          </h1>
        </div>
        <button
          type="button"
          onClick={() => setCurrentPage("plot-lines")}
          className="focus-ring inline-flex h-10 items-center justify-center gap-2 rounded-md border border-border bg-surface px-3 text-sm font-semibold transition hover:bg-surface-raised"
        >
          <ArrowLeft aria-hidden="true" className="h-4 w-4" />
          返回故事线
        </button>
      </section>

      {!context ? (
        <div className="workbench-panel rounded-lg p-5 text-sm font-semibold text-muted-foreground">
          暂无总纲分支上下文
        </div>
      ) : (
        <div className="grid gap-4 lg:grid-cols-[minmax(0,0.85fr)_minmax(0,1.15fr)]">
          <section className="workbench-panel rounded-lg p-5">
            <p className="text-sm font-semibold">分支摘要</p>
            <div className="mt-3 grid gap-2 text-sm text-muted-foreground">
              <p className="rounded-md bg-surface-raised px-3 py-2 font-semibold text-foreground">
                分支：{context.label}
              </p>
              <p className="rounded-md bg-surface-raised px-3 py-2">
                来源：{context.parent_label ?? "主线"}
              </p>
              <p className="rounded-md bg-surface-raised px-3 py-2">状态：{context.status}</p>
              <p className="rounded-md bg-surface-raised px-3 py-2">
                冲突：{context.conflict_count ?? 0} 处
              </p>
            </div>
            <p className="mt-4 text-sm leading-6 text-muted-foreground">
              {context.diff_summary ?? "暂无分支对比摘要"}
            </p>
          </section>

          <section className="workbench-panel rounded-lg p-5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <p className="text-sm font-semibold">结构化差异</p>
              <span className="rounded-md bg-muted px-2 py-1 text-xs font-semibold text-muted-foreground">
                已处理 {resolvedCount} / {diffItems.length} 项
              </span>
            </div>
            {diffItems.length > 0 ? (
              <div className="mt-4 rounded-md border border-border bg-surface-raised p-3">
                <p className="text-sm font-semibold">差异类型汇总</p>
                <div className="mt-3 flex flex-wrap gap-2 text-xs font-semibold text-muted-foreground">
                  <span className="rounded-md bg-background px-2 py-1">
                    新增 {diffSummary.added}
                  </span>
                  <span className="rounded-md bg-background px-2 py-1">
                    删除 {diffSummary.removed}
                  </span>
                  <span className="rounded-md bg-background px-2 py-1">
                    变更 {diffSummary.changed}
                  </span>
                </div>
                <div className="mt-3 flex flex-wrap gap-2 text-xs font-semibold text-muted-foreground">
                  {diffGroups.map((group) => (
                    <span key={group.kind} className="rounded-md bg-muted px-2 py-1">
                      {group.kind} · {group.items.length} 项
                    </span>
                  ))}
                </div>
              </div>
            ) : null}
            {diffItems.length > 0 ? (
              <div className="mt-4 grid gap-3">
                {diffItems.map((item) => {
                  const decision = decisions[diffDecisionKey(item)];
                  const kind = diffItemChangeKind(item);
                  return (
                    <article
                      key={diffDecisionKey(item)}
                      className="rounded-md border border-border bg-surface-raised p-3"
                    >
                      <div className="flex flex-wrap items-center gap-2">
                        <p className="text-sm font-semibold">{item.label}</p>
                        <span className="rounded-md bg-muted px-2 py-1 text-xs font-semibold text-muted-foreground">
                          {changeKindLabel(kind)}
                        </span>
                      </div>
                      <div className="mt-2 grid gap-2 text-sm text-muted-foreground">
                        <p className="rounded-md bg-background px-3 py-2">
                          主线：{item.before || "新增"}
                        </p>
                        <p className="rounded-md bg-background px-3 py-2">
                          分支：{item.after || "删除"}
                        </p>
                      </div>
                      <div className="mt-3 flex flex-wrap items-center gap-2">
                        <button
                          type="button"
                          aria-label={`${item.label} 采用分支`}
                          onClick={() => setDecision(item, "use_branch")}
                          className="focus-ring rounded-md bg-accent px-2 py-1 text-xs font-semibold text-accent-foreground"
                        >
                          采用分支
                        </button>
                        <button
                          type="button"
                          aria-label={`${item.label} 保留主线`}
                          onClick={() => setDecision(item, "keep_main")}
                          className="focus-ring rounded-md border border-border px-2 py-1 text-xs font-semibold"
                        >
                          保留主线
                        </button>
                        {decision ? (
                          <span className="rounded-md bg-muted px-2 py-1 text-xs font-semibold text-muted-foreground">
                            {item.label}：{decision === "use_branch" ? "采用分支" : "保留主线"}
                          </span>
                        ) : null}
                      </div>
                    </article>
                  );
                })}
              </div>
            ) : (
              <p className="mt-4 rounded-md bg-surface-raised px-3 py-2 text-sm text-muted-foreground">
                暂无结构化差异项
              </p>
            )}
            <div className="mt-4 rounded-md border border-border bg-surface-raised p-3">
              <p className="text-sm font-semibold">合并决策预览</p>
              {decisionPreviewItems.length > 0 ? (
                <div className="mt-3 grid gap-2 text-sm text-muted-foreground">
                  {decisionPreviewItems.map((item) => (
                    <p key={item.key} className="rounded-md bg-background px-3 py-2">
                      {item.label} → {item.value}
                    </p>
                  ))}
                </div>
              ) : (
                <p className="mt-3 rounded-md bg-background px-3 py-2 text-sm text-muted-foreground">
                  尚未选择任何差异项
                </p>
              )}
            </div>
            <div className="mt-5 flex flex-wrap items-center gap-3">
              <button
                type="button"
                onClick={() => void handleSubmitSelectedMerge()}
                disabled={resolvedCount === 0}
                className="focus-ring inline-flex h-10 items-center justify-center rounded-md bg-primary px-3 text-sm font-semibold text-primary-foreground disabled:cursor-not-allowed disabled:opacity-50"
              >
                提交逐项合并
              </button>
              {submitError ? (
                <p role="alert" className="text-sm font-semibold text-blocker">
                  {submitError}
                </p>
              ) : null}
            </div>
          </section>
        </div>
      )}
    </div>
  );
}

function diffDecisionKey(
  item: NonNullable<MasterOutlineBranchDetailContext["diff_items"]>[number],
) {
  return `${item.kind}:${item.label}:${item.before}:${item.after}`;
}

function diffItemChangeKind(
  item: NonNullable<MasterOutlineBranchDetailContext["diff_items"]>[number],
) {
  if (!item.before && item.after) {
    return "added";
  }
  if (item.before && !item.after) {
    return "removed";
  }
  return "changed";
}

function changeKindLabel(kind: ReturnType<typeof diffItemChangeKind>) {
  if (kind === "added") {
    return "新增";
  }
  if (kind === "removed") {
    return "删除";
  }
  return "变更";
}

function summarizeDiffItems(
  items: NonNullable<MasterOutlineBranchDetailContext["diff_items"]>,
) {
  return items.reduce(
    (summary, item) => {
      const kind = diffItemChangeKind(item);
      return { ...summary, [kind]: summary[kind] + 1 };
    },
    { added: 0, removed: 0, changed: 0 },
  );
}

function groupDiffItemsByKind(
  items: NonNullable<MasterOutlineBranchDetailContext["diff_items"]>,
) {
  const groups = new Map<string, NonNullable<MasterOutlineBranchDetailContext["diff_items"]>>();
  for (const item of items) {
    groups.set(item.kind, [...(groups.get(item.kind) ?? []), item]);
  }

  return Array.from(groups.entries()).map(([kind, groupItems]) => ({
    kind,
    items: groupItems,
  }));
}
