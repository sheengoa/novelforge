import { useEffect, useState } from "react";
import {
  Activity,
  Download,
  History,
  KeyRound,
  Radio,
  Settings2,
  SlidersHorizontal,
} from "lucide-react";

import {
  checkProviderHealth,
  exportDiagnostics,
  getDiagnostics,
  getOperations,
  getSettings,
  recoverBackupRestore,
  recoverProviderConfig,
  saveProviderSettings,
  type DiagnosticsResponse,
  type OperationHistoryItem,
  type SettingsResponse,
} from "../api/client";
import { TaskStatusBar } from "../components/TaskStatusBar";
import { formatStatus, useI18n } from "../i18n";
import { exportNovel as fetchNovelExport, type NovelExportFormat } from "../api/client";
import { useSessionStore } from "../stores/sessionStore";

function looksLikeSecret(value: string): boolean {
  const trimmed = value.trim();

  return (
    /^sk-[A-Za-z0-9_-]{16,}$/i.test(trimmed) ||
    /^AKIA[0-9A-Z]{16}$/i.test(trimmed) ||
    /^(?:[A-Za-z0-9+/]{20,}={0,2})$/.test(trimmed)
  );
}

export function Settings() {
  const { language, t } = useI18n();
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const currentNovelName = useSessionStore((state) => state.currentNovelName);
  const [settings, setSettings] = useState<SettingsResponse | null>(null);
  const [providerKind, setProviderKind] = useState("mock");
  const [baseUrl, setBaseUrl] = useState("");
  const [model, setModel] = useState("mock-three-scenes");
  const [apiKeyEnv, setApiKeyEnv] = useState("");
  const [allowLocalBaseUrl, setAllowLocalBaseUrl] = useState(false);
  const [healthStatus, setHealthStatus] = useState<string | null>(null);
  const [diagnostics, setDiagnostics] = useState<DiagnosticsResponse | null>(null);
  const [operations, setOperations] = useState<OperationHistoryItem[]>([]);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [diagnosticsError, setDiagnosticsError] = useState<string | null>(null);
  const [operationsError, setOperationsError] = useState<string | null>(null);
  const [exportStatus, setExportStatus] = useState<string | null>(null);
  const [exportError, setExportError] = useState<string | null>(null);
  const [recoveryMessage, setRecoveryMessage] = useState<string | null>(null);
  const [backupRecoveryMessage, setBackupRecoveryMessage] = useState<string | null>(null);
  const [realProviderCheckMessage, setRealProviderCheckMessage] = useState<string | null>(null);
  const [providerSaveMessage, setProviderSaveMessage] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [isSavingProvider, setIsSavingProvider] = useState(false);
  const [reloadKey, setReloadKey] = useState(0);

  useEffect(() => {
    let active = true;

    async function loadSettings() {
      setIsLoading(true);
      setError(null);
      setDiagnosticsError(null);
      setOperationsError(null);

      try {
        const [response, diagnosticsResponse, operationsResponse] = await Promise.all([
          getSettings(),
          getDiagnostics().catch((loadError) => {
            if (active) {
              setDiagnosticsError(
                loadError instanceof Error
                  ? t("settings.diagnosticsUnavailableWithMessage", { message: loadError.message })
                  : t("settings.diagnosticsUnavailable"),
              );
            }
            return null;
          }),
          getOperations().catch((loadError) => {
            if (active) {
              setOperationsError(
                loadError instanceof Error
                  ? t("settings.operationHistoryUnavailableWithMessage", {
                      message: loadError.message,
                    })
                  : t("settings.operationHistoryUnavailable"),
              );
            }
            return null;
          }),
        ]);

        if (active) {
          setSettings(response);
          setProviderKind(response.provider_kind);
          setBaseUrl(response.base_url ?? "");
          setModel(response.model);
          setApiKeyEnv(response.api_key_env ?? "");
          setAllowLocalBaseUrl(response.allow_local_base_url);
          setDiagnostics(diagnosticsResponse);
          setOperations(operationsResponse?.operations ?? []);
        }
      } catch (loadError) {
        if (active) {
          setError(
            loadError instanceof Error
              ? t("settings.settingsUnavailableWithMessage", { message: loadError.message })
              : t("settings.settingsUnavailable"),
          );
        }
      } finally {
        if (active) {
          setIsLoading(false);
        }
      }
    }

    void loadSettings();

    return () => {
      active = false;
    };
  }, [reloadKey]);

  const keyConfigured = settings?.api_key_configured ?? false;
  const providerText = error
    ? t("settings.providerUnavailable")
    : isLoading
      ? t("settings.providerLoading")
      : t("settings.providerConfigured", { provider: providerKind });
  const providerBadge = error
    ? t("common.unavailable")
    : isLoading
      ? t("common.checking")
      : providerKind;
  const qualityMetrics = diagnostics?.quality_metrics;
  const credentialText = error
    ? t("settings.credentialUnavailable")
    : isLoading
      ? t("settings.credentialLoading")
      : keyConfigured
        ? t("settings.credentialMasked")
        : t("settings.credentialMissing");
  const credentialBadge = error
    ? t("common.unavailable")
    : isLoading
      ? t("settings.checkingCredential")
      : keyConfigured
      ? t("common.maskedCredential")
      : t("common.notConfigured");

  function triggerDownload(filename: string, content: string, mimeType: string) {
    const blob = new Blob([content], { type: mimeType });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = filename;
    document.body.appendChild(link);
    link.click();
    link.remove();
    URL.revokeObjectURL(url);
  }

  async function handleExportNovel(format: NovelExportFormat = "json") {
    if (!currentNovelId) {
      setExportStatus(t("settings.selectNovelBeforeExporting"));
      return;
    }

    setExportStatus(null);
    setExportError(null);

    try {
      const exported = await fetchNovelExport(currentNovelId, format);
      const title = typeof exported === "string" ? currentNovelName || "novel" : exported.title || currentNovelName || "novel";

      if (format === "json" && typeof exported !== "string") {
        triggerDownload(`${title}-export.json`, JSON.stringify(exported, null, 2), "application/json");
      } else if (format === "txt" && typeof exported === "string") {
        triggerDownload(`${title}-export.txt`, exported, "text/plain;charset=utf-8");
      } else if (format === "md" && typeof exported === "string") {
        triggerDownload(`${title}-export.md`, exported, "text/markdown;charset=utf-8");
      }
      setExportStatus(t("settings.exportReady"));
    } catch (error) {
      setExportError(
        error instanceof Error
          ? t("settings.exportUnavailableWithMessage", { message: error.message })
          : t("settings.exportUnavailable"),
      );
    }
  }

  async function handleExportDiagnostics() {
    setExportStatus(null);
    setExportError(null);

    try {
      const exported = await exportDiagnostics();
      const blob = new Blob([JSON.stringify(exported, null, 2)], {
        type: "application/json",
      });
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = `novelforge-diagnostics-${exported.trace_id}.json`;
      document.body.appendChild(link);
      link.click();
      link.remove();
      URL.revokeObjectURL(url);
      setExportStatus(t("settings.diagnosticsExportReady"));
    } catch (error) {
      setExportError(
        error instanceof Error
          ? t("settings.diagnosticsExportUnavailableWithMessage", { message: error.message })
          : t("settings.diagnosticsExportUnavailable"),
      );
    }
  }

  async function handleProviderHealthCheck() {
    try {
      setActionError(null);
      const health = await checkProviderHealth();
      setHealthStatus(health.status);
    } catch (error) {
      setActionError(
        error instanceof Error
          ? t("settings.providerHealthFailedWithMessage", { message: error.message })
          : t("settings.providerHealthFailed"),
      );
    }
  }

  async function handleRealProviderCheck() {
    try {
      setActionError(null);
      const health = await checkProviderHealth();
      setHealthStatus(health.status);
      setRealProviderCheckMessage(
        health.status === "ok"
          ? t("settings.realProviderCheckPassed")
          : t("settings.realProviderCheckFailed"),
      );
    } catch (error) {
      setActionError(
        error instanceof Error
          ? t("settings.realProviderCheckFailedWithMessage", { message: error.message })
          : t("settings.realProviderCheckFailed"),
      );
    }
  }

  async function handleSaveProviderSettings() {
    try {
      setActionError(null);
      setProviderSaveMessage(null);

      if (apiKeyEnv.trim() && looksLikeSecret(apiKeyEnv)) {
        setActionError(t("settings.apiKeyEnvLooksLikeSecret"));
        return;
      }

      setIsSavingProvider(true);
      const saved = await saveProviderSettings({
        provider_kind: providerKind,
        base_url: baseUrl.trim() ? baseUrl.trim() : null,
        model,
        api_key_env: apiKeyEnv.trim() ? apiKeyEnv.trim() : null,
        allow_local_base_url: allowLocalBaseUrl,
      });
      setSettings(saved);
      setProviderSaveMessage(t("settings.providerSaved"));
    } catch (error) {
      setActionError(
        error instanceof Error
          ? t("settings.providerSaveFailedWithMessage", { message: error.message })
          : t("settings.providerSaveFailed"),
      );
    } finally {
      setIsSavingProvider(false);
    }
  }

  async function handleProviderRecovery() {
    try {
      setActionError(null);
      const recovery = await recoverProviderConfig();
      setRecoveryMessage(
        recovery.status === "ready"
          ? t("settings.providerRecoveryReady")
          : t("settings.providerRecoveryNeedsAction"),
      );
    } catch (error) {
      setActionError(
        error instanceof Error
          ? t("settings.providerRecoveryFailedWithMessage", { message: error.message })
          : t("settings.providerRecoveryFailed"),
      );
    }
  }

  async function handleBackupRecovery() {
    try {
      setActionError(null);
      const recovery = await recoverBackupRestore();
      setBackupRecoveryMessage(
        recovery.status === "ready"
          ? t("settings.backupRecoveryReady")
          : t("settings.backupRecoveryNeedsAction"),
      );
    } catch (error) {
      setActionError(
        error instanceof Error
          ? t("settings.backupRecoveryFailedWithMessage", { message: error.message })
          : t("settings.backupRecoveryFailed"),
      );
    }
  }

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <TaskStatusBar />

      <section className="border-b border-border pb-6">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <Settings2 aria-hidden="true" className="h-4 w-4" />
          {t("settings.kicker")}
        </div>
        <h1 className="mt-2 text-3xl font-semibold leading-tight sm:text-4xl">
          {t("settings.title")}
        </h1>
        <p className="mt-3 max-w-2xl text-base leading-7 text-muted-foreground">
          {t("settings.description")}
        </p>
      </section>

      {error ? (
        <div
          role="alert"
          className="flex flex-col gap-3 rounded-md border border-blocker/30 bg-blocker/10 p-4 text-sm font-semibold text-blocker sm:flex-row sm:items-center sm:justify-between"
        >
          <span>{error}</span>
          <button
            type="button"
            onClick={() => setReloadKey((key) => key + 1)}
            className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-blocker/30 px-3 text-sm font-semibold"
          >
            {t("common.retry")}
          </button>
        </div>
      ) : null}

      {actionError ? (
        <div
          role="alert"
          className="rounded-md border border-blocker/30 bg-blocker/10 p-4 text-sm font-semibold text-blocker"
        >
          {actionError}
        </div>
      ) : null}

      {providerSaveMessage ? (
        <div className="rounded-md border border-pass/30 bg-pass/10 p-4 text-sm font-semibold text-pass">
          {providerSaveMessage}
        </div>
      ) : null}

      <section className="grid gap-4 lg:grid-cols-3">
        <article className="workbench-panel min-h-52 rounded-lg p-5">
          <div className="flex h-11 w-11 items-center justify-center rounded-md border border-border bg-surface-raised">
            <Radio aria-hidden="true" className="h-5 w-5 text-pass" />
          </div>
          <h2 className="mt-5 text-lg font-semibold">{t("settings.providerStatus")}</h2>
          <p className="mt-3 text-sm leading-6 text-muted-foreground">{providerText}</p>
          <span className="mt-5 inline-flex rounded-full border border-pass/30 bg-pass/10 px-3 py-1 text-xs font-semibold text-pass">
            {providerBadge}
          </span>
        </article>

        <article className="workbench-panel min-h-52 rounded-lg p-5">
          <div className="flex h-11 w-11 items-center justify-center rounded-md border border-border bg-surface-raised">
            <KeyRound aria-hidden="true" className="h-5 w-5 text-accent" />
          </div>
          <h2 className="mt-5 text-lg font-semibold">{t("settings.apiKey")}</h2>
          <p className="mt-3 text-sm leading-6 text-muted-foreground">{credentialText}</p>
          <span className="mt-5 inline-flex rounded-full border border-border bg-surface-raised px-3 py-1 text-xs font-semibold text-muted-foreground">
            {credentialBadge}
          </span>
        </article>

        <article className="workbench-panel min-h-52 rounded-lg p-5">
          <div className="flex h-11 w-11 items-center justify-center rounded-md border border-border bg-surface-raised">
            <SlidersHorizontal aria-hidden="true" className="h-5 w-5 text-risk" />
          </div>
          <h2 className="mt-5 text-lg font-semibold">{t("settings.automationMode")}</h2>
          <p className="mt-3 text-sm leading-6 text-muted-foreground">
            {t("settings.guardedDraftingDetail")}
          </p>
          <div className="mt-5 flex min-h-11 items-center justify-between rounded-md border border-border bg-surface-raised px-3">
            <span className="text-sm font-semibold">{t("settings.guarded")}</span>
            <span className="h-5 w-9 rounded-full bg-accent p-0.5">
              <span className="block h-4 w-4 translate-x-4 rounded-full bg-accent-foreground" />
            </span>
          </div>
        </article>
      </section>

      <section className="workbench-panel rounded-lg p-5 sm:p-6" aria-labelledby="diagnostics-title">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <Activity aria-hidden="true" className="h-4 w-4" />
          {t("settings.runtimeTelemetry")}
        </div>
        <h2 id="diagnostics-title" className="mt-2 text-xl font-semibold">
          {t("settings.diagnostics")}
        </h2>
        {diagnosticsError ? (
          <p className="mt-3 text-sm font-semibold text-blocker">{diagnosticsError}</p>
        ) : (
          <div className="mt-5 grid gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-6">
            {[
              {
                label: t("settings.llmCalls"),
                value: diagnostics
                  ? t("settings.callsValue", { count: diagnostics.total_llm_calls })
                  : t("common.loading"),
              },
              {
                label: t("settings.tokenUsage"),
                value: diagnostics
                  ? t("settings.tokensValue", { count: diagnostics.total_tokens })
                  : t("common.loading"),
              },
              {
                label: t("settings.latency"),
                value: diagnostics
                  ? t("settings.latencyValue", { ms: diagnostics.average_latency_ms })
                  : t("common.loading"),
              },
              {
                label: t("settings.errors"),
                value: diagnostics
                  ? t("settings.errorsValue", { count: diagnostics.error_count })
                  : t("common.loading"),
              },
              {
                label: t("settings.blockerRate"),
                value: diagnostics
                  ? t("settings.blockerRateValue", { percent: diagnostics.blocker_rate_percent })
                  : t("common.loading"),
              },
              {
                label: t("settings.humanRate"),
                value: diagnostics
                  ? t("settings.humanRateValue", {
                      percent: diagnostics.human_intervention_rate_percent,
                    })
                  : t("common.loading"),
              },
              {
                label: t("settings.traceIds"),
                value: diagnostics
                  ? t("settings.tracesValue", { count: diagnostics.trace_id_count ?? 0 })
                  : t("common.loading"),
              },
            ].map((item) => (
              <div key={item.label} className="rounded-md border border-border bg-surface-raised p-4">
                <p className="text-xs font-medium uppercase text-muted-foreground">{item.label}</p>
                <p className="mt-2 text-lg font-semibold">{item.value}</p>
              </div>
            ))}
          </div>
        )}
        {diagnostics && !diagnosticsError ? (
          <div className="mt-5 grid gap-3 lg:grid-cols-3">
            <div className="rounded-md border border-border bg-surface-raised p-4">
              <p className="text-xs font-medium uppercase text-muted-foreground">
                {t("settings.latencyBuckets")}
              </p>
              <p className="mt-2 text-sm leading-6">
                {(diagnostics.latency_buckets ?? [])
                  .map((bucket) => `${bucket.bucket}: ${bucket.call_count}`)
                  .join(", ") || t("settings.noLatencySamples")}
              </p>
            </div>
            <div className="rounded-md border border-border bg-surface-raised p-4">
              <p className="text-xs font-medium uppercase text-muted-foreground">
                {t("settings.failureClasses")}
              </p>
              <p className="mt-2 text-sm leading-6">
                {(diagnostics.failure_classes ?? [])
                  .map((failure) => `${failure.error_kind}: ${failure.call_count}`)
                  .join(", ") || t("settings.noFailures")}
              </p>
            </div>
            <div className="rounded-md border border-border bg-surface-raised p-4">
              <p className="text-xs font-medium uppercase text-muted-foreground">
                {t("settings.costByAgent")}
              </p>
              <p className="mt-2 text-sm leading-6">
                {(diagnostics.cost_by_agent ?? [])
                  .map(
                    (cost) =>
                      `${cost.scope}: ${t("settings.tokensValue", {
                        count: cost.total_tokens,
                      })}`,
                  )
                  .join(", ") || t("settings.noAgentCost")}
              </p>
            </div>
            <div className="rounded-md border border-border bg-surface-raised p-4 lg:col-span-3">
              <p className="text-xs font-medium uppercase text-muted-foreground">
                {t("settings.costByNovel")}
              </p>
              <p className="mt-2 text-sm leading-6">
                {(diagnostics.cost_by_novel ?? [])
                  .map(
                    (cost) =>
                      `${cost.scope}: ${t("settings.tokensValue", {
                        count: cost.total_tokens,
                      })}`,
                  )
                  .join(", ") || t("settings.noNovelCost")}
              </p>
            </div>
            <div className="rounded-md border border-border bg-surface-raised p-4 lg:col-span-3">
              <p className="text-xs font-medium uppercase text-muted-foreground">
                {t("settings.qualityMetrics")}
              </p>
              <div className="mt-2 grid gap-2 text-sm leading-6 sm:grid-cols-2 xl:grid-cols-3">
                <span>
                  {qualityMetrics
                    ? t("settings.readModelCount", {
                        count: qualityMetrics.current_read_model_count,
                      })
                    : t("common.loading")}
                </span>
                <span>
                  {qualityMetrics
                    ? t("settings.chapterLengthOkRate", {
                        percent: qualityMetrics.chapter_length_ok_rate_percent,
                      })
                    : t("common.loading")}
                </span>
                <span>
                  {qualityMetrics
                    ? t("settings.chapterContinuationCount", {
                        count: qualityMetrics.chapter_continuation_count,
                      })
                    : t("common.loading")}
                </span>
                <span>
                  {qualityMetrics
                    ? t("settings.averageContinuationRounds", {
                        count: qualityMetrics.average_continuation_rounds,
                      })
                    : t("common.loading")}
                </span>
                <span>
                  {qualityMetrics
                    ? t("settings.blockedVerdictRate", {
                        percent: qualityMetrics.blocked_verdict_rate_percent,
                      })
                    : t("common.loading")}
                </span>
                <span>
                  {qualityMetrics
                    ? t("settings.humanConfirmationRate", {
                        percent: qualityMetrics.human_confirmation_rate_percent,
                      })
                    : t("common.loading")}
                </span>
                <span className="sm:col-span-2 xl:col-span-1">
                  {qualityMetrics
                    ? t("settings.qualityConfirmationCount", {
                        count: qualityMetrics.quality_confirmation_count,
                      })
                    : t("common.loading")}
                </span>
              </div>
            </div>
          </div>
        ) : null}
      </section>

      <section className="workbench-panel rounded-lg p-5 sm:p-6" aria-labelledby="operations-title">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <History aria-hidden="true" className="h-4 w-4" />
          {t("settings.operationLog")}
        </div>
        <h2 id="operations-title" className="mt-2 text-xl font-semibold">
          {t("settings.operationHistory")}
        </h2>
        {operationsError ? (
          <p className="mt-3 text-sm font-semibold text-blocker">{operationsError}</p>
        ) : operations.length === 0 ? (
          <p className="mt-3 text-sm leading-6 text-muted-foreground">
            {t("settings.noOperations")}
          </p>
        ) : (
          <div className="mt-5 divide-y divide-border rounded-md border border-border bg-surface-raised">
            {operations.map((operation) => (
              <div
                key={`${operation.operation_kind}-${operation.created_at}-${operation.message}`}
                className="grid gap-3 p-4 sm:grid-cols-[140px_96px_minmax(0,1fr)_160px] sm:items-center"
              >
                <span className="text-sm font-semibold">{operation.operation_kind}</span>
                <span className="text-sm text-muted-foreground">{operation.status}</span>
                <span className="text-sm leading-6">{operation.message}</span>
                <span className="text-xs text-muted-foreground">{operation.created_at}</span>
              </div>
            ))}
          </div>
        )}
      </section>

      <section className="workbench-panel rounded-lg p-5 sm:p-6" aria-labelledby="export-title">
        <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
          <div>
            <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
              <Download aria-hidden="true" className="h-4 w-4" />
              {t("settings.dataExport")}
            </div>
            <h2 id="export-title" className="mt-2 text-xl font-semibold">
              {t("settings.novelArchive")}
            </h2>
          </div>
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              disabled={!currentNovelId}
              onClick={() => handleExportNovel("json")}
              className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold disabled:cursor-not-allowed disabled:opacity-50"
            >
              {t("settings.exportNovelJson")}
            </button>
            <button
              type="button"
              disabled={!currentNovelId}
              onClick={() => handleExportNovel("txt")}
              className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold disabled:cursor-not-allowed disabled:opacity-50"
            >
              {t("settings.exportNovelTxt")}
            </button>
            <button
              type="button"
              disabled={!currentNovelId}
              onClick={() => handleExportNovel("md")}
              className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold disabled:cursor-not-allowed disabled:opacity-50"
            >
              {t("settings.exportNovelMd")}
            </button>
            <button
              type="button"
              onClick={handleExportDiagnostics}
              className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold"
            >
              {t("settings.exportDiagnostics")}
            </button>
          </div>
        </div>
        {exportStatus ? (
          <p className="mt-3 text-sm font-semibold text-pass">{exportStatus}</p>
        ) : null}
        {!currentNovelId ? (
          <p className="mt-3 text-sm leading-6 text-muted-foreground">
            {t("settings.selectNovelBeforeExporting")}
          </p>
        ) : null}
        {exportError ? (
          <p role="alert" className="mt-3 text-sm font-semibold text-blocker">
            {exportError}
          </p>
        ) : null}
      </section>

      <section className="workbench-panel rounded-lg p-5 sm:p-6" aria-labelledby="backup-title">
        <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
          <div>
            <p className="text-sm font-medium text-muted-foreground">
              {t("settings.backupStorage")}
            </p>
            <h2 id="backup-title" className="mt-2 text-xl font-semibold">
              {t("settings.backupRestore")}
            </h2>
          </div>
          <button
            type="button"
            onClick={handleBackupRecovery}
            className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold"
          >
            {t("settings.checkBackupRecovery")}
          </button>
        </div>
        <p className="mt-3 text-sm leading-6 text-muted-foreground">
          {t("settings.backupRestoreDetail")}
        </p>
        {backupRecoveryMessage ? (
          <p className="mt-3 text-sm font-semibold text-risk">{backupRecoveryMessage}</p>
        ) : null}
      </section>

      <section className="workbench-panel rounded-lg p-5 sm:p-6" aria-labelledby="provider-config-title">
        <div className="flex flex-col gap-2 sm:flex-row sm:items-start sm:justify-between">
          <div>
            <p className="text-sm font-medium text-muted-foreground">
              {t("settings.providerSetup")}
            </p>
            <h2 id="provider-config-title" className="mt-2 text-xl font-semibold">
              {t("settings.modelRoutingDefault")}
            </h2>
          </div>
          {healthStatus ? (
            <span className="rounded-full border border-pass/30 bg-pass/10 px-3 py-1 text-xs font-semibold text-pass">
              {t("settings.healthStatus", { status: formatStatus(language, healthStatus) })}
            </span>
          ) : null}
        </div>
        <div className="mt-5 grid gap-4 md:grid-cols-2">
          <label className="grid gap-2 text-sm font-medium">
            {t("settings.providerKind")}
            <input
              aria-label={t("settings.providerKind")}
              value={providerKind}
              onChange={(event) => setProviderKind(event.target.value)}
              className="focus-ring h-11 rounded-md border border-border bg-background px-3 text-sm"
            />
          </label>
          <label className="grid gap-2 text-sm font-medium">
            {t("settings.model")}
            <input
              aria-label={t("settings.model")}
              value={model}
              onChange={(event) => setModel(event.target.value)}
              className="focus-ring h-11 rounded-md border border-border bg-background px-3 text-sm"
            />
          </label>
          <label className="grid gap-2 text-sm font-medium">
            {t("settings.baseUrl")}
            <input
              aria-label={t("settings.baseUrl")}
              value={baseUrl}
              onChange={(event) => setBaseUrl(event.target.value)}
              className="focus-ring h-11 rounded-md border border-border bg-background px-3 text-sm"
            />
          </label>
          <label className="grid gap-2 text-sm font-medium">
            {t("settings.apiKeyEnv")}
            <input
              aria-label={t("settings.apiKeyEnv")}
              value={apiKeyEnv}
              onChange={(event) => setApiKeyEnv(event.target.value)}
              className="focus-ring h-11 rounded-md border border-border bg-background px-3 text-sm"
            />
          </label>
          <label className="flex min-h-11 items-center gap-3 rounded-md border border-border bg-surface-raised px-3 text-sm font-semibold">
            <input
              type="checkbox"
              checked={allowLocalBaseUrl}
              onChange={(event) => setAllowLocalBaseUrl(event.target.checked)}
              className="h-4 w-4"
            />
            {t("settings.allowLocalProvider")}
          </label>
        </div>
        <div className="mt-5 flex flex-wrap gap-3">
          <button
            type="button"
            onClick={handleSaveProviderSettings}
            disabled={isSavingProvider}
            className="focus-ring inline-flex h-10 items-center justify-center rounded-md bg-accent px-3 text-sm font-semibold text-accent-foreground disabled:cursor-not-allowed disabled:opacity-60"
          >
            {isSavingProvider ? t("common.saving") : t("settings.saveProvider")}
          </button>
          <button
            type="button"
            onClick={handleProviderHealthCheck}
            className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold"
          >
            {t("settings.checkProvider")}
          </button>
          <button
            type="button"
            onClick={handleRealProviderCheck}
            className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold"
          >
            {t("settings.realProviderCheck")}
          </button>
          <button
            type="button"
            onClick={handleProviderRecovery}
            className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold"
          >
            {t("settings.checkRecovery")}
          </button>
        </div>
        {recoveryMessage ? (
          <p className="mt-3 text-sm font-semibold text-risk">{recoveryMessage}</p>
        ) : null}
        {realProviderCheckMessage ? (
          <p className="mt-3 text-sm font-semibold text-pass">{realProviderCheckMessage}</p>
        ) : null}
      </section>
    </div>
  );
}
