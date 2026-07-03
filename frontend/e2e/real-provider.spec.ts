import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";

import { expect, type TestInfo, test } from "@playwright/test";

type ReadModel = {
  scenes?: Array<{ draft?: string | null }>;
  chapter_draft?: { chapter_text?: string | null };
  chapter_length?: {
    target_chars: number;
    min_acceptable_chars: number;
    actual_chars: number;
    needs_continuation: boolean;
    continuation_rounds_used: number;
    remaining_rounds: number;
  };
};

type TrendSample = {
  step: string;
  durationMs: number;
  ok: boolean;
};

async function recordTrendStep<T>(
  samples: TrendSample[],
  step: string,
  action: () => Promise<T>,
): Promise<T> {
  const startedAt = Date.now();
  let ok = false;
  try {
    const result = await action();
    ok = true;
    return result;
  } finally {
    samples.push({
      step,
      durationMs: Date.now() - startedAt,
      ok,
    });
  }
}

async function persistTrend(testInfo: TestInfo, trend: unknown) {
  const body = JSON.stringify(trend, null, 2);
  await testInfo.attach("real-provider-long-flow-trend.json", {
    body,
    contentType: "application/json",
  });

  const trendDir = process.env.NOVELFORGE_REAL_PROVIDER_TREND_DIR;
  if (!trendDir) {
    return;
  }

  await mkdir(trendDir, { recursive: true });
  await writeFile(join(trendDir, "real-provider-long-flow-trend.json"), `${body}\n`, "utf8");
}

test.skip(
  process.env.NOVELFORGE_REAL_PROVIDER_E2E !== "1",
  "real provider e2e is opt-in",
);

