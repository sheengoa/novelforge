import { expect, test } from "@playwright/test";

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
  await expect(page.getByText("90 - pause_for_human")).toBeVisible();

  await page.getByText("Review", { exact: true }).click();
  await expect(page.getByText("Final verdict: blocked. Fatal findings: 1.")).toBeVisible();
});
