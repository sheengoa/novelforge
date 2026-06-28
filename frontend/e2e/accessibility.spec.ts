import { expect, test } from "@playwright/test";

test("keyboard navigation reaches primary controls and labelled forms", async ({ page }) => {
  await page.goto("/");

  await page.keyboard.press("Tab");
  await expect(page.getByText("Skip to main content")).toBeFocused();

  await page.keyboard.press("Tab");
  await expect(page.getByRole("button", { name: "Dashboard" }).first()).toBeFocused();

  const focusedOutline = await page
    .getByRole("button", { name: "Dashboard" })
    .first()
    .evaluate((element) => getComputedStyle(element).outlineStyle);
  expect(focusedOutline).not.toBe("none");

  await page.getByRole("button", { name: "New novel" }).first().click();
  const dialog = page.getByRole("dialog", { name: "New novel" });
  await expect(dialog).toBeVisible();
  await expect(page.getByRole("heading", { name: "New novel" })).toBeVisible();
  await expect(page.getByLabel("Title")).toBeVisible();
  await page.getByRole("button", { name: "Cancel" }).click();

  await page.getByRole("button", { name: "Editor" }).first().click();
  await expect(page.getByLabel("Scene draft")).toBeVisible();

  await page.getByRole("button", { name: "Settings" }).first().click();
  await page.keyboard.press("Tab");
  await expect(page.getByRole("textbox", { name: "Provider kind" })).toBeVisible();
  await page.getByRole("textbox", { name: "Provider kind" }).focus();
  await expect(page.getByRole("textbox", { name: "Provider kind" })).toBeFocused();
  await expect(page.getByRole("textbox", { name: "Model" })).toBeVisible();
});