test("runs a real provider end-to-end workflow", async ({ page }, testInfo: TestInfo) => {
  const samples: TrendSample[] = [];
  const flowStartedAt = Date.now();
  await page.goto("/");
  const englishToggle = page.getByRole("button", { name: "English" });
  if (await englishToggle.isVisible()) {
    await englishToggle.click();
  }
  const providerKind = process.env.NOVELFORGE_REAL_PROVIDER_KIND ?? "openai_compatible";
  await recordTrendStep(samples, "create_novel", async () => {
    await page.getByRole("button", { name: "New novel" }).click();
    await page.getByLabel("Title").fill("Real Provider Ash Crown");
    await page.getByLabel("Target reader").fill("Progression readers");
    await page
      .getByLabel("Long-term promise")
      .fill("A fallen heir rebuilds a flame empire.");
    await page.getByRole("button", { name: "Create" }).click();
    await expect(page.getByText("Real Provider Ash Crown", { exact: true })).toBeVisible();
  });
  const novelsResponse = await recordTrendStep(samples, "load_created_novel", async () =>
    page.request.get("/api/novels", {
      headers: { "x-novelforge-session": "local-dev-token" },
    }),
  );
  expect(novelsResponse.ok()).toBeTruthy();
  const novels = (await novelsResponse.json()) as {
    novels: Array<{ novel_id: string; title: string }>;
  };
  const novel = novels.novels.find((item) => item.title === "Real Provider Ash Crown");
  expect(novel).toBeTruthy();

  await recordTrendStep(samples, "save_provider_settings", async () => {
    await page.getByRole("button", { name: "Settings" }).click();
    await page.getByRole("textbox", { name: "Provider kind" }).fill(providerKind);
    await page
      .getByRole("textbox", { name: "Base URL" })
      .fill(process.env.NOVELFORGE_REAL_PROVIDER_BASE_URL ?? "");
    await page
      .getByRole("textbox", { name: "Model" })
      .fill(process.env.NOVELFORGE_REAL_PROVIDER_MODEL ?? "");
    await page
      .getByRole("textbox", { name: "API key env" })
      .fill("NOVELFORGE_REAL_PROVIDER_API_KEY");
    const saveProvider = page.waitForResponse(
      (response) =>
        response.url().includes("/api/settings/provider") &&
        response.request().method() === "PUT",
    );
    await page.getByRole("button", { name: "Save provider" }).click();
    await saveProvider;
    await expect(page.getByText("Provider settings saved.")).toBeVisible();
  });
  await recordTrendStep(samples, "provider_health_check", async () => {
    await page.getByRole("button", { name: "Run real provider check" }).click();
    await expect(page.getByText(/real provider check failed/i)).toHaveCount(0);
    await expect(page.getByText(/Health: configured/i)).toBeVisible({
      timeout: 60_000,
    });
  });

  const providerWriteResponse = await recordTrendStep(samples, "write_chapter", async () =>
    page.request.post("/api/jobs/write-chapter", {
      headers: {
        "x-novelforge-session": "local-dev-token",
      },
    }),
  );
  expect(providerWriteResponse.ok()).toBeTruthy();
  const providerWriteJob = await providerWriteResponse.json();
  expect(providerWriteJob.accepted_scene_count + providerWriteJob.blocked_scene_count).toBe(3);

  const readModelResponse = await recordTrendStep(samples, "load_read_model", async () =>
    page.request.get("/api/read-model/current", {
      headers: { "x-novelforge-session": "local-dev-token" },
    }),
  );
  expect(readModelResponse.ok()).toBeTruthy();
  const readModel = (await readModelResponse.json()) as ReadModel;
  expect(readModel.chapter_length?.target_chars).toBeGreaterThanOrEqual(7000);
  expect(readModel.chapter_length?.target_chars).toBeLessThanOrEqual(10000);
  expect(readModel.chapter_length?.actual_chars).toBeGreaterThan(0);
  expect(readModel.chapter_draft?.chapter_text?.length ?? 0).toBeGreaterThan(0);
  expect(
    readModel.scenes?.filter((scene) => (scene.draft ?? "").trim()).length,
  ).toBeGreaterThanOrEqual(3);
  expect(readModel.chapter_length?.remaining_rounds ?? 0).toBeLessThanOrEqual(2);
  if (readModel.chapter_length?.needs_continuation) {
    expect(readModel.chapter_length.actual_chars).toBeLessThan(
      readModel.chapter_length.min_acceptable_chars,
    );
  } else {
    expect(readModel.chapter_length?.actual_chars).toBeGreaterThanOrEqual(
      readModel.chapter_length?.min_acceptable_chars ?? 0,
    );
  }

  await recordTrendStep(samples, "open_review", async () => {
    await page.getByRole("button", { name: "Review" }).click();
    await expect(page.getByText(/Final verdict:/)).toBeVisible();
  });

  await recordTrendStep(samples, "submit_repair", async () => {
    await page.getByRole("button", { name: "Repair in editor" }).click();
    await page
      .getByLabel("Scene draft")
      .fill("Lin Chen treats the hidden ember clue as suspicion and revises the scene.");
    await page.getByRole("button", { name: "Submit chapter" }).click();
    await expect(page.getByText("Event stream connected")).toBeVisible({
      timeout: 60_000,
    });
  });

  const download = await recordTrendStep(samples, "export_novel", async () => {
    await page.getByRole("button", { name: "Settings" }).click();
    const downloadPromise = page.waitForEvent("download");
    await page.getByRole("button", { name: "Export novel" }).click();
    return downloadPromise;
  });
  expect(download.suggestedFilename()).toContain("Real Provider Ash Crown");

  await persistTrend(testInfo, {
    provider_kind: providerKind,
    model: process.env.NOVELFORGE_REAL_PROVIDER_MODEL ?? "",
    totalDurationMs: Date.now() - flowStartedAt,
    samples,
    acceptedSceneCount: providerWriteJob.accepted_scene_count,
    blockedSceneCount: providerWriteJob.blocked_scene_count,
    chapterLength: readModel.chapter_length,
    chapterTextLength: readModel.chapter_draft?.chapter_text?.length ?? 0,
    completedAt: new Date().toISOString(),
  });
});
