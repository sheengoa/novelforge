import { GitBranch, History, ScrollText, Users } from "lucide-react";
import { useState } from "react";

import type {
  CharacterResponse,
  MasterOutlineResponse,
  WorldBibleResponse,
} from "../api/client";
import { CharacterRelationshipGraph } from "./CharacterRelationshipGraph";
import { WorldBibleEditor } from "./WorldBibleEditor";

type BranchDiffDecision = "use_branch" | "keep_main";

type AssociationItem = {
  label: string;
  className: string;
  ariaLabel?: string;
};

export type BranchSummary = {
  id: string;
  label: string;
  status: string;
  parent_label?: string;
  diff_summary?: string;
  conflict_count?: number;
  diff_items?: {
    kind: string;
    label: string;
    before: string;
    after: string;
  }[];
};

type SnapshotSummary = {
  id: string;
  snapshot_type: string;
  triggered_by_chapter?: string | null;
  created_at: string;
};

type SeriesPlanningPanelProps = {
  outline: MasterOutlineResponse | null;
  worldBible: WorldBibleResponse | null;
  characters: CharacterResponse[];
  branches?: BranchSummary[];
  snapshots?: SnapshotSummary[];
  onSubmitWorldSetting?: (setting: { name: string; category: string; description: string }) => void;
  onSubmitWorldRule?: (rule: { description: string; scope: string; breakable: boolean }) => void;
  onSubmitWorldLocation?: (location: {
    name: string;
    location_type: string;
    description: string;
    parent_id?: string;
  }) => void;
  onSubmitWorldTimelineEvent?: (event: { name: string; era: string; description: string }) => void;
  onDeleteWorldEntry?: (section: "settings" | "rules" | "locations" | "timeline", index: number) => void;
  onUpdateWorldEntry?: (
    section: "settings" | "rules" | "locations" | "timeline",
    index: number,
    value: Record<string, unknown>,
  ) => void;
  onMergeBranch?: (branchId: string) => void;
  onAbandonBranch?: (branchId: string) => void;
  onOpenBranchDetail?: (branch: BranchSummary) => void;
  onRestoreSnapshot?: (snapshotId: string) => void;
  onReorderBeats?: (arcIndex: number, beatSummaries: string[]) => void;
};

