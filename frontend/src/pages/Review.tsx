import { useEffect, useState } from "react";
import { ArrowRight, Gavel, ShieldAlert } from "lucide-react";

import {
  confirmQualityReport,
  getCurrentReview,
  getQualityReport,
  type CurrentReview,
  type QualityConfirmationAction,
  type QualityReportResponse,
} from "../api/client";
import { AuditPanel } from "../components/AuditPanel";
import { RiskMeter } from "../components/RiskMeter";
import { TaskStatusBar } from "../components/TaskStatusBar";
import { formatCategory, formatErrorDetail, formatStatus, translate, useI18n } from "../i18n";
import type { Language } from "../stores/sessionStore";
import { useSessionStore } from "../stores/sessionStore";

function formatVerdict(language: Language, verdict: string): string {
  return formatStatus(language, verdict);
}

function riskScoreForReview(review: CurrentReview): number {
  if (typeof review.risk_score === "number") {
    return review.risk_score;
  }

  if (
    review.final_verdict === "blocked" ||
    review.final_verdict === "human_review" ||
    review.fatal_findings > 0
  ) {
    return 90;
  }

  return 0;
}

function riskDetailForReview(language: Language, review: CurrentReview): string {
  if (review.risk_action === "pause_for_human") {
    return formatStatus(language, review.risk_action);
  }

  if (
    review.final_verdict === "blocked" ||
    review.final_verdict === "human_review" ||
    review.fatal_findings > 0
  ) {
    return formatStatus(language, "pause_for_human");
  }

  return translate(language, "review.auditPressure");
}

