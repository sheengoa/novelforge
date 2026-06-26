import { expect, type Page, test } from "@playwright/test";

async function expectAcceptedSceneCount(page: Page, count: string) {
  const taskStatus = page.getByLabel("Task status");

  await expect(taskStatus.getByText("Accepted", { exact: true })).toBeVisible();
  await expect(taskStatus.getByText(count, { exact: true })).toBeVisible();
}

test("shows the workbench dashboard smoke signals", async ({ page }) => {
  const response = await page.request.post("/api/jobs/write-chapter", {
    headers: {
      "x-novelforge-session": "local-dev-token",
    },
  });

  expect(response.ok()).toBeTruthy();
  const job = await response.json();
  expect(job.accepted_scene_count).toBe(2);
  expect(job.blocked_scene_count).toBe(1);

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
  await expectAcceptedSceneCount(page, "1");

  await page.getByText("Review", { exact: true }).click();
  await expect(page.getByText("Final verdict: pass. Fatal findings: 0.")).toBeVisible();
});

test("submitted safe draft clears fatal blocker", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Continue writing" }).click();

  const draft = page.getByLabel("Scene draft");
  await draft.fill("Lin Chen hides the ember clue and wins through discipline.");
  await page.getByRole("button", { name: "Submit chapter" }).click();

  await expect(page.getByText("Event stream connected")).toBeVisible();
  await expectAcceptedSceneCount(page, "1");

  await page.getByText("Review", { exact: true }).click();
  await expect(page.getByText("Final verdict: pass. Fatal findings: 0.")).toBeVisible();
});
