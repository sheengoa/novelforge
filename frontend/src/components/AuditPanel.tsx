import { AlertTriangle, ClipboardCheck, FileSearch, ShieldAlert } from "lucide-react";

type AuditPanelProps = {
  compact?: boolean;
};

export function AuditPanel({ compact = false }: AuditPanelProps) {
  return (
    <section className="workbench-panel rounded-lg p-5 sm:p-6" aria-labelledby="audit-panel-title">
      <div className="flex items-start gap-4">
        <div className="flex h-11 w-11 shrink-0 items-center justify-center rounded-md border border-blocker/30 bg-blocker/10">
          <ShieldAlert aria-hidden="true" className="h-5 w-5 text-blocker" />
        </div>
        <div className="min-w-0">
          <p className="text-sm font-medium text-blocker">Fatal audit</p>
          <h2 id="audit-panel-title" className="mt-2 text-xl font-semibold">
            Character knowledge leak
          </h2>
          <p className="mt-3 text-sm leading-6 text-muted-foreground">
            Mei states the sealed ember vein exists before any accepted scene establishes how she
            learned it.
          </p>
        </div>
      </div>

      <div className="mt-5 grid gap-3">
        <div className="rounded-md border border-border bg-surface-raised p-4">
          <div className="flex items-center gap-2 text-sm font-semibold">
            <FileSearch aria-hidden="true" className="h-4 w-4 text-muted-foreground" />
            Fatal finding evidence
          </div>
          <p className="mt-3 text-sm leading-6 text-muted-foreground">
            Scene three line 42 references the vein directly; accepted projection only contains
            rumors of furnace debt.
          </p>
        </div>
        {!compact ? (
          <div className="rounded-md border border-border bg-surface-raised p-4">
            <div className="flex items-center gap-2 text-sm font-semibold">
              <ClipboardCheck aria-hidden="true" className="h-4 w-4 text-muted-foreground" />
              Audit recommendation
            </div>
            <p className="mt-3 text-sm leading-6 text-muted-foreground">
              Rewrite the line as suspicion, or add accepted evidence from a prior discovery beat
              before resubmitting the chapter.
            </p>
          </div>
        ) : null}
      </div>

      <button
        type="button"
        className="focus-ring mt-5 inline-flex h-11 items-center justify-center gap-2 rounded-md border border-border bg-surface px-4 text-sm font-semibold transition hover:bg-surface-raised"
      >
        <AlertTriangle aria-hidden="true" className="h-4 w-4 text-blocker" />
        Inspect evidence
      </button>
    </section>
  );
}
