import { expect, test } from "@playwright/test";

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

test.skip(
  process.env.NOVELFORGE_REAL_PROVIDER_E2E !== "1",
  "real provider e2e is opt-in",
);

test("runs a real provider end-to-end workflow", async ({ page }) => {
  await page.goto("/");
  const englishToggle = page.getByRole("button", { name: "English" });
  if (await englishToggle.isVisible()) {
    await englishToggle.click();
  }
  await page.getByRole("button", { name: "New novel" }).click();
  await page.getByLabel("Title").fill("Real Provider Ash Crown");
  await page.getByLabel("Target reader").fill("Progression readers");
  await page
    .getByLabel("Long-term promise")
    .fill("A fallen heir rebuilds a flame empire.");
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByText("Real Provider Ash Crown", { exact: true })).toBeVisible();
  const providerKind = process.env.NOVELFORGE_REAL_PROVIDER_KIND ?? "openai_compatible";
  const novelsResponse = await page.request.get("/api/novels", {
    headers: { "x-novelforge-session": "local-dev-token" },
  });
  expect(novelsResponse.ok()).toBeTruthy();
  const novels = (await novelsResponse.json()) as {
    novels: Array<{ novel_id: string; title: string }>;
  };
  const novel = novels.novels.find((item) => item.title === "Real Provider Ash Crown");
  expect(novel).toBeTruthy();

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
  await page.getByRole("button", { name: "Run real provider check" }).click();
  await expect(page.getByText(/real provider check failed/i)).toHaveCount(0);
  await expect(page.getByText(/Health: configured/i)).toBeVisible({
    timeout: 60_000,
  });

  const providerWriteResponse = await page.request.post("/api/jobs/write-chapter", {
    headers: {
      "x-novelforge-session": "local-dev-token",
    },
  });
  expect(providerWriteResponse.ok()).toBeTruthy();
  const providerWriteJob = await providerWriteResponse.json();
  expect(providerWriteJob.accepted_scene_count + providerWriteJob.blocked_scene_count).toBe(3);

  const readModelResponse = await page.request.get("/api/read-model/current", {
    headers: { "x-novelforge-session": "local-dev-token" },
  });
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

  await page.getByRole("button", { name: "Review" }).click();
  await expect(page.getByText(/Final verdict:/)).toBeVisible();

  await page.getByRole("button", { name: "Repair in editor" }).click();
  await page
    .getByLabel("Scene draft")
    .fill("Lin Chen treats the hidden ember clue as suspicion and revises the scene.");
  await page.getByRole("button", { name: "Submit chapter" }).click();
  await expect(page.getByText("Event stream connected")).toBeVisible({
    timeout: 60_000,
  });

  await page.getByRole("button", { name: "Settings" }).click();
  const downloadPromise = page.waitForEvent("download");
  await page.getByRole("button", { name: "Export novel" }).click();
  const download = await downloadPromise;
  expect(download.suggestedFilename()).toContain("Real Provider Ash Crown");
});
