import { AlertTriangle, ShieldCheck } from "lucide-react";
import { clsx } from "clsx";

import { useI18n } from "../i18n";

type RiskMeterProps = {
  score: number;
  label?: string;
  detail?: string;
};

export function RiskMeter({ score, label, detail }: RiskMeterProps) {
  const { t } = useI18n();
  const clampedScore = Math.max(0, Math.min(100, score));
  const isHighRisk = clampedScore >= 70;
  const Icon = isHighRisk ? AlertTriangle : ShieldCheck;
  const displayLabel = label ?? t("task.risk");
  const displayDetail = detail ?? t("review.auditPressure");

  return (
    <section
      aria-label={t("component.riskScoreAria", { label: displayLabel, score: clampedScore })}
      className={clsx(
        "flex min-h-36 w-full flex-col justify-between rounded-lg border p-4",
        isHighRisk
          ? "border-risk/30 bg-risk/10 text-risk-foreground"
          : "border-pass/30 bg-pass/10 text-pass",
      )}
    >
      <div className="flex items-center justify-between gap-3">
        <div>
          <p className="text-sm font-semibold">{displayLabel}</p>
          <p className="mt-1 text-xs opacity-85">{displayDetail}</p>
        </div>
        <Icon aria-hidden="true" className="h-5 w-5 shrink-0" />
      </div>
      <div className="mt-5 text-5xl font-semibold tabular-nums leading-none">{clampedScore}</div>
      <div className="mt-4 h-2 rounded-full bg-current/20">
        <div
          className="h-2 rounded-full bg-current"
          style={{ width: `${clampedScore}%` }}
        />
      </div>
    </section>
  );
}
