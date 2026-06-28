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
import { useI18n } from "../i18n";
import { useSessionStore } from "../stores/sessionStore";

function formatVerdict(verdict: string): string {
  return verdict.replace(/_/g, " ");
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

function riskDetailForReview(review: CurrentReview): string {
  if (review.risk_action === "pause_for_human") {
    return "Pause for human";
  }

  if (
    review.final_verdict === "blocked" ||
    review.final_verdict === "human_review" ||
    review.fatal_findings > 0
  ) {
    return "Pause for human";
  }

  return "Audit pressure";
}

export function Review() {
  const { t } = useI18n();
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const setCurrentPage = useSessionStore((state) => state.setCurrentPage);
  const [review, setReview] = useState<CurrentReview | null>(null);
  const [qualityReport, setQualityReport] = useState<QualityReportResponse | null>(null);
  const [falsePositiveState, setFalsePositiveState] = useState<string | null>(null);
  const [humanConfirmationState, setHumanConfirmationState] = useState<string | null>(null);
  const [confirmationError, setConfirmationError] = useState<string | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);

  useEffect(() => {
    let active = true;

    async function loadReview() {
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
          setError(
            loadError instanceof Error
              ? `Review data unavailable: ${loadError.message}`
              : "Review data unavailable.",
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
  }, [currentNovelId, reloadKey]);

  const verdict = review ? formatVerdict(review.final_verdict) : "pending";
  const fatalFindings = review?.fatal_findings ?? 0;
  const riskScore = review ? riskScoreForReview(review) : 0;
  const riskDetail = review ? riskDetailForReview(review) : "Audit pressure";

  async function handleQualityConfirmation(action: QualityConfirmationAction) {
    setConfirmationError(null);

    try {
      const response = await confirmQualityReport(currentNovelId, action);
      setFalsePositiveState(response.false_positive_state);
      setHumanConfirmationState(response.human_confirmation_state);
    } catch (confirmationFailure) {
      setConfirmationError(
        confirmationFailure instanceof Error
          ? confirmationFailure.message
          : "Failed to update quality confirmation.",
      );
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

      <section className="grid gap-4 lg:grid-cols-[minmax(0,1.25fr)_minmax(300px,0.75fr)]">
        <AuditPanel />
        <div className="flex flex-col gap-4">
          {!isLoading && !error && review ? (
            <RiskMeter score={riskScore} detail={riskDetail} />
          ) : (
            <section className="workbench-panel rounded-lg p-5 sm:p-6">
              <p className="text-sm font-medium text-muted-foreground">Risk</p>
              <h2 className="mt-2 text-xl font-semibold">
                {isLoading ? "Loading risk metric" : "Risk metric unavailable"}
              </h2>
              <p className="mt-3 text-sm leading-6 text-muted-foreground">
                {isLoading
                  ? "Waiting for review data before scoring fatal risk."
                  : "Review data could not be loaded, so no safe risk score is shown."}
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
                  {isLoading ? "Loading verdict" : error ? "Review unavailable" : verdict}
                </h2>
                {isLoading ? (
                  <p className="mt-3 text-sm leading-6 text-muted-foreground">
                    Loading current review state.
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
                    Final verdict: {verdict}. Fatal findings: {fatalFindings}.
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
                    {formatVerdict(qualityReport.final_verdict)}
                  </h2>
                </div>
                {qualityReport.human_confirmation_required ? (
                  <div className="flex shrink-0 flex-wrap gap-2">
                    <button
                      type="button"
                      onClick={() => void handleQualityConfirmation("confirm_human_review")}
                      className="focus-ring inline-flex h-9 items-center justify-center rounded-md border border-border bg-surface-raised px-3 text-sm font-semibold transition hover:bg-surface"
                    >
                      Confirm human review
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleQualityConfirmation("mark_false_positive")}
                      className="focus-ring inline-flex h-9 items-center justify-center rounded-md border border-border bg-surface-raised px-3 text-sm font-semibold transition hover:bg-surface"
                    >
                      Mark false positive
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
                    False positive
                  </p>
                  <p className="mt-1 font-semibold">
                    {falsePositiveState ?? qualityReport.false_positive_state}
                  </p>
                </div>
                <div className="rounded-md border border-border bg-surface-raised p-3">
                  <p className="text-xs font-medium uppercase text-muted-foreground">
                    Human confirmation
                  </p>
                  <p className="mt-1 font-semibold">
                    {humanConfirmationState ?? qualityReport.human_confirmation_state}
                  </p>
                </div>
              </div>
              <div className="mt-4 grid grid-cols-3 gap-2 text-sm">
                <div className="rounded-md bg-surface-raised p-3">
                  <p className="text-xs font-medium uppercase text-muted-foreground">Fatal</p>
                  <p className="mt-1 text-lg font-semibold">{qualityReport.fatal_count}</p>
                </div>
                <div className="rounded-md bg-surface-raised p-3">
                  <p className="text-xs font-medium uppercase text-muted-foreground">Important</p>
                  <p className="mt-1 text-lg font-semibold">{qualityReport.important_count}</p>
                </div>
                <div className="rounded-md bg-surface-raised p-3">
                  <p className="text-xs font-medium uppercase text-muted-foreground">Suggestion</p>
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
                          {explanation.severity}
                        </span>
                        <span className="text-sm font-semibold">{explanation.category}</span>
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
        <h2 className="mt-2 text-xl font-semibold">Rewrite unsupported knowledge as suspicion</h2>
        <p className="mt-3 max-w-3xl text-sm leading-6 text-muted-foreground">
          Replace Mei's direct statement about the sealed ember vein with a grounded inference from
          accepted furnace debt rumors, then resubmit the chapter for arbitration.
        </p>
      </section>
    </div>
  );
}
