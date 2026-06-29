import { AlertTriangle, ClipboardCheck, FileSearch, ShieldAlert } from "lucide-react";
import { useEffect, useState } from "react";

import { getCurrentReadModel, type CurrentReadModel } from "../api/client";
import { formatCategory, useI18n } from "../i18n";
import { useSessionStore } from "../stores/sessionStore";

type AuditPanelProps = {
  compact?: boolean;
};

export function AuditPanel({ compact = false }: AuditPanelProps) {
  const { language, t } = useI18n();
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const [readModel, setReadModel] = useState<CurrentReadModel | null>(null);

  useEffect(() => {
    let active = true;

    async function loadAuditEvidence() {
      if (!currentNovelId) {
        setReadModel(null);
        return;
      }

      try {
        const current = await getCurrentReadModel(currentNovelId);

        if (active) {
          setReadModel(current);
        }
      } catch {
        if (active) {
          setReadModel(null);
        }
      }
    }

    void loadAuditEvidence();

    return () => {
      active = false;
    };
  }, [currentNovelId]);

  const fatalFinding = readModel?.latest_verdict?.accepted_findings.find(
    (finding) => finding.severity === "fatal",
  );
  const evidence = fatalFinding?.evidence[0]?.quote;
  const recommendation = fatalFinding?.suggested_action;
  const auditTitle = fatalFinding
    ? formatCategory(language, fatalFinding.category)
    : readModel
      ? t("component.noFatalAuditFinding")
      : t("component.auditEvidenceLoading");
  const auditSummary =
    evidence ??
    (readModel
      ? t("component.noFatalEvidence")
      : t("component.waitingAuditEvidence"));

  return (
    <section className="workbench-panel rounded-lg p-5 sm:p-6" aria-labelledby="audit-panel-title">
      <div className="flex items-start gap-4">
        <div className="flex h-11 w-11 shrink-0 items-center justify-center rounded-md border border-blocker/30 bg-blocker/10">
          <ShieldAlert aria-hidden="true" className="h-5 w-5 text-blocker" />
        </div>
        <div className="min-w-0">
          <p className="text-sm font-medium text-blocker">{t("component.fatalAudit")}</p>
          <h2 id="audit-panel-title" className="mt-2 text-xl font-semibold">
            {auditTitle}
          </h2>
          <p className="mt-3 text-sm leading-6 text-muted-foreground">
            {auditSummary}
          </p>
        </div>
      </div>

      <div className="mt-5 grid gap-3">
        <div className="rounded-md border border-border bg-surface-raised p-4">
          <div className="flex items-center gap-2 text-sm font-semibold">
            <FileSearch aria-hidden="true" className="h-4 w-4 text-muted-foreground" />
            {t("component.fatalEvidence")}
          </div>
          <p className="mt-3 text-sm leading-6 text-muted-foreground">
            {auditSummary}
          </p>
        </div>
        {!compact ? (
          <div className="rounded-md border border-border bg-surface-raised p-4">
            <div className="flex items-center gap-2 text-sm font-semibold">
              <ClipboardCheck aria-hidden="true" className="h-4 w-4 text-muted-foreground" />
              {t("component.auditRecommendation")}
            </div>
            <p className="mt-3 text-sm leading-6 text-muted-foreground">
              {recommendation ??
                (readModel
                  ? t("component.noBlockingRecommendation")
                  : t("component.loadProjectionBeforeRecommendations"))}
            </p>
          </div>
        ) : null}
      </div>

      <button
        type="button"
        className="focus-ring mt-5 inline-flex h-11 items-center justify-center gap-2 rounded-md border border-border bg-surface px-4 text-sm font-semibold transition hover:bg-surface-raised"
      >
        <AlertTriangle aria-hidden="true" className="h-4 w-4 text-blocker" />
        {t("component.inspectEvidence")}
      </button>
    </section>
  );
}