export function SeriesPlanningPanel({
  outline,
  worldBible,
  characters,
  branches = [],
  snapshots = [],
  onSubmitWorldSetting,
  onSubmitWorldRule,
  onSubmitWorldLocation,
  onSubmitWorldTimelineEvent,
  onDeleteWorldEntry,
  onUpdateWorldEntry,
  onMergeBranch,
  onAbandonBranch,
  onOpenBranchDetail,
  onRestoreSnapshot,
  onReorderBeats,
}: SeriesPlanningPanelProps) {
  const arcs = Array.isArray(outline?.arcs) ? outline.arcs : [];
  const [activeBranchId, setActiveBranchId] = useState(branches[0]?.id ?? "");
  const [draggedBeat, setDraggedBeat] = useState<{
    arcIndex: number;
    summary: string;
  } | null>(null);
  const [branchDiffDecisions, setBranchDiffDecisions] = useState<
    Record<string, BranchDiffDecision>
  >({});
  const [collapsedArcKeys, setCollapsedArcKeys] = useState<Record<string, boolean>>({});
  const activeBranch = branches.find((branch) => branch.id === activeBranchId) ?? branches[0] ?? null;
  const activeBranchDiffItems = activeBranch?.diff_items ?? [];
  const resolvedBranchDiffCount = activeBranchDiffItems.filter((item) => {
    const key = branchDiffDecisionKey(activeBranch?.id ?? "", item);
    return Boolean(branchDiffDecisions[key]);
  }).length;

  function setBranchDiffDecision(
    branchId: string,
    item: NonNullable<BranchSummary["diff_items"]>[number],
    decision: BranchDiffDecision,
  ) {
    setBranchDiffDecisions((current) => ({
      ...current,
      [branchDiffDecisionKey(branchId, item)]: decision,
    }));
  }

  function toggleArcCollapsed(arcKey: string) {
    setCollapsedArcKeys((current) => ({
      ...current,
      [arcKey]: !current[arcKey],
    }));
  }

  function handleBeatDrop(
    arc: MasterOutlineResponse["arcs"][number],
    targetBeat: MasterOutlineResponse["arcs"][number]["beats"][number],
  ) {
    if (!draggedBeat || draggedBeat.arcIndex !== arc.index || draggedBeat.summary === targetBeat.summary) {
      setDraggedBeat(null);
      return;
    }

    const beats = Array.isArray(arc.beats) ? arc.beats : [];
    const draggedIndex = beats.findIndex((beat) => beat.summary === draggedBeat.summary);
    const targetIndex = beats.findIndex((beat) => beat.summary === targetBeat.summary);

    if (draggedIndex < 0 || targetIndex < 0) {
      setDraggedBeat(null);
      return;
    }

    const nextBeats = [...beats];
    const [movedBeat] = nextBeats.splice(draggedIndex, 1);
    nextBeats.splice(targetIndex, 0, movedBeat);
    onReorderBeats?.(
      arc.index,
      nextBeats.map((beat) => beat.summary),
    );
    setDraggedBeat(null);
  }

  return (
    <section className="grid gap-4 xl:grid-cols-[minmax(0,1.3fr)_minmax(320px,0.7fr)]">
      <div className="workbench-panel rounded-lg p-5">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <ScrollText aria-hidden="true" className="h-4 w-4" />
          总纲编辑器
        </div>
        {outline ? (
          <div className="mt-4">
            <h2 className="text-xl font-semibold">{outline.title}</h2>
            <p className="mt-2 text-sm leading-6 text-muted-foreground">{outline.premise}</p>
            <p className="mt-2 text-sm font-semibold">结局锚点：{outline.ending_anchor}</p>
            <div className="mt-5 space-y-3">
              <p className="text-sm font-semibold">总纲节点树</p>
              {arcs.map((arc) => (
                <article key={`${arc.index}-${arc.title}`} className="rounded-md border border-border p-4">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-2">
                      <button
                        type="button"
                        aria-label={`${collapsedArcKeys[arcKey(arc)] ? "展开" : "折叠"}弧 ${arc.title}`}
                        onClick={() => toggleArcCollapsed(arcKey(arc))}
                        className="focus-ring rounded-md border border-border px-2 py-1 text-xs font-semibold"
                      >
                        {collapsedArcKeys[arcKey(arc)] ? "展开" : "折叠"}
                      </button>
                      <h3 className="font-semibold">{arc.title}</h3>
                    </div>
                    <span className="rounded-full bg-muted px-2 py-1 text-xs font-semibold text-muted-foreground">
                      {arc.status}
                    </span>
                  </div>
                  <p className="mt-2 text-sm leading-6 text-muted-foreground">{arc.summary}</p>
                  {!collapsedArcKeys[arcKey(arc)] ? (
                    <div className="mt-3 grid gap-2 border-l border-border pl-3">
                      {(Array.isArray(arc.beats) ? arc.beats : []).map((beat) => (
                        <div
                          key={`${beat.sort_order}-${beat.summary}`}
                          aria-label={`放置到 Beat ${beat.summary}`}
                          draggable={Boolean(onReorderBeats)}
                          onDragStart={() =>
                            setDraggedBeat({
                              arcIndex: arc.index,
                              summary: beat.summary,
                            })
                          }
                          onDragOver={(event) => {
                            if (onReorderBeats) {
                              event.preventDefault();
                            }
                          }}
                          onDrop={() => handleBeatDrop(arc, beat)}
                          className="rounded-md bg-surface-raised px-3 py-2 text-sm"
                        >
                          <div className="flex flex-wrap items-center gap-2">
                            {onReorderBeats ? (
                              <span
                                aria-label={`拖动 Beat ${beat.summary}`}
                                className="cursor-grab rounded border border-border px-1.5 py-0.5 text-xs font-semibold text-muted-foreground"
                              >
                                拖动
                              </span>
                            ) : null}
                            <span className="font-semibold">{beat.beat_type}</span>
                            <span className="text-muted-foreground">{beat.summary}</span>
                            <span className="rounded-full bg-muted px-2 py-0.5 text-xs font-semibold text-muted-foreground">
                              {beat.anchored && beat.chapter_slot
                                ? `已锚定 ch.${beat.chapter_slot}`
                                : "浮动"}
                            </span>
                          </div>
                          <BeatAssociations beat={beat} />
                        </div>
                      ))}
                    </div>
                  ) : null}
                </article>
              ))}
            </div>
          </div>
        ) : (
          <p className="mt-4 text-sm font-semibold text-muted-foreground">暂无总纲</p>
        )}
      </div>

      <div className="grid gap-4">
        <WorldBibleEditor
          worldBible={worldBible}
          onSubmitSetting={onSubmitWorldSetting}
          onSubmitRule={onSubmitWorldRule}
          onSubmitLocation={onSubmitWorldLocation}
          onSubmitTimelineEvent={onSubmitWorldTimelineEvent}
          onDeleteEntry={onDeleteWorldEntry}
          onUpdateEntry={onUpdateWorldEntry}
        />

        <div className="workbench-panel rounded-lg p-5">
          <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
            <Users aria-hidden="true" className="h-4 w-4" />
            人物库
          </div>
          <div className="mt-4 grid gap-2">
            {characters.map((character) => (
              <article key={character.id} className="rounded-md border border-border p-3">
                <h3 className="font-semibold">{character.name}</h3>
                <p className="mt-1 text-xs text-muted-foreground">
                  {[character.role, character.status, ...character.aliases].filter(Boolean).join(" / ")}
                </p>
              </article>
            ))}
          </div>
          <CharacterRelationshipGraph characters={characters} />
        </div>

        <div className="grid gap-4 md:grid-cols-2 xl:grid-cols-1">
          <div className="workbench-panel rounded-lg p-5">
            <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
              <GitBranch aria-hidden="true" className="h-4 w-4" />
              分支
            </div>
            <div className="mt-4 space-y-2 text-sm">
              {branches.map((branch) => (
                <button
                  key={branch.id}
                  type="button"
                  aria-label={`查看分支 ${branch.label}`}
                  aria-current={activeBranch?.id === branch.id ? "true" : undefined}
                  onClick={() => setActiveBranchId(branch.id)}
                  className="focus-ring block w-full rounded-md bg-surface-raised px-3 py-2 text-left aria-current:outline aria-current:outline-2 aria-current:outline-accent"
                >
                  <span className="font-semibold">{branch.label}</span>
                  <span className="ml-2 text-muted-foreground">{branch.status}</span>
                </button>
              ))}
            </div>
            {activeBranch ? (
              <div className="mt-3 rounded-md border border-border bg-background px-3 py-2 text-sm">
                <p className="font-semibold">分支详情</p>
                <p className="mt-1 text-muted-foreground">来源：{activeBranch.parent_label ?? "主线"}</p>
                <p className="mt-1 text-muted-foreground">状态：{activeBranch.status}</p>
                <p className="mt-2 leading-6 text-muted-foreground">
                  {activeBranch.diff_summary ?? "暂无分支对比摘要"}
                </p>
                {activeBranchDiffItems.length ? (
                  <div className="mt-3 space-y-2" aria-label="分支差异预览">
                    <p className="text-xs font-semibold text-muted-foreground">
                      已处理 {resolvedBranchDiffCount} / {activeBranchDiffItems.length} 项
                    </p>
                    {activeBranchDiffItems.map((item) => {
                      const decision =
                        branchDiffDecisions[branchDiffDecisionKey(activeBranch.id, item)];
                      return (
                        <div
                          key={`${item.kind}-${item.label}-${item.before}-${item.after}`}
                          className="rounded-md border border-border bg-surface-raised px-3 py-2"
                        >
                          <p className="text-xs font-semibold text-muted-foreground">{item.label}</p>
                          <p className="mt-1 text-sm font-semibold">
                            {item.before || "新增"} → {item.after || "删除"}
                          </p>
                          <div className="mt-2 flex flex-wrap gap-2">
                            <button
                              type="button"
                              aria-label={`${item.label} 采用分支`}
                              onClick={() =>
                                setBranchDiffDecision(activeBranch.id, item, "use_branch")
                              }
                              className="focus-ring rounded-md bg-accent px-2 py-1 text-xs font-semibold text-accent-foreground"
                            >
                              采用分支
                            </button>
                            <button
                              type="button"
                              aria-label={`${item.label} 保留主线`}
                              onClick={() =>
                                setBranchDiffDecision(activeBranch.id, item, "keep_main")
                              }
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
                        </div>
                      );
                    })}
                  </div>
                ) : null}
                <p className="mt-1 text-xs font-semibold text-muted-foreground">
                  冲突：{activeBranch.conflict_count ?? 0} 处
                </p>
                {onOpenBranchDetail ? (
                  <button
                    type="button"
                    aria-label={`打开分支详情页 ${activeBranch.label}`}
                    onClick={() => onOpenBranchDetail(activeBranch)}
                    className="focus-ring mt-3 rounded-md border border-border px-3 py-1.5 text-xs font-semibold"
                  >
                    打开分支详情页
                  </button>
                ) : null}
                {activeBranch.status === "Active" && (onMergeBranch || onAbandonBranch) ? (
                  <div className="mt-3 flex flex-wrap gap-2">
                    {onMergeBranch ? (
                      <button
                        type="button"
                        aria-label={`合并分支 ${activeBranch.label}`}
                        onClick={() => onMergeBranch(activeBranch.id)}
                        className="focus-ring rounded-md bg-primary px-3 py-1.5 text-xs font-semibold text-primary-foreground"
                      >
                        合并
                      </button>
                    ) : null}
                    {onAbandonBranch ? (
                      <button
                        type="button"
                        aria-label={`放弃分支 ${activeBranch.label}`}
                        onClick={() => onAbandonBranch(activeBranch.id)}
                        className="focus-ring rounded-md border border-border px-3 py-1.5 text-xs font-semibold text-muted-foreground"
                      >
                        放弃
                      </button>
                    ) : null}
                  </div>
                ) : null}
              </div>
            ) : (
              <p className="mt-3 text-sm text-muted-foreground">暂无分支</p>
            )}
          </div>

          <div className="workbench-panel rounded-lg p-5">
            <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
              <History aria-hidden="true" className="h-4 w-4" />
              快照历史
            </div>
            <ol aria-label="总纲快照时间线" className="mt-4 space-y-2 text-sm">
              {snapshots.map((snapshot) => (
                <li
                  key={snapshot.id}
                  className="flex flex-wrap items-start justify-between gap-2 border-l-2 border-accent bg-surface-raised px-3 py-2"
                >
                  <div>
                    <p className="font-semibold">{snapshot.snapshot_type}</p>
                    <p className="mt-1 text-xs text-muted-foreground">{snapshot.created_at}</p>
                    {snapshot.triggered_by_chapter ? (
                      <p className="mt-1 text-xs text-muted-foreground">
                        触发章节：{snapshot.triggered_by_chapter}
                      </p>
                    ) : null}
                  </div>
                  {onRestoreSnapshot ? (
                    <button
                      type="button"
                      aria-label={`恢复快照 ${snapshot.snapshot_type}`}
                      onClick={() => onRestoreSnapshot(snapshot.id)}
                      className="focus-ring rounded-md border border-border px-2 py-1 text-xs font-semibold text-muted-foreground"
                    >
                      恢复
                    </button>
                  ) : null}
                </li>
              ))}
            </ol>
          </div>
        </div>
      </div>
    </section>
  );
}

