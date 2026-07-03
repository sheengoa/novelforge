import { GitBranch, ListChecks, Milestone } from "lucide-react";
import { useEffect, useState } from "react";

import {
  getCurrentReadModel,
  getMasterOutline,
  getWorldBible,
  listCharacters,
  listMasterOutlineBranches,
  listMasterOutlineSnapshots,
  abandonMasterOutlineBranch,
  mergeMasterOutlineBranch,
  restoreMasterOutlineSnapshot,
  upsertMasterOutline,
  upsertWorldBible,
  type CharacterResponse,
  type CurrentReadModel,
  type MasterOutlineBranchResponse,
  type MasterOutlineResponse,
  type MasterOutlineSnapshotResponse,
  type WorldBibleResponse,
} from "../api/client";
import { SceneBoard } from "../components/SceneBoard";
import { SeriesPlanningPanel } from "../components/SeriesPlanningPanel";
import { SeriesValidationPanel } from "../components/SeriesValidationPanel";
import { TaskStatusBar } from "../components/TaskStatusBar";
import {
  formatErrorDetail,
  formatSceneLabel,
  formatStatus,
  translate,
  useI18n,
  type TranslationKey,
} from "../i18n";
import { useSessionStore, type Language } from "../stores/sessionStore";

function formatValue(language: Language, value: string | undefined): string {
  if (!value) {
    return formatStatus(language, "active");
  }

  return formatStatus(language, value);
}

function reorderOutlineBeats(
  outline: MasterOutlineResponse,
  arcIndex: number,
  beatSummaries: string[],
): MasterOutlineResponse {
  return {
    ...outline,
    arcs: outline.arcs.map((arc) => {
      if (arc.index !== arcIndex) {
        return arc;
      }

      const beats = Array.isArray(arc.beats) ? arc.beats : [];
      const rank = new Map(beatSummaries.map((summary, index) => [summary, index]));
      return {
        ...arc,
        beats: [...beats]
          .sort(
            (left, right) =>
              (rank.get(left.summary) ?? left.sort_order) -
              (rank.get(right.summary) ?? right.sort_order),
          )
          .map((beat, index) => ({ ...beat, sort_order: index })),
      };
    }),
  };
}

