import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { Settings } from "./Settings";

describe("Settings", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    useSessionStore.setState({
      currentNovelId: null,
      currentNovelName: "Ember Ascendant",
    });
  });

  it("shows credential state unavailable when settings cannot be fetched", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: false,
        status: 503,
        statusText: "Service Unavailable",
        text: () => Promise.resolve("settings unavailable"),
      }),
    );

    render(<Settings />);

    expect((await screen.findByRole("alert")).textContent).toContain("Settings unavailable");
    expect(screen.getByText("Credential state unavailable")).toBeTruthy();
    expect(screen.queryByText("No API key is configured for this provider.")).toBeNull();
  });

  it("retries loading settings after the backend is unavailable", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce({
        ok: false,
        status: 503,
        statusText: "Service Unavailable",
        text: () => Promise.resolve("settings unavailable"),
      })
      .mockResolvedValue({
        ok: true,
        json: () =>
          Promise.resolve({
            provider_kind: "mock",
            base_url: null,
            model: "mock-three-scenes",
            api_key_configured: false,
            allow_local_base_url: false,
          }),
      });
    vi.stubGlobal("fetch", fetchMock);

    render(<Settings />);

    expect(await screen.findByRole("button", { name: "Retry" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));

    expect(await screen.findByText("Provider setup")).toBeTruthy();
  });

  it("shows provider setup and operation history", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockImplementation((url: string) => {
        if (url === "/api/diagnostics") {
          return Promise.resolve({
            ok: true,
            json: () =>
              Promise.resolve({
                total_llm_calls: 0,
                total_tokens: 0,
                average_latency_ms: 0,
                error_count: 0,
                blocked_call_count: 0,
                human_intervention_count: 0,
                blocker_rate_percent: 0,
                human_intervention_rate_percent: 0,
                trace_id_count: 0,
                latency_buckets: [],
                failure_classes: [],
                cost_by_novel: [],
                cost_by_agent: [],
              }),
          });
        }

        if (url === "/api/operations") {
          return Promise.resolve({
            ok: true,
            json: () => Promise.resolve({ operations: [] }),
          });
        }

        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              provider_kind: "mock",
              base_url: null,
              model: "mock-three-scenes",
              api_key_configured: false,
              allow_local_base_url: false,
            }),
        });
      }),
    );

    render(<Settings />);

    expect(await screen.findByText("Provider setup")).toBeTruthy();
    expect(await screen.findByText("Operation history")).toBeTruthy();
    expect(screen.getByText("Select a novel before exporting.")).toBeTruthy();
    expect(screen.getByText("Backup and restore")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Run real provider check" })).toBeTruthy();
  });

  it("preserves the configured API key env when saving provider settings", async () => {
    const fetchMock = vi.fn().mockImplementation((url: string, init?: RequestInit) => {
      if (url === "/api/diagnostics") {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              total_llm_calls: 0,
              total_tokens: 0,
              average_latency_ms: 0,
              error_count: 0,
              blocked_call_count: 0,
              human_intervention_count: 0,
              blocker_rate_percent: 0,
              human_intervention_rate_percent: 0,
              trace_id_count: 0,
              latency_buckets: [],
              failure_classes: [],
              cost_by_novel: [],
              cost_by_agent: [],
            }),
        });
      }

      if (url === "/api/operations") {
        return Promise.resolve({
          ok: true,
          json: () => Promise.resolve({ operations: [] }),
        });
      }

      if (url === "/api/settings/provider") {
        expect(JSON.parse(String(init?.body))).toMatchObject({
          api_key_env: "NOVELFORGE_REAL_PROVIDER_API_KEY",
        });

        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              provider_kind: "openai_compatible",
              base_url: "https://api.example.test/v1",
              model: "writer-v2",
              api_key_env: "NOVELFORGE_REAL_PROVIDER_API_KEY",
              api_key_configured: true,
              allow_local_base_url: false,
            }),
        });
      }

      return Promise.resolve({
        ok: true,
        json: () =>
          Promise.resolve({
            provider_kind: "openai_compatible",
            base_url: "https://api.example.test/v1",
            model: "writer-v1",
            api_key_env: "NOVELFORGE_REAL_PROVIDER_API_KEY",
            api_key_configured: true,
            allow_local_base_url: false,
          }),
      });
    });
    vi.stubGlobal("fetch", fetchMock);

    render(<Settings />);

    const model = await screen.findByDisplayValue("writer-v1");
    fireEvent.change(model, { target: { value: "writer-v2" } });
    fireEvent.click(screen.getByRole("button", { name: "Save provider" }));

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        "/api/settings/provider",
        expect.objectContaining({ method: "PUT" }),
      );
    });
  });

  it("shows action errors when provider save fails", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockImplementation((url: string) => {
        if (url === "/api/diagnostics") {
          return Promise.resolve({
            ok: true,
            json: () =>
              Promise.resolve({
                total_llm_calls: 0,
                total_tokens: 0,
                average_latency_ms: 0,
                error_count: 0,
                blocked_call_count: 0,
                human_intervention_count: 0,
                blocker_rate_percent: 0,
                human_intervention_rate_percent: 0,
                trace_id_count: 0,
                latency_buckets: [],
                failure_classes: [],
                cost_by_novel: [],
                cost_by_agent: [],
              }),
          });
        }

        if (url === "/api/operations") {
          return Promise.resolve({
            ok: true,
            json: () => Promise.resolve({ operations: [] }),
          });
        }

        if (url === "/api/settings/provider") {
          return Promise.resolve({
            ok: false,
            status: 400,
            statusText: "Bad Request",
            text: () => Promise.resolve("invalid_provider_settings"),
          });
        }

        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              provider_kind: "openai_compatible",
              base_url: "http://127.0.0.1:11434/v1",
              model: "writer",
              api_key_env: "NOVELFORGE_REAL_PROVIDER_API_KEY",
              api_key_configured: true,
              allow_local_base_url: false,
            }),
        });
      }),
    );

    render(<Settings />);

    fireEvent.click(await screen.findByRole("button", { name: "Save provider" }));

    expect((await screen.findByRole("alert")).textContent).toContain("Provider save failed");
  });

  it("shows provider model and can run a health check", async () => {
    const createObjectURL = vi.fn().mockReturnValue("blob:novelforge-export");
    const revokeObjectURL = vi.fn();
    const anchorClick = vi
      .spyOn(HTMLAnchorElement.prototype, "click")
      .mockImplementation(() => {});
    vi.stubGlobal("URL", {
      ...URL,
      createObjectURL,
      revokeObjectURL,
    });
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    const fetchMock = vi.fn().mockImplementation((url: string) => {
      if (url === "/api/settings/provider/health") {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              status: "ok",
              provider_kind: "openai_compatible",
              model: "nf-test-model",
            }),
        });
      }

      if (url === "/api/recovery/provider-config") {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              action: "provider-config",
              status: "needs_user_action",
              message:
                "Set environment variable NOVELFORGE_TEST_KEY and retry provider health check.",
            }),
        });
      }

      if (url === "/api/recovery/backup-restore") {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              action: "backup-restore",
              status: "ready",
              message: "Latest restore completed; corrupted backups are rejected before overwrite.",
            }),
        });
      }

      if (url === "/api/diagnostics") {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              total_llm_calls: 2,
              total_tokens: 40,
              average_latency_ms: 200,
              error_count: 1,
              blocked_call_count: 1,
              human_intervention_count: 1,
              blocker_rate_percent: 25,
              human_intervention_rate_percent: 25,
              trace_id_count: 2,
              latency_buckets: [{ bucket: "lt_1s", call_count: 2 }],
              failure_classes: [{ error_kind: "timeout", call_count: 1 }],
              cost_by_novel: [
                {
                  scope: "00000000-0000-0000-0000-000000000201",
                  total_calls: 2,
                  total_tokens: 40,
                },
              ],
              cost_by_agent: [
                { scope: "writer", total_calls: 1, total_tokens: 30 },
                { scope: "reviewer", total_calls: 1, total_tokens: 10 },
              ],
            }),
        });
      }

      if (url === "/api/operations") {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              operations: [
                {
                  operation_kind: "backup",
                  status: "ok",
                  message: "backup created",
                  created_at: "123",
                },
              ],
          }),
        });
      }

      if (url === "/api/diagnostics/export") {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              trace_id: "trace-1",
              settings: {
                provider_kind: "openai_compatible",
                base_url: "https://api.example.com/v1",
                model: "nf-test-model",
                api_key_env: "NOVELFORGE_REAL_PROVIDER_API_KEY",
                api_key_configured: true,
                allow_local_base_url: false,
              },
              diagnostics: {},
              recent_operations: [],
              job_summary: { total_jobs: 1 },
              migration_version: 0,
            }),
        });
      }

      if (url === "/api/novels/00000000-0000-0000-0000-000000000201/export") {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              novel_id: "00000000-0000-0000-0000-000000000201",
              title: "Ash Crown",
              chapters: [],
              audit_records: [],
              plotlines: [],
            }),
        });
      }

      return Promise.resolve({
        ok: true,
        json: () =>
          Promise.resolve({
            provider_kind: "openai_compatible",
            base_url: "https://api.example.com/v1",
            model: "nf-test-model",
            api_key_configured: true,
            allow_local_base_url: false,
          }),
      });
    });
    vi.stubGlobal("fetch", fetchMock);

    render(<Settings />);

    expect(await screen.findByDisplayValue("nf-test-model")).toBeTruthy();
    expect(await screen.findByText("2 calls")).toBeTruthy();
    expect(screen.getByText("40 tokens")).toBeTruthy();
    expect(screen.getByText("200 ms avg")).toBeTruthy();
    expect(screen.getByText("1 errors")).toBeTruthy();
    expect(screen.getByText("25% blocked")).toBeTruthy();
    expect(screen.getByText("25% human")).toBeTruthy();
    expect(screen.getByText("2 traces")).toBeTruthy();
    expect(screen.getByText("lt_1s: 2")).toBeTruthy();
    expect(screen.getByText("timeout: 1")).toBeTruthy();
    expect(screen.getByText("writer: 30 tokens, reviewer: 10 tokens")).toBeTruthy();
    expect(
      screen.getByText("00000000-0000-0000-0000-000000000201: 40 tokens"),
    ).toBeTruthy();
    expect(screen.getByText("Operation history")).toBeTruthy();
    expect(screen.getByText("backup")).toBeTruthy();
    expect(screen.getByText("backup created")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Check provider" }));

    expect(await screen.findByText("Health: ok")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Check recovery" }));

    expect(
      await screen.findByText(
        "Set environment variable NOVELFORGE_TEST_KEY and retry provider health check.",
      ),
    ).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Export novel" }));

    await waitFor(() => {
      expect(createObjectURL).toHaveBeenCalled();
    });
    expect(anchorClick).toHaveBeenCalled();
    expect(revokeObjectURL).toHaveBeenCalledWith("blob:novelforge-export");

    fireEvent.click(screen.getByRole("button", { name: "Export diagnostics" }));

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        "/api/diagnostics/export",
        expect.objectContaining({ headers: expect.any(Object) }),
      );
    });

    fireEvent.click(screen.getByRole("button", { name: "Check backup recovery" }));

    expect(
      await screen.findByText(
        "Latest restore completed; corrupted backups are rejected before overwrite.",
      ),
    ).toBeTruthy();
  });

  it("shows export errors without hiding recovery controls", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    vi.stubGlobal(
      "fetch",
      vi.fn().mockImplementation((url: string) => {
        if (url === "/api/diagnostics") {
          return Promise.resolve({
            ok: true,
            json: () =>
              Promise.resolve({
                total_llm_calls: 0,
                total_tokens: 0,
                average_latency_ms: 0,
                error_count: 0,
                blocked_call_count: 0,
                human_intervention_count: 0,
                blocker_rate_percent: 0,
                human_intervention_rate_percent: 0,
                trace_id_count: 0,
                latency_buckets: [],
                failure_classes: [],
                cost_by_novel: [],
                cost_by_agent: [],
              }),
          });
        }

        if (url === "/api/operations") {
          return Promise.resolve({
            ok: true,
            json: () => Promise.resolve({ operations: [] }),
          });
        }

        if (url === "/api/novels/00000000-0000-0000-0000-000000000201/export") {
          return Promise.resolve({
            ok: false,
            status: 500,
            statusText: "Internal Server Error",
            text: () => Promise.resolve("export failed"),
          });
        }

        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              provider_kind: "mock",
              base_url: null,
              model: "mock-three-scenes",
              api_key_configured: false,
              allow_local_base_url: false,
            }),
        });
      }),
    );

    render(<Settings />);

    fireEvent.click(await screen.findByRole("button", { name: "Export novel" }));

    expect((await screen.findByRole("alert")).textContent).toContain("Export unavailable");
    expect(screen.getByText("Backup and restore")).toBeTruthy();
  });
});
