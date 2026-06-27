import { expect, type Page, test } from "@playwright/test";

async function seedBlockedDraft(page: Page) {
  const response = await page.request.post("/api/jobs/write-chapter", {
    headers: {
      "content-type": "application/json",
      "x-novelforge-session": "local-dev-token",
    },
    data: {
      scene_drafts: [
        {
          scene_id: null,
          text: "The elder announces the hidden ember secret before the whole sect.",
        },
      ],
    },
  });

  expect(response.ok()).toBeTruthy();
  const job = await response.json();
  expect(job.accepted_scene_count).toBe(0);
  expect(job.blocked_scene_count).toBe(1);
}

async function expectTaskStatusValue(page: Page, label: string, value: string) {
  const taskStatus = page.getByLabel("Task status");
  const tile = taskStatus
    .getByText(label, { exact: true })
    .locator("xpath=ancestor::div[contains(@class, 'grid')][1]");

  await expect(tile.getByText(value, { exact: true })).toBeVisible();
}

test("shows the workbench dashboard smoke signals", async ({ page }) => {
  await seedBlockedDraft(page);

  await page.goto("/");

  await expect(page.getByRole("heading", { name: "NovelForge Workbench" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Continue writing" })).toBeVisible();
  await expect(page.getByText("Hidden ember path")).toBeVisible();

  const riskMetric = page
    .getByText("Risk", { exact: true })
    .locator("xpath=ancestor::div[.//*[normalize-space()='90']][1]");

  await expect(riskMetric).toBeVisible();
  await expect(riskMetric).toContainText("90");

  await page.getByRole("button", { name: "Continue writing" }).click();
  await page.getByRole("button", { name: "Submit chapter" }).click();

  await expect(page.getByText("Event stream connected")).toBeVisible();
  await expectTaskStatusValue(page, "Accepted", "1");
  await expectTaskStatusValue(page, "Step", "job_completed");

  await page.getByText("Review", { exact: true }).click();
  await expect(page.getByText("Final verdict: pass. Fatal findings: 0.")).toBeVisible();

  await page.reload();
  await page.getByRole("button", { name: "Open review" }).click();
  await expect(page.getByText("Final verdict: pass. Fatal findings: 0.")).toBeVisible();
  await expect(page.getByText("No fatal audit finding")).toBeVisible();
});

test("submitted safe draft clears fatal blocker", async ({ page }) => {
  await seedBlockedDraft(page);

  await page.goto("/");
  await page.getByRole("button", { name: "Open review" }).click();
  await expect(page.getByText("Final verdict: blocked. Fatal findings: 1.")).toBeVisible();

  await page.getByRole("button", { name: "Repair in editor" }).click();

  const draft = page.getByLabel("Scene draft");
  await draft.fill("Lin Chen hides the ember clue and wins through discipline.");
  await page.getByRole("button", { name: "Submit chapter" }).click();

  await expect(page.getByText("Event stream connected")).toBeVisible();
  await expectTaskStatusValue(page, "Accepted", "1");
  await expectTaskStatusValue(page, "Step", "job_completed");

  await page.getByText("Review", { exact: true }).click();
  await expect(page.getByText("Final verdict: pass. Fatal findings: 0.")).toBeVisible();
});

test("creates a novel, edits a draft, and keeps state after reload", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "New novel" }).click();
  await page.getByLabel("Title").fill("Ash Crown");
  await page.getByLabel("Target reader").fill("Progression readers");
  await page
    .getByLabel("Long-term promise")
    .fill("A fallen heir rebuilds a flame empire.");
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByText("Ash Crown", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: "Editor" }).click();
  const draft = page.getByLabel("Scene draft");
  const savedDraft = page.waitForResponse(
    (response) => response.url().includes("/draft") && response.request().method() === "PUT",
  );
  await draft.fill("Lin Chen hides the ember clue from the hall.");
  await savedDraft;
  await expect(page.getByText("saved", { exact: true })).toBeVisible();

  await page.reload();
  await expect(page.getByText("Ash Crown", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Editor" }).click();
  await expect(page.getByLabel("Scene draft")).toContainText("Lin Chen hides the ember clue");
});

test("shows production recovery controls", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Settings" }).click();
  await expect(page.getByText("Provider setup")).toBeVisible();
  await expect(page.getByText("Operation history")).toBeVisible();
  await expect(page.getByText("Novel archive")).toBeVisible();
  await expect(page.getByText("Backup and restore")).toBeVisible();

  await page.getByRole("button", { name: "Editor" }).click();
  await expect(page.getByText("Job and draft recovery")).toBeVisible();
  await expect(page.getByRole("button", { name: "Retry job" })).toBeVisible();
});
