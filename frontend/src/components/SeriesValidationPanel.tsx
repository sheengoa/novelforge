import { Activity, AlertTriangle, Gauge, Milestone } from "lucide-react";

type PlotlineRisk = {
  name: string;
  risk: number;
  status: string;
};

type PacingPoint = {
  label: string;
  intensity: number;
  anchored?: boolean;
  chapterSlot?: number | null;
};

type ForeshadowingItem = {
  description: string;
  status: string;
};

type ValidationRecord = {
  severity: string;
  category: string;
  description: string;
};

type SeriesValidationPanelProps = {
  plotlines: PlotlineRisk[];
  pacing: PacingPoint[];
  foreshadowing: ForeshadowingItem[];
  validations: ValidationRecord[];
};

function percent(value: number): string {
  return `${Math.round(value * 100)}%`;
}

export function SeriesValidationPanel({
  plotlines,
  pacing,
  foreshadowing,
  validations,
}: SeriesValidationPanelProps) {
  return (
    <section className="grid gap-4 lg:grid-cols-4">
      <div className="workbench-panel rounded-lg p-5">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <Milestone aria-hidden="true" className="h-4 w-4" />
          主线风险
        </div>
        <div className="mt-4 space-y-3">
          {plotlines.map((line) => (
            <div key={line.name}>
              <div className="flex items-center justify-between gap-3 text-sm">
                <span className="font-semibold">{line.name} 风险</span>
                <span className="text-muted-foreground">{percent(line.risk)}</span>
              </div>
              <div className="mt-2 h-2 rounded-full bg-muted">
                <div className="h-full rounded-full bg-risk" style={{ width: percent(line.risk) }} />
              </div>
              <p className="mt-1 text-xs text-muted-foreground">{line.status}</p>
            </div>
          ))}
        </div>
      </div>

      <div className="workbench-panel rounded-lg p-5">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <Gauge aria-hidden="true" className="h-4 w-4" />
          节奏
        </div>
        <div className="mt-4 space-y-3">
          {pacing.map((point) => (
            <div key={point.label} className="rounded-md bg-surface-raised px-3 py-2 text-sm">
              <div className="flex items-center justify-between gap-3">
                <span className="font-semibold">{point.label}</span>
                <span className="text-muted-foreground">{percent(point.intensity)}</span>
              </div>
              {point.anchored || point.chapterSlot ? (
                <div className="mt-2 flex flex-wrap gap-2 text-xs font-semibold">
                  {point.anchored ? (
                    <span className="rounded-full border border-pass/30 bg-pass/10 px-2 py-1 text-pass">
                      锚定
                    </span>
                  ) : null}
                  {point.chapterSlot ? (
                    <span className="rounded-full border border-border bg-surface px-2 py-1 text-muted-foreground">
                      第 {point.chapterSlot} 章
                    </span>
                  ) : null}
                </div>
              ) : null}
            </div>
          ))}
        </div>
      </div>

      <div className="workbench-panel rounded-lg p-5">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <Activity aria-hidden="true" className="h-4 w-4" />
          伏笔
        </div>
        <div className="mt-4 space-y-2">
          {foreshadowing.map((item) => (
            <div key={item.description} className="rounded-md bg-surface-raised px-3 py-2 text-sm">
              <p className="font-semibold">{item.description}</p>
              <p className="mt-1 text-xs text-muted-foreground">{item.status}</p>
            </div>
          ))}
        </div>
      </div>

      <div className="workbench-panel rounded-lg p-5">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <AlertTriangle aria-hidden="true" className="h-4 w-4" />
          反向校验
        </div>
        <div className="mt-4 space-y-2">
          {validations.map((record) => (
            <div key={`${record.category}-${record.description}`} className="rounded-md border border-border p-3 text-sm">
              <div className="flex items-center justify-between gap-3">
                <span className="font-semibold">{record.category}</span>
                <span className="text-muted-foreground">{record.severity}</span>
              </div>
              <p className="mt-2 text-muted-foreground">{record.description}</p>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
