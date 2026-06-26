import { useEffect, useState } from "react";
import { KeyRound, Radio, Settings2, SlidersHorizontal } from "lucide-react";

import { getSettings, type SettingsResponse } from "../api/client";
import { TaskStatusBar } from "../components/TaskStatusBar";

export function Settings() {
  const [settings, setSettings] = useState<SettingsResponse | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;

    async function loadSettings() {
      setIsLoading(true);
      setError(null);

      try {
        const response = await getSettings();

        if (active) {
          setSettings(response);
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
  }, []);

  const providerKind = settings?.provider_kind ?? "unknown";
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

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <TaskStatusBar />

      <section className="border-b border-border pb-6">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <Settings2 aria-hidden="true" className="h-4 w-4" />
          Workbench controls
        </div>
        <h1 className="mt-2 text-3xl font-semibold leading-tight sm:text-4xl">Settings</h1>
        <p className="mt-3 max-w-2xl text-base leading-7 text-muted-foreground">
          Provider health and automation gates stay visible without exposing secret material.
        </p>
      </section>

      {error ? (
        <div
          role="alert"
          className="rounded-md border border-blocker/30 bg-blocker/10 p-4 text-sm font-semibold text-blocker"
        >
          {error}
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
    </div>
  );
}
