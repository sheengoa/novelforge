import {
  AlertTriangle,
  CheckCircle2,
  Clock3,
  FileCheck2,
  Gauge,
  Pause,
  PenLine,
  ShieldX,
  Sparkles,
} from "lucide-react";

import { useSessionStore } from "../stores/sessionStore";

const metrics = [
  {
    label: "Elapsed",
    value: "42m",
    detail: "draft loop running",
    icon: Clock3,
  },
  {
    label: "Blockers",
    value: "1",
    detail: "fatal issue",
    icon: ShieldX,
  },
  {
    label: "Accepted",
    value: "2/3",
    detail: "scenes cleared",
    icon: FileCheck2,
  },
];

const sceneSteps = [
  { label: "Opening pack", status: "Accepted", tone: "pass" },
  { label: "Scene one", status: "Accepted", tone: "pass" },
  { label: "Scene two", status: "Observed", tone: "neutral" },
  { label: "Scene three", status: "Blocked", tone: "blocker" },
];

function toneClass(tone: string) {
  if (tone === "pass") {
    return "border-pass/30 bg-pass/10 text-pass";
  }

  if (tone === "blocker") {
    return "border-blocker/30 bg-blocker/10 text-blocker";
  }

  return "border-border bg-muted text-muted-foreground";
}

export function Dashboard() {
  const setCurrentPage = useSessionStore((state) => state.setCurrentPage);

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <section className="flex flex-col gap-5 border-b border-border pb-6 lg:flex-row lg:items-end lg:justify-between">
        <div className="min-w-0">
          <p className="text-sm font-medium text-muted-foreground">Ember Ascendant</p>
          <h1 className="mt-2 text-3xl font-semibold leading-tight sm:text-4xl">
            NovelForge Workbench
          </h1>
          <p className="mt-3 max-w-2xl text-base leading-7 text-muted-foreground">
            Scene drafting is paused at audit arbitration while the accepted timeline remains
            protected from unsupported character knowledge.
          </p>
        </div>
        <div className="flex flex-wrap gap-3">
          <button
            type="button"
            onClick={() => setCurrentPage("editor")}
            className="focus-ring inline-flex h-11 items-center justify-center gap-2 rounded-md bg-accent px-4 text-sm font-semibold text-accent-foreground transition hover:opacity-95"
          >
            <PenLine aria-hidden="true" className="h-4 w-4" />
            Continue writing
          </button>
          <button
            type="button"
            aria-label="Pause current task"
            title="Pause current task"
            className="focus-ring inline-flex h-11 w-11 items-center justify-center rounded-md border border-border bg-surface text-muted-foreground transition hover:bg-surface-raised hover:text-foreground"
          >
            <Pause aria-hidden="true" className="h-4 w-4" />
          </button>
        </div>
      </section>

      <section className="grid gap-4 lg:grid-cols-[minmax(0,1.45fr)_minmax(320px,0.75fr)]">
        <div className="workbench-panel rounded-lg p-5 sm:p-6">
          <div className="flex flex-col gap-5 xl:flex-row xl:items-start xl:justify-between">
            <div className="min-w-0">
              <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
                <Gauge aria-hidden="true" className="h-4 w-4" />
                Current task
              </div>
              <h2 className="mt-3 text-2xl font-semibold leading-tight">
                Audit and repair scene three
              </h2>
              <p className="mt-3 max-w-2xl text-sm leading-6 text-muted-foreground">
                The observer flagged a premature revelation about the ember vein. Arbiter is
                holding acceptance until the scene cites a prior discovery or rewrites the beat.
              </p>
            </div>

            <div className="flex min-h-32 w-full max-w-44 shrink-0 flex-col justify-between rounded-lg border border-risk/30 bg-risk/10 p-4 text-risk-foreground">
              <div className="flex items-center justify-between gap-3">
                <span className="text-sm font-medium">Risk</span>
                <AlertTriangle aria-hidden="true" className="h-5 w-5" />
              </div>
              <div className="text-5xl font-semibold tabular-nums leading-none">90</div>
              <div className="h-2 rounded-full bg-risk/20">
                <div className="h-2 w-[90%] rounded-full bg-risk" />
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
          <div className="flex items-center justify-between gap-3">
            <div>
              <p className="text-sm font-medium text-muted-foreground">Automation mode</p>
              <h2 className="mt-2 text-xl font-semibold">Guarded drafting</h2>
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
              <p className="text-sm font-medium text-blocker">Blocking issue</p>
              <h2 className="mt-2 text-xl font-semibold">Character knowledge leak</h2>
              <p className="mt-3 text-sm leading-6 text-muted-foreground">
                Mei speaks about the sealed ember vein before any accepted event shows she learned
                it. Rewrite the line or attach evidence from an accepted discovery beat.
              </p>
              <button
                type="button"
                onClick={() => setCurrentPage("review")}
                className="focus-ring mt-5 inline-flex h-11 items-center justify-center gap-2 rounded-md border border-border bg-surface px-4 text-sm font-semibold transition hover:bg-surface-raised"
              >
                <AlertTriangle aria-hidden="true" className="h-4 w-4 text-blocker" />
                Open review
              </button>
            </div>
          </div>
        </div>

        <div className="workbench-panel rounded-lg p-5 sm:p-6">
          <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
            <div>
              <p className="text-sm font-medium text-muted-foreground">Latest accepted facts</p>
              <h2 className="mt-2 text-xl font-semibold">Projection state is current</h2>
            </div>
            <div className="inline-flex h-10 items-center gap-2 rounded-full border border-pass/30 bg-pass/10 px-3 text-sm font-semibold text-pass">
              <CheckCircle2 aria-hidden="true" className="h-4 w-4" />
              128 events
            </div>
          </div>
          <div className="mt-6 grid gap-3 sm:grid-cols-3">
            {["Outer sect pressure", "Ember debt planted", "Rival oath witnessed"].map((fact) => (
              <div key={fact} className="min-h-24 rounded-md border border-border bg-surface-raised p-4">
                <p className="text-sm font-semibold">{fact}</p>
                <p className="mt-3 text-sm leading-6 text-muted-foreground">
                  Accepted into the chapter projection and available for downstream drafting.
                </p>
              </div>
            ))}
          </div>
        </div>
      </section>
    </div>
  );
}