function BeatAssociations({
  beat,
}: {
  beat: NonNullable<MasterOutlineResponse["arcs"][number]["beats"]>[number];
}) {
  const constraints = Array.isArray(beat.constraints) ? beat.constraints : [];
  const foreshadowing = Array.isArray(beat.foreshadowing) ? beat.foreshadowing : [];
  const characterRefs = Array.isArray(beat.character_refs) ? beat.character_refs : [];
  const plotlines = Array.isArray(beat.plotlines) ? beat.plotlines : [];
  const items = [
    ...constraints.map((item) => associationItem(`约束：${associationLabel(item)}`)),
    ...foreshadowing.map((item) => associationItem(`伏笔：${associationLabel(item)}`)),
    ...characterRefs.map((item) => characterRefAssociationItem(item)),
    ...plotlines.map((item) => associationItem(`主线：${associationLabel(item)}`)),
  ];

  if (items.length === 0) {
    return null;
  }

  return (
    <div className="mt-2 flex flex-wrap gap-2 text-xs font-semibold text-muted-foreground">
      {items.map((item) => (
        <span key={item.label} aria-label={item.ariaLabel} className={item.className}>
          {item.label}
        </span>
      ))}
    </div>
  );
}

function associationItem(label: string): AssociationItem {
  return {
    label,
    className: "rounded-md bg-muted px-2 py-1",
  };
}

