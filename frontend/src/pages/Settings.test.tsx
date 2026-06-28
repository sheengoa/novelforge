import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useSessionStore } from "../stores/sessionStore";
import { Settings } from "./Settings";

const englishUiCopy = [
  "Provider status",
  "API key",
  "Automation mode",
  "Runtime telemetry",
  "Diagnostics",
  "Operation log",
  "Data export",
  "Backup storage",
  "No operations have been recorded yet.",
];

function expectNoEnglishSettingsCopy() {
  for (const copy of englishUiCopy) {
    expect(screen.queryByText(copy)).toBeNull();
  }
}

describe("Settings", () => {
  beforeEach(() => {
    useSessionStore.setState({ language: "zh" });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    useSessionStore.setState({
      currentNovelId: null,
      currentNovelName: "Ember Ascendant",
      language: "zh",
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

    expect((await screen.findByRole("alert")).textContent).toContain("设置不可用");
    expect(screen.getByText("凭据状态不可用")).toBeTruthy();
    expect(screen.queryByText("此 Provider 未配置 API 密钥。")).toBeNull();
    expectNoEnglishSettingsCopy();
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

    expect(await screen.findByRole("button", { name: "重试" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "重试" }));

    expect(await screen.findByText("Provider 设置")).toBeTruthy();
    expectNoEnglishSettingsCopy();
  });

  it("shows localized provider setup and empty operation history by default", async () => {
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

    expect(await screen.findByText("Provider 设置")).toBeTruthy();
    expect(await screen.findByText("操作历史")).toBeTruthy();
    expect(screen.getByText("Provider 状态")).toBeTruthy();
    expect(screen.getByText("API 密钥")).toBeTruthy();
    expect(screen.getByText("自动化模式")).toBeTruthy();
    expect(screen.getByText("运行时遥测")).toBeTruthy();
    expect(screen.getByText("诊断")).toBeTruthy();
    expect(screen.getByText("操作日志")).toBeTruthy();
    expect(screen.getByText("数据导出")).toBeTruthy();
    expect(screen.getByText("备份存储")).toBeTruthy();
    expect(screen.getByText("尚未记录操作。")).toBeTruthy();
    expect(screen.getByText("导出前请选择小说。")).toBeTruthy();
    expect(screen.getByText("备份与恢复")).toBeTruthy();
    expect(screen.getByRole("button", { name: "运行真实 Provider 检查" })).toBeTruthy();
    expectNoEnglishSettingsCopy();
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
    fireEvent.click(screen.getByRole("button", { name: "保存 Provider" }));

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

    fireEvent.click(await screen.findByRole("button", { name: "保存 Provider" }));

    expect((await screen.findByRole("alert")).textContent).toContain("Provider 保存失败");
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
    expect(await screen.findByText("2 次调用")).toBeTruthy();
    expect(screen.getByText("40 个 Token")).toBeTruthy();
    expect(screen.getByText("平均 200 ms")).toBeTruthy();
    expect(screen.getByText("1 个错误")).toBeTruthy();
    expect(screen.getByText("25% 已阻断")).toBeTruthy();
    expect(screen.getByText("25% 人工")).toBeTruthy();
    expect(screen.getByText("2 条 trace")).toBeTruthy();
    expect(screen.getByText("lt_1s: 2")).toBeTruthy();
    expect(screen.getByText("timeout: 1")).toBeTruthy();
    expect(screen.getByText("writer: 30 个 Token, reviewer: 10 个 Token")).toBeTruthy();
    expect(
      screen.getByText("00000000-0000-0000-0000-000000000201: 40 个 Token"),
    ).toBeTruthy();
    expect(screen.getByText("操作历史")).toBeTruthy();
    expect(screen.getByText("backup")).toBeTruthy();
    expect(screen.getByText("backup created")).toBeTruthy();
    expectNoEnglishSettingsCopy();

    fireEvent.click(screen.getByRole("button", { name: "检查 Provider" }));

    expect(await screen.findByText("健康状态：正常")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "检查恢复" }));

    expect(await screen.findByText("Provider 恢复需要人工处理。")).toBeTruthy();
    expect(
      screen.queryByText(
        "Set environment variable NOVELFORGE_TEST_KEY and retry provider health check.",
      ),
    ).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "导出小说" }));

    await waitFor(() => {
      expect(createObjectURL).toHaveBeenCalled();
    });
    expect(anchorClick).toHaveBeenCalled();
    expect(revokeObjectURL).toHaveBeenCalledWith("blob:novelforge-export");

    fireEvent.click(screen.getByRole("button", { name: "导出诊断" }));

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        "/api/diagnostics/export",
        expect.objectContaining({ headers: expect.any(Object) }),
      );
    });

    fireEvent.click(screen.getByRole("button", { name: "检查备份恢复" }));

    expect(await screen.findByText("备份恢复检查已通过。")).toBeTruthy();
    expect(
      screen.queryByText(
        "Latest restore completed; corrupted backups are rejected before overwrite.",
      ),
    ).toBeNull();
  });

  it("does not reload provider form data when the language changes", async () => {
    const fetchMock = vi.fn().mockImplementation((url: string) => {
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
            provider_kind: "openai_compatible",
            base_url: "https://api.example.com/v1",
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
    fireEvent.change(model, { target: { value: "unsaved-model" } });

    await act(async () => {
      useSessionStore.getState().setLanguage("en");
      await Promise.resolve();
    });

    expect(screen.getByText("Settings")).toBeTruthy();
    expect(fetchMock).toHaveBeenCalledTimes(3);
    expect(screen.getByDisplayValue("unsaved-model")).toBeTruthy();
  });

  it("ignores diagnostics errors from abandoned loads", async () => {
    let rejectAbandonedDiagnostics: (error: Error) => void = () => {};
    const abandonedDiagnostics = new Promise<never>((_resolve, reject) => {
      rejectAbandonedDiagnostics = reject;
    });
    let settingsCalls = 0;
    let diagnosticsCalls = 0;

    const fetchMock = vi.fn().mockImplementation((url: string) => {
      if (url === "/api/diagnostics") {
        diagnosticsCalls += 1;

        if (diagnosticsCalls === 1) {
          return abandonedDiagnostics;
        }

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

      settingsCalls += 1;

      if (settingsCalls === 1) {
        return Promise.resolve({
          ok: false,
          status: 503,
          statusText: "Service Unavailable",
          text: () => Promise.resolve("settings unavailable"),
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
    });
    vi.stubGlobal("fetch", fetchMock);

    render(<Settings />);

    fireEvent.click(await screen.findByRole("button", { name: "重试" }));
    expect(await screen.findByText("Provider 设置")).toBeTruthy();

    await act(async () => {
      rejectAbandonedDiagnostics(new Error("abandoned diagnostics"));
      await Promise.resolve();
    });

    expect(screen.queryByText(/abandoned diagnostics/)).toBeNull();
    expect(screen.queryByText(/诊断不可用/)).toBeNull();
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

    fireEvent.click(await screen.findByRole("button", { name: "导出小说" }));

    expect((await screen.findByRole("alert")).textContent).toContain("导出不可用");
    expect(screen.getByText("备份与恢复")).toBeTruthy();
  });
});
