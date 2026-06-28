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
  exportNovel,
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
import { useI18n } from "../i18n";
import { useSessionStore } from "../stores/sessionStore";

export function Settings() {
  const { t } = useI18n();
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
  const [actionError, setActionError] = useState<string | null>(null);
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
            setDiagnosticsError(
              loadError instanceof Error
                ? `Diagnostics unavailable: ${loadError.message}`
                : "Diagnostics unavailable.",
            );
            return null;
          }),
          getOperations().catch((loadError) => {
            setOperationsError(
              loadError instanceof Error
                ? `Operation history unavailable: ${loadError.message}`
                : "Operation history unavailable.",
            );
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
              ? `Settings unavailable: ${loadError.message}`
              : "Settings unavailable.",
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
    ? "Provider state unavailable."
    : isLoading
      ? "Loading provider state."
      : `Configured provider: ${providerKind}. Review calls use guarded retries.`;
  const providerBadge = error ? "Unavailable" : isLoading ? "Checking" : providerKind;
  const credentialText = error
    ? "Credential state unavailable"
    : isLoading
      ? "Loading credential state."
      : keyConfigured
        ? "Configured and masked. Full key values are never rendered in the workbench."
        : "No API key is configured for this provider.";
  const credentialBadge = error
    ? "Unavailable"
    : isLoading
      ? "Checking credential"
      : keyConfigured
      ? "Masked credential"
      : "Not configured";

  async function handleExportNovel() {
    if (!currentNovelId) {
      setExportStatus("Select a novel before exporting.");
      return;
    }

    setExportStatus(null);
    setExportError(null);

    try {
      const exported = await exportNovel(currentNovelId);
      const blob = new Blob([JSON.stringify(exported, null, 2)], {
        type: "application/json",
      });
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = `${exported.title || currentNovelName || "novel"}-export.json`;
      document.body.appendChild(link);
      link.click();
      link.remove();
      URL.revokeObjectURL(url);
      setExportStatus("Export ready");
    } catch (error) {
      setExportError(
        error instanceof Error ? `Export unavailable: ${error.message}` : "Export unavailable.",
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
      setExportStatus("Diagnostics export ready");
    } catch (error) {
      setExportError(
        error instanceof Error
          ? `Diagnostics export unavailable: ${error.message}`
          : "Diagnostics export unavailable.",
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
          ? `Provider health failed: ${error.message}`
          : "Provider health failed.",
      );
    }
  }

  async function handleRealProviderCheck() {
    try {
      setActionError(null);
      const health = await checkProviderHealth();
      setHealthStatus(health.status);
      setRealProviderCheckMessage(
        health.status === "ok" ? "Real provider check passed" : "Real provider check failed",
      );
    } catch (error) {
      setActionError(
        error instanceof Error
          ? `Real provider check failed: ${error.message}`
          : "Real provider check failed.",
      );
    }
  }

  async function handleSaveProviderSettings() {
    try {
      setActionError(null);
      const saved = await saveProviderSettings({
        provider_kind: providerKind,
        base_url: baseUrl.trim() ? baseUrl.trim() : null,
        model,
        api_key_env: apiKeyEnv.trim() ? apiKeyEnv.trim() : null,
        allow_local_base_url: allowLocalBaseUrl,
      });
      setSettings(saved);
    } catch (error) {
      setActionError(
        error instanceof Error
          ? `Provider save failed: ${error.message}`
          : "Provider save failed.",
      );
    }
  }

  async function handleProviderRecovery() {
    try {
      setActionError(null);
      const recovery = await recoverProviderConfig();
      setRecoveryMessage(recovery.message);
    } catch (error) {
      setActionError(
        error instanceof Error
          ? `Provider recovery failed: ${error.message}`
          : "Provider recovery failed.",
      );
    }
  }

  async function handleBackupRecovery() {
    try {
      setActionError(null);
      const recovery = await recoverBackupRestore();
      setBackupRecoveryMessage(recovery.message);
    } catch (error) {
      setActionError(
        error instanceof Error
          ? `Backup recovery failed: ${error.message}`
          : "Backup recovery failed.",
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

      <section className="grid gap-4 lg:grid-cols-3">
        <article className="workbench-panel min-h-52 rounded-lg p-5">
          <div className="flex h-11 w-11 items-center justify-center rounded-md border border-border bg-surface-raised">
            <Radio aria-hidden="true" className="h-5 w-5 text-pass" />
          </div>
          <h2 className="mt-5 text-lg font-semibold">Provider status</h2>
          <p className="mt-3 text-sm leading-6 text-muted-foreground">{providerText}</p>
          <span className="mt-5 inline-flex rounded-full border border-pass/30 bg-pass/10 px-3 py-1 text-xs font-semibold text-pass">
            {providerBadge}
          </span>
        </article>

        <article className="workbench-panel min-h-52 rounded-lg p-5">
          <div className="flex h-11 w-11 items-center justify-center rounded-md border border-border bg-surface-raised">
            <KeyRound aria-hidden="true" className="h-5 w-5 text-accent" />
          </div>
          <h2 className="mt-5 text-lg font-semibold">API key</h2>
          <p className="mt-3 text-sm leading-6 text-muted-foreground">{credentialText}</p>
          <span className="mt-5 inline-flex rounded-full border border-border bg-surface-raised px-3 py-1 text-xs font-semibold text-muted-foreground">
            {credentialBadge}
          </span>
        </article>

        <article className="workbench-panel min-h-52 rounded-lg p-5">
          <div className="flex h-11 w-11 items-center justify-center rounded-md border border-border bg-surface-raised">
            <SlidersHorizontal aria-hidden="true" className="h-5 w-5 text-risk" />
          </div>
          <h2 className="mt-5 text-lg font-semibold">Automation mode</h2>
          <p className="mt-3 text-sm leading-6 text-muted-foreground">
            Guarded drafting requires review acceptance before downstream scenes unlock.
          </p>
          <div className="mt-5 flex min-h-11 items-center justify-between rounded-md border border-border bg-surface-raised px-3">
            <span className="text-sm font-semibold">Guarded</span>
            <span className="h-5 w-9 rounded-full bg-accent p-0.5">
              <span className="block h-4 w-4 translate-x-4 rounded-full bg-accent-foreground" />
            </span>
          </div>
        </article>
      </section>

      <section className="workbench-panel rounded-lg p-5 sm:p-6" aria-labelledby="diagnostics-title">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <Activity aria-hidden="true" className="h-4 w-4" />
          Runtime telemetry
        </div>
        <h2 id="diagnostics-title" className="mt-2 text-xl font-semibold">
          Diagnostics
        </h2>
        {diagnosticsError ? (
          <p className="mt-3 text-sm font-semibold text-blocker">{diagnosticsError}</p>
        ) : (
          <div className="mt-5 grid gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-6">
            {[
              {
                label: "LLM calls",
                value: diagnostics ? `${diagnostics.total_llm_calls} calls` : "Loading",
              },
              {
                label: "Token usage",
                value: diagnostics ? `${diagnostics.total_tokens} tokens` : "Loading",
              },
              {
                label: "Latency",
                value: diagnostics ? `${diagnostics.average_latency_ms} ms avg` : "Loading",
              },
              {
                label: "Errors",
                value: diagnostics ? `${diagnostics.error_count} errors` : "Loading",
              },
              {
                label: "Blocker rate",
                value: diagnostics ? `${diagnostics.blocker_rate_percent}% blocked` : "Loading",
              },
              {
                label: "Human rate",
                value: diagnostics
                  ? `${diagnostics.human_intervention_rate_percent}% human`
                  : "Loading",
              },
              {
                label: "Trace IDs",
                value: diagnostics ? `${diagnostics.trace_id_count ?? 0} traces` : "Loading",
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
                Latency buckets
              </p>
              <p className="mt-2 text-sm leading-6">
                {(diagnostics.latency_buckets ?? [])
                  .map((bucket) => `${bucket.bucket}: ${bucket.call_count}`)
                  .join(", ") || "No latency samples"}
              </p>
            </div>
            <div className="rounded-md border border-border bg-surface-raised p-4">
              <p className="text-xs font-medium uppercase text-muted-foreground">
                Failure classes
              </p>
              <p className="mt-2 text-sm leading-6">
                {(diagnostics.failure_classes ?? [])
                  .map((failure) => `${failure.error_kind}: ${failure.call_count}`)
                  .join(", ") || "No failures"}
              </p>
            </div>
            <div className="rounded-md border border-border bg-surface-raised p-4">
              <p className="text-xs font-medium uppercase text-muted-foreground">
                Cost by Agent
              </p>
              <p className="mt-2 text-sm leading-6">
                {(diagnostics.cost_by_agent ?? [])
                  .map((cost) => `${cost.scope}: ${cost.total_tokens} tokens`)
                  .join(", ") || "No Agent cost"}
              </p>
            </div>
            <div className="rounded-md border border-border bg-surface-raised p-4 lg:col-span-3">
              <p className="text-xs font-medium uppercase text-muted-foreground">
                Cost by novel
              </p>
              <p className="mt-2 text-sm leading-6">
                {(diagnostics.cost_by_novel ?? [])
                  .map((cost) => `${cost.scope}: ${cost.total_tokens} tokens`)
                  .join(", ") || "No novel cost"}
              </p>
            </div>
          </div>
        ) : null}
      </section>

      <section className="workbench-panel rounded-lg p-5 sm:p-6" aria-labelledby="operations-title">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <History aria-hidden="true" className="h-4 w-4" />
          Operation log
        </div>
        <h2 id="operations-title" className="mt-2 text-xl font-semibold">
          {t("settings.operationHistory")}
        </h2>
        {operationsError ? (
          <p className="mt-3 text-sm font-semibold text-blocker">{operationsError}</p>
        ) : operations.length === 0 ? (
          <p className="mt-3 text-sm leading-6 text-muted-foreground">
            No operations have been recorded yet.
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
              Data export
            </div>
            <h2 id="export-title" className="mt-2 text-xl font-semibold">
              {t("settings.novelArchive")}
            </h2>
          </div>
          <button
            type="button"
            disabled={!currentNovelId}
            onClick={handleExportNovel}
            className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold disabled:cursor-not-allowed disabled:opacity-50"
          >
            {t("settings.exportNovel")}
          </button>
          <button
            type="button"
            onClick={handleExportDiagnostics}
            className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold"
          >
            {t("settings.exportDiagnostics")}
          </button>
        </div>
        {exportStatus ? (
          <p className="mt-3 text-sm font-semibold text-pass">{exportStatus}</p>
        ) : null}
        {!currentNovelId ? (
          <p className="mt-3 text-sm leading-6 text-muted-foreground">
            Select a novel before exporting.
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
            <p className="text-sm font-medium text-muted-foreground">Backup storage</p>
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
          Backup restore checks preserve the current database until the backup manifest and SQLite
          copy pass validation.
        </p>
        {backupRecoveryMessage ? (
          <p className="mt-3 text-sm font-semibold text-risk">{backupRecoveryMessage}</p>
        ) : null}
      </section>

      <section className="workbench-panel rounded-lg p-5 sm:p-6" aria-labelledby="provider-config-title">
        <div className="flex flex-col gap-2 sm:flex-row sm:items-start sm:justify-between">
          <div>
            <p className="text-sm font-medium text-muted-foreground">{t("settings.providerSetup")}</p>
            <h2 id="provider-config-title" className="mt-2 text-xl font-semibold">
              Model routing default
            </h2>
          </div>
          {healthStatus ? (
            <span className="rounded-full border border-pass/30 bg-pass/10 px-3 py-1 text-xs font-semibold text-pass">
              Health: {healthStatus}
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
            className="focus-ring inline-flex h-10 items-center justify-center rounded-md bg-accent px-3 text-sm font-semibold text-accent-foreground"
          >
            {t("settings.saveProvider")}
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