function arcKey(arc: MasterOutlineResponse["arcs"][number]) {
  return `${arc.index}-${arc.title}`;
}

function associationLabel(value: unknown): string {
  if (typeof value === "string") {
    return value;
  }
  if (value && typeof value === "object") {
    const record = value as Record<string, unknown>;
    for (const key of ["label", "description", "summary", "kind", "id"]) {
      if (typeof record[key] === "string" && record[key].trim()) {
        return record[key];
      }
    }
  }
  return JSON.stringify(value);
}

function characterRefLabel(value: unknown): string {
  const display = characterRefDisplay(value);
  return display.label;
}

function characterRefAssociationItem(value: unknown): AssociationItem {
  const display = characterRefDisplay(value);

  if (display.resolved === null) {
    return associationItem(`人物：${display.label}`);
  }

  return {
    label: `人物：${display.label}`,
    ariaLabel: `人物引用 ${display.descriptor} ${display.resolved ? "已解析" : "未解析"}`,
    className: display.resolved
      ? "rounded-md bg-emerald-500/15 px-2 py-1 text-emerald-700 dark:text-emerald-300"
      : "rounded-md bg-orange-500/15 px-2 py-1 text-orange-700 dark:text-orange-300",
  };
}

function characterRefDisplay(value: unknown): {
  descriptor: string;
  label: string;
  resolved: boolean | null;
} {
  if (typeof value === "string") {
    return { descriptor: value, label: value, resolved: null };
  }
  if (value && typeof value === "object") {
    const record = value as Record<string, unknown>;
    const descriptor =
      typeof record.descriptor === "string"
        ? record.descriptor
        : typeof record.name === "string"
          ? record.name
          : associationLabel(value);
    const resolved =
      typeof record.resolved_character_id === "string" ? record.resolved_character_id : "";
    return {
      descriptor,
      label: resolved ? `${descriptor} → ${resolved}` : descriptor,
      resolved: Boolean(resolved),
    };
  }
  const label = JSON.stringify(value);
  return { descriptor: label, label, resolved: null };
}

function branchDiffDecisionKey(
  branchId: string,
  item: NonNullable<BranchSummary["diff_items"]>[number],
) {
  return `${branchId}:${item.kind}:${item.label}:${item.before}:${item.after}`;
}
