import { expect, test } from "@playwright/test";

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
  await page.getByRole("textbox", { name: "Provider kind" }).fill("openai_compatible");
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

  const writeResponse = await page.request.post("/api/jobs/write-chapter", {
    headers: {
      "content-type": "application/json",
      "x-novelforge-session": "local-dev-token",
    },
    data: {
      novel_id: novel!.novel_id,
      scene_drafts: [
        {
          scene_id: null,
          text: "Lin Chen treats the hidden ember clue as suspicion and revises the scene.",
        },
      ],
    },
  });
  expect(writeResponse.ok()).toBeTruthy();
  const writeJob = await writeResponse.json();
  expect(writeJob.accepted_scene_count + writeJob.blocked_scene_count).toBe(1);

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
