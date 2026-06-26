import { expect, test } from "@playwright/test";

test("shows the workbench dashboard smoke signals", async ({ page }) => {
  await page.goto("/");

  await expect(page.getByRole("heading", { name: "NovelForge Workbench" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Continue writing" })).toBeVisible();

  const riskMetric = page
    .getByText("Risk", { exact: true })
    .locator("xpath=ancestor::div[.//*[normalize-space()='90']][1]");

  await expect(riskMetric).toBeVisible();
  await expect(riskMetric).toContainText("90");
});