export function PlotLines() {
  const { language, t } = useI18n();
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const openMasterOutlineBranchDetail = useSessionStore(
    (state) => state.openMasterOutlineBranchDetail,
  );
  const [readModel, setReadModel] = useState<CurrentReadModel | null>(null);
  const [outline, setOutline] = useState<MasterOutlineResponse | null>(null);
  const [worldBible, setWorldBible] = useState<WorldBibleResponse | null>(null);
  const [characters, setCharacters] = useState<CharacterResponse[]>([]);
  const [branches, setBranches] = useState<MasterOutlineBranchResponse[]>([]);
  const [snapshots, setSnapshots] = useState<MasterOutlineSnapshotResponse[]>([]);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);

  useEffect(() => {
    let active = true;

    async function loadPlotLines() {
      if (!currentNovelId) {
        setReadModel(null);
        setBranches([]);
        setSnapshots([]);
        setLoadError(null);
        return;
      }

      try {
        const current = await getCurrentReadModel(currentNovelId);
        const [
          outlineResponse,
          worldResponse,
          charactersResponse,
          branchesResponse,
          snapshotsResponse,
        ] = await Promise.all([
            getMasterOutline(currentNovelId).catch(() => null),
            getWorldBible(currentNovelId).catch(() => null),
            listCharacters(currentNovelId).catch(() => null),
            listMasterOutlineBranches(currentNovelId).catch(() => null),
            listMasterOutlineSnapshots(currentNovelId).catch(() => null),
          ]);

        if (active) {
          setReadModel(current);
          setOutline(outlineResponse);
          setWorldBible(worldResponse);
          setCharacters(charactersResponse?.characters ?? []);
          setBranches(branchesResponse?.branches ?? []);
          setSnapshots(snapshotsResponse?.snapshots ?? []);
          setLoadError(null);
        }
      } catch (error) {
        if (active) {
          const detail = formatErrorDetail(error);
          setLoadError(
            detail
              ? translate(language, "plot.unavailableWithMessage", { message: detail })
              : translate(language, "plot.unavailable"),
          );
        }
      }
    }

    void loadPlotLines();

    return () => {
      active = false;
    };
  }, [currentNovelId, language, reloadKey]);

  const plotLines = readModel?.plotlines ?? [];
  const scenes =
    readModel?.scenes.map((scene, index) => ({
      id: scene.id,
      title: formatSceneLabel(language, index + 1),
      status: scene.status,
      summary: scene.purpose,
    })) ?? [];
  const acceptanceRules: TranslationKey[] = [
    "plot.ruleProjectionFacts",
    "plot.ruleVisibleMovement",
    "plot.ruleBlockedScenes",
  ];
  const outlineArcs = Array.isArray(outline?.arcs) ? outline.arcs : [];
  const pacing = outlineArcs.flatMap((arc) =>
    (Array.isArray(arc.beats) ? arc.beats : []).map((beat) => ({
      label: `${arc.title} / ${beat.summary}`,
      intensity: beat.intensity,
      anchored: beat.anchored,
      chapterSlot: beat.chapter_slot,
    })),
  );
  const foreshadowing = outlineArcs.flatMap((arc) =>
      (Array.isArray(arc.beats) ? arc.beats : []).flatMap((beat) =>
        (Array.isArray(beat.foreshadowing) ? beat.foreshadowing : []).map((item) => ({
          description: String((item as { description?: unknown }).description ?? JSON.stringify(item)),
          status: String((item as { status?: unknown }).status ?? "Planned"),
        })),
      ),
    );
  const validationRecords =
    readModel?.latest_verdict?.accepted_findings.map((finding) => ({
      severity: finding.severity,
      category: finding.category,
      description: finding.suggested_action,
    })) ?? [];

  async function saveWorldBible(
    next: (currentWorld: WorldBibleResponse) => Pick<WorldBibleResponse, "settings" | "rules" | "locations" | "timeline">,
  ) {
    if (!currentNovelId) {
      return;
    }

    const currentWorld = worldBible ?? {
      novel_id: currentNovelId,
      settings: [],
      rules: [],
      locations: [],
      timeline: [],
      version: 0,
    };
    const updated = await upsertWorldBible(currentNovelId, next(currentWorld));
    setWorldBible(updated);
  }

  function handleSubmitWorldSetting(setting: { name: string; category: string; description: string }) {
    void saveWorldBible((currentWorld) => ({
      settings: [...currentWorld.settings, setting],
      rules: currentWorld.rules,
      locations: currentWorld.locations,
      timeline: currentWorld.timeline,
    }));
  }

  function handleSubmitWorldRule(rule: { description: string; scope: string; breakable: boolean }) {
    void saveWorldBible((currentWorld) => ({
      settings: currentWorld.settings,
      rules: [...currentWorld.rules, rule],
      locations: currentWorld.locations,
      timeline: currentWorld.timeline,
    }));
  }

  function handleSubmitWorldLocation(location: {
    name: string;
    location_type: string;
    description: string;
    parent_id?: string;
  }) {
    void saveWorldBible((currentWorld) => ({
      settings: currentWorld.settings,
      rules: currentWorld.rules,
      locations: [...currentWorld.locations, location],
      timeline: currentWorld.timeline,
    }));
  }

  function handleSubmitWorldTimelineEvent(event: { name: string; era: string; description: string }) {
    void saveWorldBible((currentWorld) => ({
      settings: currentWorld.settings,
      rules: currentWorld.rules,
      locations: currentWorld.locations,
      timeline: [...currentWorld.timeline, event],
    }));
  }

  function handleReorderBeats(arcIndex: number, beatSummaries: string[]) {
    if (!currentNovelId || !outline) {
      return;
    }

    const updatedOutline = reorderOutlineBeats(outline, arcIndex, beatSummaries);
    setOutline(updatedOutline);

    void upsertMasterOutline(currentNovelId, {
      title: updatedOutline.title,
      premise: updatedOutline.premise,
      ending_anchor: updatedOutline.ending_anchor,
      arcs: updatedOutline.arcs,
    }).then((saved) => {
      setOutline(saved);
    });
  }

  function handleDeleteWorldEntry(
    section: "settings" | "rules" | "locations" | "timeline",
    index: number,
  ) {
    void saveWorldBible((currentWorld) => ({
      settings:
        section === "settings"
          ? currentWorld.settings.filter((_, itemIndex) => itemIndex !== index)
          : currentWorld.settings,
      rules:
        section === "rules"
          ? currentWorld.rules.filter((_, itemIndex) => itemIndex !== index)
          : currentWorld.rules,
      locations:
        section === "locations"
          ? currentWorld.locations.filter((_, itemIndex) => itemIndex !== index)
          : currentWorld.locations,
      timeline:
        section === "timeline"
          ? currentWorld.timeline.filter((_, itemIndex) => itemIndex !== index)
          : currentWorld.timeline,
    }));
  }

  function handleUpdateWorldEntry(
    section: "settings" | "rules" | "locations" | "timeline",
    index: number,
    value: Record<string, unknown>,
  ) {
    void saveWorldBible((currentWorld) => ({
      settings:
        section === "settings"
          ? currentWorld.settings.map((item, itemIndex) => (itemIndex === index ? value : item))
          : currentWorld.settings,
      rules:
        section === "rules"
          ? currentWorld.rules.map((item, itemIndex) => (itemIndex === index ? value : item))
          : currentWorld.rules,
      locations:
        section === "locations"
          ? currentWorld.locations.map((item, itemIndex) => (itemIndex === index ? value : item))
          : currentWorld.locations,
      timeline:
        section === "timeline"
          ? currentWorld.timeline.map((item, itemIndex) => (itemIndex === index ? value : item))
          : currentWorld.timeline,
    }));
  }

  function handleMergeBranch(branchId: string) {
    if (!currentNovelId) {
      return;
    }

    void mergeMasterOutlineBranch(currentNovelId, branchId).then(() => {
      setReloadKey((key) => key + 1);
    });
  }

  function handleAbandonBranch(branchId: string) {
    if (!currentNovelId) {
      return;
    }

    void abandonMasterOutlineBranch(currentNovelId, branchId).then(() => {
      setReloadKey((key) => key + 1);
    });
  }

  function handleRestoreSnapshot(snapshotId: string) {
    if (!currentNovelId) {
      return;
    }

    void restoreMasterOutlineSnapshot(currentNovelId, snapshotId).then((restored) => {
      setOutline(restored);
      setReloadKey((key) => key + 1);
    });
  }

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <TaskStatusBar />

      <section className="border-b border-border pb-6">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <GitBranch aria-hidden="true" className="h-4 w-4" />
          {t("plot.kicker")}
        </div>
        <h1 className="mt-2 text-3xl font-semibold leading-tight sm:text-4xl">
          {t("plot.title")}
        </h1>
        <p className="mt-3 max-w-2xl text-base leading-7 text-muted-foreground">
          {t("plot.description")}
        </p>
      </section>

      <section className="grid gap-4 lg:grid-cols-3" aria-label={t("plot.storyLineList")}>
        {!currentNovelId ? (
          <div className="rounded-md border border-border bg-surface-raised p-4 text-sm font-semibold text-muted-foreground lg:col-span-3">
            {t("empty.selectNovel")}
          </div>
        ) : null}
        {loadError ? (
          <div
            role="alert"
            className="flex flex-col gap-3 rounded-md border border-blocker/30 bg-blocker/10 p-4 text-sm font-semibold text-blocker sm:flex-row sm:items-center sm:justify-between"
          >
            <span>{loadError}</span>
            <button
              type="button"
              onClick={() => setReloadKey((key) => key + 1)}
              className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-blocker/30 px-3 text-sm font-semibold"
            >
              {t("common.retry")}
            </button>
          </div>
        ) : null}
        {plotLines.map((line) => (
          <article key={line.name} className="workbench-panel min-h-44 rounded-lg p-5">
            <div className="flex items-start justify-between gap-3">
              <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-md border border-border bg-surface-raised">
                <Milestone aria-hidden="true" className="h-5 w-5 text-accent" />
              </div>
              <span className="rounded-full border border-border bg-surface-raised px-3 py-1 text-xs font-semibold text-muted-foreground">
                {formatValue(language, line.status)}
              </span>
            </div>
            <h2 className="mt-5 text-lg font-semibold">{line.name}</h2>
            <p className="mt-3 text-sm leading-6 text-muted-foreground">
              {t("plot.lineSummary", {
                kind: formatValue(language, line.kind),
                risk: formatValue(language, line.reader_forget_risk),
              })}
            </p>
          </article>
        ))}
      </section>

      {currentNovelId ? <SceneBoard scenes={scenes} selectedScene={scenes[0]?.id} /> : null}

      {currentNovelId ? (
        <SeriesPlanningPanel
          outline={outline}
          worldBible={worldBible}
          characters={characters}
          branches={branches.map((branch) => ({
            id: branch.id,
            label: branch.label,
            status: branch.status,
            parent_label: branch.parent_label ?? undefined,
            diff_summary: branch.diff_summary ?? undefined,
            conflict_count: branch.conflict_count ?? undefined,
            diff_items: branch.diff_items ?? [],
          }))}
          snapshots={snapshots.map((snapshot) => ({
            id: snapshot.id,
            snapshot_type: snapshot.snapshot_type,
            triggered_by_chapter: snapshot.triggered_by_chapter,
            created_at: snapshot.created_at,
          }))}
          onSubmitWorldSetting={handleSubmitWorldSetting}
          onSubmitWorldRule={handleSubmitWorldRule}
          onSubmitWorldLocation={handleSubmitWorldLocation}
          onSubmitWorldTimelineEvent={handleSubmitWorldTimelineEvent}
          onDeleteWorldEntry={handleDeleteWorldEntry}
          onUpdateWorldEntry={handleUpdateWorldEntry}
          onMergeBranch={handleMergeBranch}
          onAbandonBranch={handleAbandonBranch}
          onOpenBranchDetail={openMasterOutlineBranchDetail}
          onRestoreSnapshot={handleRestoreSnapshot}
          onReorderBeats={handleReorderBeats}
        />
      ) : null}

      {currentNovelId ? (
        <SeriesValidationPanel
          plotlines={plotLines.map((line) => ({
            name: line.name,
            risk:
              line.reader_forget_risk === "high"
                ? 0.85
                : line.reader_forget_risk === "medium"
                  ? 0.55
                  : 0.2,
            status: line.status ?? "active",
          }))}
          pacing={pacing}
          foreshadowing={foreshadowing}
          validations={validationRecords}
        />
      ) : null}

      <section className="workbench-panel rounded-lg p-5 sm:p-6">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <ListChecks aria-hidden="true" className="h-4 w-4" />
          {t("plot.acceptanceRules")}
        </div>
        <div className="mt-5 grid gap-3 md:grid-cols-3">
          {acceptanceRules.map((ruleKey) => (
            <div key={ruleKey} className="rounded-md border border-border bg-surface-raised p-4">
              <p className="text-sm font-semibold">{t(ruleKey)}</p>
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}
