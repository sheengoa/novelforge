import {
  AlertTriangle,
  CheckCircle2,
  Clock3,
  FileCheck2,
  Gauge,
  ListChecks,
  Pause,
  PenLine,
  ShieldX,
  Sparkles,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";

import {
  getCurrentReadModel,
  listChapters,
  type ChapterResponse,
  type CurrentReadModel,
} from "../api/client";
import {
  formatCategory,
  formatErrorDetail,
  formatSceneLabel,
  formatStatus,
  translate,
  useI18n,
} from "../i18n";
import { useSessionStore } from "../stores/sessionStore";

const CHAPTER_PREVIEW_CHAR_LIMIT = 1200;

function toneClass(tone: string) {
  if (tone === "pass") {
    return "border-pass/30 bg-pass/10 text-pass";
  }

  if (tone === "blocker") {
    return "border-blocker/30 bg-blocker/10 text-blocker";
  }

  return "border-border bg-muted text-muted-foreground";
}

function sceneTone(status: string): string {
  if (status === "drafted" || status === "planned") {
    return "pass";
  }

  if (status === "audited") {
    return "blocker";
  }

  return "neutral";
}

export function Dashboard() {
  const { language, t } = useI18n();
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const setCurrentPage = useSessionStore((state) => state.setCurrentPage);
  const [readModel, setReadModel] = useState<CurrentReadModel | null>(null);
  const [chapters, setChapters] = useState<ChapterResponse[]>([]);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [actionMessage, setActionMessage] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);
  const [chapterExpanded, setChapterExpanded] = useState(false);

  useEffect(() => {
    let active = true;

    async function loadReadModel() {
      if (!currentNovelId) {
        setReadModel(null);
        setChapters([]);
        setLoadError(null);
        return;
      }

      try {
        const current = await getCurrentReadModel(currentNovelId);
        const chapterList = await listChapters(currentNovelId).catch(() => ({ chapters: [] }));

        if (active) {
          setReadModel(current);
          setChapters(Array.isArray(chapterList.chapters) ? chapterList.chapters : []);
          setLoadError(null);
        }
      } catch (error) {
        if (active) {
          const detail = formatErrorDetail(error);
          setLoadError(
            detail
              ? translate(language, "dashboard.readModelUnavailableWithMessage", { message: detail })
              : translate(language, "dashboard.readModelUnavailable"),
          );
          setChapters([]);
        }
      }
    }

    void loadReadModel();

    return () => {
      active = false;
    };
  }, [currentNovelId, language, reloadKey]);

  const fatalFinding = readModel?.latest_verdict?.accepted_findings.find(
    (finding) => finding.severity === "fatal",
  );
  const riskScore = readModel?.latest_risk?.score;
  const riskWidth = `${Math.min(Math.max(riskScore ?? 0, 0), 100)}%`;
  const acceptedScenes =
    readModel?.scenes.filter((scene) => scene.status === "drafted" || scene.status === "planned")
      .length ?? null;
  const totalScenes = readModel?.scenes.length ?? null;
  const blockerCount = readModel?.latest_verdict?.accepted_findings.length ?? null;
  const sceneSteps = useMemo(
    () =>
      readModel?.scenes.map((scene, index) => ({
        label: formatSceneLabel(language, index + 1),
        status: formatStatus(language, scene.status),
        tone: sceneTone(scene.status),
      })) ?? [
        {
          label: t("scene.projection"),
          status: loadError ? t("dashboard.projectionUnavailable") : t("dashboard.loadingProjection"),
          tone: "neutral",
        },
      ],
    [language, loadError, readModel, t],
  );
  const metrics = [
    {
      label: t("dashboard.elapsed"),
      // 当前读模型没有真实的耗时数据来源，接不到就不显示假数据。
      value: "--",
      detail: readModel ? t("dashboard.persistedWorkflow") : t("dashboard.waitingProjection"),
      icon: Clock3,
    },
    {
      label: t("dashboard.blockers"),
      value: blockerCount === null ? "--" : String(blockerCount),
      detail: blockerCount === 1 ? t("dashboard.fatalIssue") : t("dashboard.activeIssues"),
      icon: ShieldX,
    },
    {
      label: t("dashboard.accepted"),
      value:
        acceptedScenes === null || totalScenes === null ? "--" : `${acceptedScenes}/${totalScenes}`,
      detail: t("dashboard.scenesCleared"),
      icon: FileCheck2,
    },
  ];
  const chapterText = readModel?.chapter_draft?.chapter_text.trim() ?? "";
  const chapterCharCount = Array.from(chapterText).length;
  const hasChapterDraft = chapterCharCount > 0;
  const totalChapterCount = chapters.length > 0 ? chapters.length : hasChapterDraft ? 1 : 0;
  const completedChapterCount =
    chapters.length > 0
      ? chapters.filter((chapter) => chapter.status === "published").length
      : readModel?.latest_verdict?.final_verdict === "pass"
        ? 1
        : 0;
  const averageChapterChars =
    totalChapterCount > 0
      ? Math.round(
          (chapters.length > 0
            ? chapters.reduce((total, chapter) => total + chapter.word_count, 0)
            : readModel?.chapter_length?.actual_chars ?? chapterCharCount) / totalChapterCount,
        )
      : 0;
  const reviewPassRate =
    totalChapterCount > 0 ? Math.round((completedChapterCount / totalChapterCount) * 100) : 0;
  const chapterNeedsPreview = chapterCharCount > CHAPTER_PREVIEW_CHAR_LIMIT;
  const visibleChapterText =
    chapterNeedsPreview && !chapterExpanded
      ? Array.from(chapterText).slice(0, CHAPTER_PREVIEW_CHAR_LIMIT).join("")
      : chapterText;
  const chapterLength = readModel?.chapter_length;
  const latestFacts = readModel?.plotlines.map((plotline) => plotline.name).slice(0, 3) ?? [];
  const blockerTitle = fatalFinding
    ? formatCategory(language, fatalFinding.category)
    : readModel
      ? t("dashboard.noBlockingIssue")
      : loadError
        ? t("dashboard.projectionUnavailable")
        : t("dashboard.loadingProjection");
  const blockerDetail =
    fatalFinding?.evidence[0]?.quote ??
    (readModel
      ? t("dashboard.noFatalDetail")
      : loadError
        ? t("dashboard.offlineDetail")
        : t("dashboard.waitingEvidence"));
  const serializationMetrics = [
    {
      label: t("dashboard.totalChapters"),
      value: t("dashboard.chapterMetric", { count: totalChapterCount }),
    },
    {
      label: t("dashboard.completedChapters"),
      value:
        totalChapterCount > 0
          ? t("dashboard.completedChapterMetric", {
              completed: completedChapterCount,
              total: totalChapterCount,
            })
          : t("dashboard.chapterMetric", { count: 0 }),
    },
    {
      label: t("dashboard.averageChapterChars"),
      value: t("dashboard.charMetric", { count: averageChapterChars }),
    },
    {
      label: t("dashboard.reviewPassRate"),
      value: t("dashboard.percentMetric", { percent: reviewPassRate }),
    },
  ];

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <section className="flex flex-col gap-5 border-b border-border pb-6 lg:flex-row lg:items-end lg:justify-between">
        <div className="min-w-0">
          <p className="text-sm font-medium text-muted-foreground">
            {readModel?.novel.title ?? ""}
          </p>
          <h1 className="mt-2 text-3xl font-semibold leading-tight sm:text-4xl">
            {t("dashboard.title")}
          </h1>
          <p className="mt-3 max-w-2xl text-base leading-7 text-muted-foreground">
            {t("dashboard.subtitle")}
          </p>
        </div>
        <div className="flex flex-wrap gap-3">
          <button
            type="button"
            disabled={!currentNovelId}
            onClick={() => setCurrentPage("editor")}
            className="focus-ring inline-flex h-11 items-center justify-center gap-2 rounded-md bg-accent px-4 text-sm font-semibold text-accent-foreground transition hover:opacity-95 disabled:cursor-not-allowed disabled:opacity-60"
          >
            <PenLine aria-hidden="true" className="h-4 w-4" />
            {t("dashboard.continueWriting")}
          </button>
          <button
            type="button"
            aria-label={t("dashboard.pauseTask")}
            title={t("dashboard.pauseTask")}
            onClick={() => setActionMessage(t("dashboard.paused"))}
            className="focus-ring inline-flex h-11 w-11 items-center justify-center rounded-md border border-border bg-surface text-muted-foreground transition hover:bg-surface-raised hover:text-foreground"
          >
            <Pause aria-hidden="true" className="h-4 w-4" />
          </button>
        </div>
      </section>

      {!currentNovelId ? (
        <div className="rounded-md border border-border bg-surface-raised p-4 text-sm font-semibold text-muted-foreground">
          {t("empty.selectNovel")}
        </div>
      ) : null}

      {actionMessage ? (
        <div className="rounded-md border border-pass/30 bg-pass/10 p-4 text-sm font-semibold text-pass">
          {actionMessage}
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

      <section className="workbench-panel rounded-lg p-5 sm:p-6">
        <div className="flex items-center gap-3">
          <div className="flex h-11 w-11 shrink-0 items-center justify-center rounded-md border border-border bg-surface-raised">
            <ListChecks aria-hidden="true" className="h-5 w-5 text-accent" />
          </div>
          <div>
            <p className="text-sm font-medium text-muted-foreground">
              {t("dashboard.serializationControl")}
            </p>
            <h2 className="mt-2 text-xl font-semibold">{t("dashboard.serializationProgress")}</h2>
          </div>
        </div>
        <dl className="mt-5 grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
          {serializationMetrics.map((metric) => (
            <div
              key={metric.label}
              className="min-h-24 rounded-md border border-border bg-surface-raised p-4"
            >
              <dt className="text-sm text-muted-foreground">{metric.label}</dt>
              <dd className="mt-3 text-2xl font-semibold tabular-nums">{metric.value}</dd>
            </div>
          ))}
        </dl>
      </section>

      <section className="grid gap-4 lg:grid-cols-[minmax(0,1.45fr)_minmax(320px,0.75fr)]">
        <div className="workbench-panel rounded-lg p-5 sm:p-6">
          <div className="flex flex-col gap-5 xl:flex-row xl:items-start xl:justify-between">
            <div className="min-w-0">
              <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
                <Gauge aria-hidden="true" className="h-4 w-4" />
                {t("dashboard.currentTask")}
              </div>
              <h2 className="mt-3 text-2xl font-semibold leading-tight">
                {t("dashboard.auditRepair")}
              </h2>
              <p className="mt-3 max-w-2xl text-sm leading-6 text-muted-foreground">
                {fatalFinding
                  ? fatalFinding.suggested_action
                  : loadError
                    ? t("dashboard.seedProjection")
                    : t("dashboard.defaultAction")}
              </p>
            </div>

            <div className="flex min-h-32 w-full max-w-44 shrink-0 flex-col justify-between rounded-lg border border-risk/30 bg-risk/10 p-4 text-risk-foreground">
              <div className="flex items-center justify-between gap-3">
                <span className="text-sm font-medium">{t("dashboard.risk")}</span>
                <AlertTriangle aria-hidden="true" className="h-5 w-5" />
              </div>
              <div className="text-5xl font-semibold tabular-nums leading-none">
                {riskScore ?? "--"}
              </div>
              <div className="h-2 rounded-full bg-risk/20">
                <div className="h-2 rounded-full bg-risk" style={{ width: riskWidth }} />
              </div>
            </div>
          </div>

          <div className="mt-6 grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
            {sceneSteps.map((step) => (
              <div
                key={step.label}
                className="min-h-28 rounded-md border border-border bg-surface-raised p-4"
              >
                <div className="text-sm font-medium">{step.label}</div>
                <div
                  className={`mt-5 inline-flex min-h-8 items-center rounded-full border px-3 text-xs font-semibold ${toneClass(
                    step.tone,
                  )}`}
                >
                  {step.status}
                </div>
              </div>
            ))}
          </div>
        </div>

        <div className="workbench-panel rounded-lg p-5 sm:p-6">
          <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
            <div>
              <p className="text-sm font-medium text-muted-foreground">
                {t("dashboard.chapterDraft")}
              </p>
              <h2 className="mt-2 text-xl font-semibold">{t("dashboard.fullChapterText")}</h2>
            </div>
            <div className="inline-flex h-10 items-center gap-2 rounded-full border border-border bg-surface-raised px-3 text-sm font-semibold text-muted-foreground">
              {t("dashboard.characterCount", { count: chapterCharCount })}
            </div>
          </div>
          {chapterText ? (
            <>
              {/* 竖排挤压修复：右侧栏宽度有限，4 列网格会把标签压成逐字换行；
                  改为可换行的 flex 行，各条目整体换行且文本不再逐字断行。 */}
              {chapterLength ? (
                <div className="mt-5 flex flex-wrap items-center gap-x-4 gap-y-2 rounded-md border border-border bg-surface-raised p-4 text-sm">
                  <div className="min-w-0 grow basis-40">
                    <div className="whitespace-nowrap font-semibold">{t("dashboard.chapterLengthDiagnostics")}</div>
                    <div className="mt-1 whitespace-nowrap text-muted-foreground tabular-nums">
                      {chapterLength.actual_chars} / {chapterLength.target_chars}
                    </div>
                  </div>
                  <div
                    className={`inline-flex h-8 shrink-0 items-center whitespace-nowrap rounded-full border px-3 text-xs font-semibold ${
                      chapterLength.needs_continuation
                        ? "border-risk/30 bg-risk/10 text-risk-foreground"
                        : "border-pass/30 bg-pass/10 text-pass"
                    }`}
                  >
                    {chapterLength.needs_continuation
                      ? t("dashboard.needsContinuation")
                      : t("dashboard.lengthOk")}
                  </div>
                  <div className="whitespace-nowrap text-sm text-muted-foreground">
                    {t("dashboard.usedContinuationRounds", {
                      count: chapterLength.continuation_rounds_used ?? 0,
                    })}
                  </div>
                  <div className="whitespace-nowrap text-sm text-muted-foreground">
                    {t("dashboard.remainingContinuationRounds", {
                      count: chapterLength.remaining_rounds,
                    })}
                  </div>
                </div>
              ) : null}
              <div className="mt-5 flex items-center justify-between gap-3">
                <div className="text-sm font-semibold text-muted-foreground">
                  {chapterNeedsPreview && !chapterExpanded
                    ? t("dashboard.chapterPreview")
                    : t("dashboard.chapterFullText")}
                </div>
                {chapterNeedsPreview ? (
                  <button
                    type="button"
                    onClick={() => setChapterExpanded((expanded) => !expanded)}
                    className="focus-ring inline-flex h-9 items-center justify-center rounded-md border border-border bg-surface px-3 text-sm font-semibold transition hover:bg-surface-raised"
                  >
                    {chapterExpanded
                      ? t("dashboard.collapseChapter")
                      : t("dashboard.expandChapter")}
                  </button>
                ) : null}
              </div>
              <div className="mt-3 max-h-80 overflow-auto whitespace-pre-wrap rounded-md border border-border bg-surface-raised p-4 text-sm leading-7 text-foreground">
                {visibleChapterText}
              </div>
            </>
          ) : (
            <p className="mt-5 rounded-md border border-border bg-surface-raised p-4 text-sm leading-6 text-muted-foreground">
              {readModel ? t("dashboard.noChapterDraft") : t("dashboard.waitingReadModel")}
            </p>
          )}
        </div>

        <div className="workbench-panel rounded-lg p-5 sm:p-6">
          <div className="flex items-center justify-between gap-3">
            <div>
              <p className="text-sm font-medium text-muted-foreground">
                {t("dashboard.automationMode")}
              </p>
              <h2 className="mt-2 text-xl font-semibold">{t("dashboard.guardedDrafting")}</h2>
            </div>
            <div className="flex h-11 w-11 shrink-0 items-center justify-center rounded-md border border-border bg-surface-raised">
              <Sparkles aria-hidden="true" className="h-5 w-5 text-accent" />
            </div>
          </div>
          <dl className="mt-6 grid gap-3">
            {metrics.map((metric) => {
              const Icon = metric.icon;
              return (
                <div
                  key={metric.label}
                  className="grid min-h-24 grid-cols-[44px_minmax(0,1fr)] items-center gap-4 rounded-md border border-border bg-surface-raised p-4"
                >
                  <div className="flex h-11 w-11 items-center justify-center rounded-md border border-border bg-surface">
                    <Icon aria-hidden="true" className="h-5 w-5 text-muted-foreground" />
                  </div>
                  <div className="min-w-0">
                    <dt className="text-sm text-muted-foreground">{metric.label}</dt>
                    <dd className="mt-1 flex flex-wrap items-baseline gap-x-2">
                      <span className="text-2xl font-semibold tabular-nums">{metric.value}</span>
                      <span className="text-sm text-muted-foreground">{metric.detail}</span>
                    </dd>
                  </div>
                </div>
              );
            })}
          </dl>
        </div>
      </section>

      <section className="grid gap-4 lg:grid-cols-[minmax(320px,0.85fr)_minmax(0,1.15fr)]">
        <div className="workbench-panel rounded-lg border-blocker/35 p-5 sm:p-6">
          <div className="flex items-start gap-4">
            <div className="flex h-11 w-11 shrink-0 items-center justify-center rounded-md border border-blocker/30 bg-blocker/10">
              <ShieldX aria-hidden="true" className="h-5 w-5 text-blocker" />
            </div>
            <div className="min-w-0">
              <p className="text-sm font-medium text-blocker">{t("dashboard.blockingIssue")}</p>
              <h2 className="mt-2 text-xl font-semibold">{blockerTitle}</h2>
              <p className="mt-3 text-sm leading-6 text-muted-foreground">
                {blockerDetail}
              </p>
              <button
                type="button"
                onClick={() => setCurrentPage("review")}
                className="focus-ring mt-5 inline-flex h-11 items-center justify-center gap-2 rounded-md border border-border bg-surface px-4 text-sm font-semibold transition hover:bg-surface-raised"
              >
                <AlertTriangle aria-hidden="true" className="h-4 w-4 text-blocker" />
                {t("dashboard.openReview")}
              </button>
            </div>
          </div>
        </div>

        <div className="workbench-panel rounded-lg p-5 sm:p-6">
          <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
            <div>
              <p className="text-sm font-medium text-muted-foreground">
                {t("dashboard.latestFacts")}
              </p>
              <h2 className="mt-2 text-xl font-semibold">{t("dashboard.projectionCurrent")}</h2>
            </div>
            <div className="inline-flex h-10 items-center gap-2 rounded-full border border-pass/30 bg-pass/10 px-3 text-sm font-semibold text-pass">
              <CheckCircle2 aria-hidden="true" className="h-4 w-4" />
              {readModel && totalScenes !== null
                ? t("dashboard.sceneCount", { count: totalScenes })
                : t("dashboard.noProjection")}
            </div>
          </div>
          <div className="mt-6 grid gap-3 sm:grid-cols-3">
            {latestFacts.length > 0 ? (
              latestFacts.map((fact) => (
                <div
                  key={fact}
                  className="min-h-24 rounded-md border border-border bg-surface-raised p-4"
                >
                  <p className="text-sm font-semibold">{fact}</p>
                  <p className="mt-3 text-sm leading-6 text-muted-foreground">
                    {t("dashboard.factDetail")}
                  </p>
                </div>
              ))
            ) : (
              <div className="min-h-24 rounded-md border border-border bg-surface-raised p-4 sm:col-span-3">
                <p className="text-sm font-semibold">
                  {loadError ? t("dashboard.projectionUnavailable") : t("dashboard.loadingProjection")}
                </p>
                <p className="mt-3 text-sm leading-6 text-muted-foreground">
                  {loadError
                    ? t("dashboard.offlineFacts")
                    : t("dashboard.waitingReadModel")}
                </p>
              </div>
            )}
          </div>
        </div>
      </section>
    </div>
  );
}