export function Review() {
  const { language, t } = useI18n();
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const setCurrentPage = useSessionStore((state) => state.setCurrentPage);
  const [review, setReview] = useState<CurrentReview | null>(null);
  const [qualityReport, setQualityReport] = useState<QualityReportResponse | null>(null);
  const [falsePositiveState, setFalsePositiveState] = useState<string | null>(null);
  const [humanConfirmationState, setHumanConfirmationState] = useState<string | null>(null);
  const [confirmationError, setConfirmationError] = useState<string | null>(null);
  const [isConfirming, setIsConfirming] = useState(false);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);

  useEffect(() => {
    let active = true;

    async function loadReview() {
      if (!currentNovelId) {
        setReview(null);
        setQualityReport(null);
        setFalsePositiveState(null);
        setHumanConfirmationState(null);
        setError(null);
        setIsLoading(false);
        return;
      }

      setIsLoading(true);
      setError(null);

      try {
        const [currentReview, currentQualityReport] = await Promise.all([
          getCurrentReview(currentNovelId),
          getQualityReport(currentNovelId),
        ]);

        if (active) {
          setReview(currentReview);
          setQualityReport(currentQualityReport);
          setFalsePositiveState(currentQualityReport.false_positive_state);
          setHumanConfirmationState(currentQualityReport.human_confirmation_state);
          setConfirmationError(null);
        }
      } catch (loadError) {
        if (active) {
          const detail = formatErrorDetail(loadError);
          setError(
            detail
              ? translate(language, "review.dataUnavailableWithMessage", { message: detail })
              : translate(language, "review.dataUnavailable"),
          );
        }
      } finally {
        if (active) {
          setIsLoading(false);
        }
      }
    }

    void loadReview();

    return () => {
      active = false;
    };
  }, [currentNovelId, language, reloadKey]);

  const verdict = review ? formatVerdict(language, review.final_verdict) : formatStatus(language, "pending");
  const fatalFindings = review?.fatal_findings ?? 0;
  const riskScore = review ? riskScoreForReview(review) : 0;
  const riskDetail = review ? riskDetailForReview(language, review) : t("review.auditPressure");

  async function handleQualityConfirmation(action: QualityConfirmationAction) {
    if (isConfirming) {
      return;
    }
    setConfirmationError(null);
    setIsConfirming(true);

    try {
      const response = await confirmQualityReport(currentNovelId, action);
      setFalsePositiveState(response.false_positive_state);
      setHumanConfirmationState(response.human_confirmation_state);
      // 确认会改变审计状态，重新拉取质量报告刷新致命/重要/建议计数。
      setReloadKey((key) => key + 1);
    } catch {
      setConfirmationError(t("review.confirmationFailed"));
    } finally {
      setIsConfirming(false);
    }
  }

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <TaskStatusBar />

      <section className="flex flex-col gap-4 border-b border-border pb-6 lg:flex-row lg:items-end lg:justify-between">
        <div className="min-w-0">
          <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
            <ShieldAlert aria-hidden="true" className="h-4 w-4" />
            {t("review.kicker")}
          </div>
          <h1 className="mt-2 text-3xl font-semibold leading-tight sm:text-4xl">
            {t("review.title")}
          </h1>
          <p className="mt-3 max-w-2xl text-base leading-7 text-muted-foreground">
            {t("review.description")}
          </p>
        </div>
        <button
          type="button"
          onClick={() => setCurrentPage("editor")}
          className="focus-ring inline-flex h-11 items-center justify-center gap-2 rounded-md bg-accent px-4 text-sm font-semibold text-accent-foreground transition hover:opacity-95"
        >
          {t("review.repairInEditor")}
          <ArrowRight aria-hidden="true" className="h-4 w-4" />
        </button>
      </section>

      {!currentNovelId ? (
        <div className="rounded-md border border-border bg-surface-raised p-4 text-sm font-semibold text-muted-foreground">
          {t("empty.selectNovel")}
        </div>
      ) : null}

      <section className="grid gap-4 lg:grid-cols-[minmax(0,1.25fr)_minmax(300px,0.75fr)]">
        <AuditPanel />
        <div className="flex flex-col gap-4">
          {!isLoading && !error && review ? (
            <RiskMeter score={riskScore} detail={riskDetail} />
          ) : (
            <section className="workbench-panel rounded-lg p-5 sm:p-6">
              <p className="text-sm font-medium text-muted-foreground">{t("task.risk")}</p>
              <h2 className="mt-2 text-xl font-semibold">
                {isLoading ? t("review.loadingRiskMetric") : t("review.riskMetricUnavailable")}
              </h2>
              <p className="mt-3 text-sm leading-6 text-muted-foreground">
                {isLoading
                  ? t("review.waitingRiskData")
                  : t("review.riskDataUnavailable")}
              </p>
            </section>
          )}
          <section className="workbench-panel rounded-lg p-5 sm:p-6" aria-labelledby="verdict-title">
            <div className="flex items-start gap-4">
              <div className="flex h-11 w-11 shrink-0 items-center justify-center rounded-md border border-border bg-surface-raised">
                <Gavel aria-hidden="true" className="h-5 w-5 text-accent" />
              </div>
              <div className="min-w-0">
                <p className="text-sm font-medium text-muted-foreground">
                  {t("review.arbiterVerdict")}
                </p>
                <h2 id="verdict-title" className="mt-2 text-xl font-semibold">
                  {isLoading ? t("review.loadingVerdict") : error ? t("review.unavailable") : verdict}
                </h2>
                {isLoading ? (
                  <p className="mt-3 text-sm leading-6 text-muted-foreground">
                    {t("review.loadingCurrentState")}
                  </p>
                ) : error ? (
                  <div role="alert" className="mt-3 grid gap-3 text-sm leading-6 text-blocker">
                    <p>{error}</p>
                    <button
                      type="button"
                      onClick={() => setReloadKey((key) => key + 1)}
                      className="focus-ring inline-flex h-10 w-fit items-center justify-center rounded-md border border-blocker/30 px-3 text-sm font-semibold"
                    >
                      {t("common.retry")}
                    </button>
                  </div>
                ) : (
                  <p className="mt-3 text-sm leading-6 text-muted-foreground">
                    {t("review.finalVerdictSummary", { verdict, fatalFindings })}
                  </p>
                )}
              </div>
            </div>
          </section>
          {!isLoading && !error && qualityReport ? (
            <section className="workbench-panel rounded-lg p-5 sm:p-6" aria-labelledby="quality-title">
              <div className="flex items-start justify-between gap-4">
                <div>
                  <p className="text-sm font-medium text-muted-foreground">
                    {t("review.qualityReport")}
                  </p>
                  <h2 id="quality-title" className="mt-2 text-xl font-semibold">
                    {formatVerdict(language, qualityReport.final_verdict)}
                  </h2>
                </div>
                {qualityReport.human_confirmation_required ? (
                  <div className="flex shrink-0 flex-wrap gap-2">
                    <button
                      type="button"
                      onClick={() => void handleQualityConfirmation("confirm_human_review")}
                      disabled={isConfirming}
                      className="focus-ring inline-flex h-9 items-center justify-center rounded-md border border-border bg-surface-raised px-3 text-sm font-semibold transition hover:bg-surface disabled:cursor-not-allowed disabled:opacity-60"
                    >
                      {t("review.confirmHumanReview")}
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleQualityConfirmation("mark_false_positive")}
                      disabled={isConfirming}
                      className="focus-ring inline-flex h-9 items-center justify-center rounded-md border border-border bg-surface-raised px-3 text-sm font-semibold transition hover:bg-surface disabled:cursor-not-allowed disabled:opacity-60"
                    >
                      {t("review.markFalsePositive")}
                    </button>
                  </div>
                ) : null}
              </div>
              {confirmationError ? (
                <p role="alert" className="mt-3 text-sm leading-6 text-blocker">
                  {confirmationError}
                </p>
              ) : null}
              <div className="mt-4 grid gap-2 text-sm sm:grid-cols-2">
                <div className="rounded-md border border-border bg-surface-raised p-3">
                  <p className="text-xs font-medium uppercase text-muted-foreground">
                    {t("review.falsePositive")}
                  </p>
                  <p className="mt-1 font-semibold">
                    {formatStatus(language, falsePositiveState ?? qualityReport.false_positive_state)}
                  </p>
                </div>
                <div className="rounded-md border border-border bg-surface-raised p-3">
                  <p className="text-xs font-medium uppercase text-muted-foreground">
                    {t("review.humanConfirmation")}
                  </p>
                  <p className="mt-1 font-semibold">
                    {formatStatus(language, humanConfirmationState ?? qualityReport.human_confirmation_state)}
                  </p>
                </div>
              </div>
              <div className="mt-4 grid grid-cols-3 gap-2 text-sm">
                <div className="rounded-md bg-surface-raised p-3">
                  <p className="text-xs font-medium uppercase text-muted-foreground">{t("review.fatal")}</p>
                  <p className="mt-1 text-lg font-semibold">{qualityReport.fatal_count}</p>
                </div>
                <div className="rounded-md bg-surface-raised p-3">
                  <p className="text-xs font-medium uppercase text-muted-foreground">{t("review.important")}</p>
                  <p className="mt-1 text-lg font-semibold">{qualityReport.important_count}</p>
                </div>
                <div className="rounded-md bg-surface-raised p-3">
                  <p className="text-xs font-medium uppercase text-muted-foreground">{t("review.suggestion")}</p>
                  <p className="mt-1 text-lg font-semibold">{qualityReport.suggestion_count}</p>
                </div>
              </div>
              {Array.isArray(qualityReport.explanations) &&
              qualityReport.explanations.length > 0 ? (
                <ul className="mt-4 space-y-3">
                  {qualityReport.explanations.map((explanation, index) => (
                    <li
                      key={`${explanation.category}-${index}`}
                      className="rounded-md border border-border bg-surface-raised p-3"
                    >
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="rounded-sm bg-blocker/10 px-2 py-1 text-xs font-semibold uppercase text-blocker">
                          {formatStatus(language, explanation.severity)}
                        </span>
                        <span className="text-sm font-semibold">
                          {formatCategory(language, explanation.category)}
                        </span>
                      </div>
                      {explanation.evidence_quote ? (
                        <p className="mt-3 text-sm leading-6 text-muted-foreground">
                          {explanation.evidence_quote}
                        </p>
                      ) : null}
                      <p className="mt-2 text-sm leading-6">{explanation.suggested_action}</p>
                    </li>
                  ))}
                </ul>
              ) : null}
            </section>
          ) : null}
        </div>
      </section>

      <section className="workbench-panel rounded-lg p-5 sm:p-6">
        <p className="text-sm font-medium text-muted-foreground">
          {t("review.primaryAction")}
        </p>
        <h2 className="mt-2 text-xl font-semibold">{t("review.rewriteUnsupportedKnowledge")}</h2>
        <p className="mt-3 max-w-3xl text-sm leading-6 text-muted-foreground">
          {t("review.rewriteUnsupportedKnowledgeDetail")}
        </p>
      </section>
    </div>
  );
}
