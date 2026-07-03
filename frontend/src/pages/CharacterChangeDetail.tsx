import { useState } from "react";
import { ArrowLeft } from "lucide-react";

import { resolveIntervention } from "../api/client";
import { useSessionStore } from "../stores/sessionStore";
import {
  type CharacterFieldConflict,
  characterChangeDetailFromDescription,
  groupCharacterConflicts,
} from "../utils/characterChange";

type CharacterConflictResolution = "keep_existing" | "use_candidate";

function characterFieldConflictKey(conflict: CharacterFieldConflict) {
  return [
    conflict.category,
    conflict.field,
    conflict.currentValue,
    conflict.candidateValue,
    conflict.raw,
  ].join("\u0000");
}

export function CharacterChangeDetail() {
  const context = useSessionStore((state) => state.characterChangeDetailContext);
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const setCurrentPage = useSessionStore((state) => state.setCurrentPage);
  const [fieldConflictResolutions, setFieldConflictResolutions] = useState<
    Record<string, CharacterConflictResolution>
  >({});
  const [submitStatus, setSubmitStatus] = useState<string | null>(null);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [isSubmitting, setIsSubmitting] = useState(false);
  const detail = characterChangeDetailFromDescription(context?.description ?? "");
  const conflictGroups = groupCharacterConflicts(detail.conflicts);
  const canResolve = Boolean(currentNovelId && context?.interventionId);
  const fieldDecisionPreview = detail.fieldConflicts.flatMap((conflict) => {
    const resolution = fieldConflictResolutions[characterFieldConflictKey(conflict)];
    if (!resolution) {
      return [];
    }
    return [
      {
        key: characterFieldConflictKey(conflict),
        text:
          resolution === "keep_existing"
            ? `${conflict.field}：保留当前值 ${conflict.currentValue}`
            : `${conflict.field}：采用候选值 ${conflict.candidateValue}`,
      },
    ];
  });

  function setFieldConflictResolution(
    conflict: CharacterFieldConflict,
    resolution: CharacterConflictResolution,
  ) {
    setFieldConflictResolutions((current) => ({
      ...current,
      [characterFieldConflictKey(conflict)]: resolution,
    }));
  }

  function setAllFieldConflictResolutions(resolution: CharacterConflictResolution) {
    setFieldConflictResolutions((current) => {
      const next = { ...current };
      for (const conflict of detail.fieldConflicts) {
        next[characterFieldConflictKey(conflict)] = resolution;
      }
      return next;
    });
  }

  async function handleResolve(decision: "approve" | "reject") {
    if (!currentNovelId || !context?.interventionId) {
      return;
    }

    setIsSubmitting(true);
    setSubmitError(null);
    try {
      const fieldResolutions = detail.fieldConflicts.flatMap((conflict) => {
        const resolution = fieldConflictResolutions[characterFieldConflictKey(conflict)];
        return resolution
          ? [
              {
                category: conflict.category,
                field: conflict.field,
                resolution,
                current_value: conflict.currentValue,
                candidate_value: conflict.candidateValue,
              },
            ]
          : [];
      });
      await resolveIntervention(currentNovelId, context.interventionId, {
        decision,
        decision_note:
          fieldResolutions.length > 0
            ? JSON.stringify({ field_conflict_resolutions: fieldResolutions })
            : null,
      });
      setSubmitStatus(`审批已提交：${decision}`);
      setCurrentPage("editor");
    } catch {
      setSubmitError("审批提交失败，请稍后重试");
    } finally {
      setIsSubmitting(false);
    }
  }

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <section className="flex flex-col gap-4 border-b border-border pb-6 sm:flex-row sm:items-end sm:justify-between">
        <div className="min-w-0">
          <p className="text-sm font-medium text-muted-foreground">人物审批</p>
          <h1 className="mt-2 text-3xl font-semibold leading-tight sm:text-4xl">
            人物变更详情页
          </h1>
          {context?.interventionId ? (
            <p className="mt-2 font-mono text-xs text-muted-foreground">
              审批记录：{context.interventionId.slice(0, 8)}
            </p>
          ) : null}
        </div>
        <button
          type="button"
          onClick={() => setCurrentPage("editor")}
          className="focus-ring inline-flex h-10 items-center justify-center gap-2 rounded-md border border-border bg-surface px-3 text-sm font-semibold transition hover:bg-surface-raised"
        >
          <ArrowLeft aria-hidden="true" className="h-4 w-4" />
          返回编辑器
        </button>
      </section>

      {!context ? (
        <div className="workbench-panel rounded-lg p-5 text-sm font-semibold text-muted-foreground">
          暂无人物变更上下文
        </div>
      ) : (
        <div className="grid gap-4 lg:grid-cols-[minmax(0,0.85fr)_minmax(0,1.15fr)]">
          <section className="workbench-panel rounded-lg p-5">
            <p className="text-sm font-semibold">变更摘要</p>
            <div className="mt-3 flex flex-wrap gap-2 text-xs font-semibold text-muted-foreground">
              {detail.name ? (
                <span className="rounded-md bg-muted px-2 py-1">目标人物：{detail.name}</span>
              ) : null}
              <span className="rounded-md bg-muted px-2 py-1">
                候选性格 {detail.traits.length} 条
              </span>
              <span className="rounded-md bg-muted px-2 py-1">
                候选关系 {detail.relationships.length} 条
              </span>
              <span className="rounded-md bg-muted px-2 py-1">
                冲突 {detail.conflicts.length} 条
              </span>
            </div>

            {conflictGroups.length > 0 ? (
              <div className="mt-5">
                <p className="text-sm font-semibold">冲突分组</p>
                <div className="mt-3 grid gap-3">
                  {conflictGroups.map((group) => (
                    <div key={group.category} className="rounded-md border border-blocker/30 bg-blocker/10 p-3">
                      <p className="text-sm font-semibold text-blocker">{group.category}</p>
                      <ul className="mt-2 grid gap-1 text-sm leading-6 text-muted-foreground">
                        {group.conflicts.map((conflict) => (
                          <li key={conflict}>{conflict}</li>
                        ))}
                      </ul>
                    </div>
                  ))}
                </div>
              </div>
            ) : null}
            {detail.fieldConflicts.length > 0 ? (
              <div className="mt-5">
                <p className="text-sm font-semibold">字段冲突对照</p>
                <div className="mt-3 grid gap-2">
                  {detail.fieldConflicts.map((conflict) => {
                    const resolution = fieldConflictResolutions[characterFieldConflictKey(conflict)];
                    return (
                      <div
                        key={characterFieldConflictKey(conflict)}
                        className="grid gap-3 rounded-md border border-border bg-surface-raised p-3 text-sm"
                      >
                        <div className="grid gap-2 sm:grid-cols-3">
                          <p className="font-semibold">字段：{conflict.field}</p>
                          <p className="text-muted-foreground">当前值：{conflict.currentValue}</p>
                          <p className="text-muted-foreground">
                            候选值：{conflict.candidateValue}
                          </p>
                        </div>
                        <div className="flex flex-wrap items-center gap-2">
                          <button
                            type="button"
                            aria-label={`${conflict.field} 保留当前字段值`}
                            onClick={() => setFieldConflictResolution(conflict, "keep_existing")}
                            className="focus-ring min-h-10 rounded-md border border-border bg-surface px-3 py-1 text-xs font-semibold transition hover:bg-surface-raised"
                          >
                            保留当前字段值
                          </button>
                          <button
                            type="button"
                            aria-label={`${conflict.field} 采用候选字段值`}
                            onClick={() => setFieldConflictResolution(conflict, "use_candidate")}
                            className="focus-ring min-h-10 rounded-md border border-border bg-surface px-3 py-1 text-xs font-semibold transition hover:bg-surface-raised"
                          >
                            采用候选字段值
                          </button>
                          {resolution ? (
                            <span className="rounded-md bg-muted px-2 py-1 text-xs font-semibold text-muted-foreground">
                              {resolution === "keep_existing"
                                ? "字段已选：保留当前值"
                                : "字段已选：采用候选值"}
                            </span>
                          ) : null}
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            ) : null}
          </section>

          <section className="workbench-panel rounded-lg p-5">
            <p className="text-sm font-semibold">候选字段</p>
            <div className="mt-3 grid gap-3">
              <div className="rounded-md bg-surface-raised p-3">
                <p className="text-xs font-semibold text-muted-foreground">性格标签</p>
                <div className="mt-2 flex flex-wrap gap-2">
                  {detail.traits.length > 0 ? (
                    detail.traits.map((trait) => (
                      <span key={trait} className="rounded-full bg-muted px-2 py-1 text-xs font-semibold">
                        {trait}
                      </span>
                    ))
                  ) : (
                    <span className="text-sm text-muted-foreground">暂无候选性格</span>
                  )}
                </div>
              </div>
              <div className="rounded-md bg-surface-raised p-3">
                <p className="text-xs font-semibold text-muted-foreground">关系更新</p>
                <div className="mt-2 grid gap-2">
                  {detail.relationships.length > 0 ? (
                    detail.relationships.map((relationship) => (
                      <div
                        key={`${relationship.target}-${relationship.relation}-${relationship.evidence ?? ""}`}
                        className="text-sm"
                      >
                        <p className="font-semibold">
                          {relationship.target || "未知对象"}：{relationship.relation || "关系待定"}
                        </p>
                        {relationship.evidence ? (
                          <p className="mt-1 text-xs text-muted-foreground">{relationship.evidence}</p>
                        ) : null}
                      </div>
                    ))
                  ) : (
                    <span className="text-sm text-muted-foreground">暂无候选关系</span>
                  )}
                </div>
              </div>
            </div>

            {detail.rawJson ? (
              <div className="mt-5">
                <p className="text-sm font-semibold">候选详情 JSON</p>
                <pre className="mt-2 max-h-96 overflow-auto rounded-md bg-background p-3 text-xs leading-5 text-muted-foreground">
                  {detail.rawJson}
                </pre>
              </div>
            ) : null}

            <div className="mt-5 rounded-md border border-border bg-surface-raised p-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <p className="text-sm font-semibold">合并预览</p>
                {detail.fieldConflicts.length > 0 ? (
                  <div className="flex flex-wrap gap-2">
                    <button
                      type="button"
                      onClick={() => setAllFieldConflictResolutions("keep_existing")}
                      className="focus-ring min-h-10 rounded-md border border-border bg-surface px-3 py-1 text-xs font-semibold transition hover:bg-surface-raised"
                    >
                      全部保留当前字段值
                    </button>
                    <button
                      type="button"
                      onClick={() => setAllFieldConflictResolutions("use_candidate")}
                      className="focus-ring min-h-10 rounded-md border border-border bg-surface px-3 py-1 text-xs font-semibold transition hover:bg-surface-raised"
                    >
                      全部采用候选字段值
                    </button>
                  </div>
                ) : null}
              </div>
              {fieldDecisionPreview.length > 0 ? (
                <ul className="mt-2 grid gap-2 text-sm text-muted-foreground">
                  {fieldDecisionPreview.map((item) => (
                    <li key={item.key}>{item.text}</li>
                  ))}
                </ul>
              ) : (
                <p className="mt-2 text-sm text-muted-foreground">尚未选择字段决策</p>
              )}
            </div>

            <div className="mt-5 border-t border-border pt-4">
              <p className="text-sm font-semibold">审批操作</p>
              {!canResolve ? (
                <p className="mt-2 text-sm text-muted-foreground">
                  缺少当前小说或审批记录，返回编辑器后再处理。
                </p>
              ) : null}
              <div className="mt-3 flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={() => void handleResolve("approve")}
                  disabled={!canResolve || isSubmitting}
                  className="focus-ring min-h-11 rounded-md bg-accent px-4 text-sm font-semibold text-accent-foreground transition hover:opacity-95 disabled:cursor-not-allowed disabled:opacity-50"
                >
                  批准人物变更
                </button>
                <button
                  type="button"
                  onClick={() => void handleResolve("reject")}
                  disabled={!canResolve || isSubmitting}
                  className="focus-ring min-h-11 rounded-md border border-border bg-surface px-4 text-sm font-semibold transition hover:bg-surface-raised disabled:cursor-not-allowed disabled:opacity-50"
                >
                  拒绝人物变更
                </button>
              </div>
              {submitStatus ? (
                <p className="mt-3 text-sm font-semibold text-muted-foreground">{submitStatus}</p>
              ) : null}
              {submitError ? (
                <p role="alert" className="mt-3 text-sm font-semibold text-blocker">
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
