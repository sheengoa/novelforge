import { expect, test } from "@playwright/test";

test("keyboard navigation reaches primary controls and labelled forms", async ({ page }) => {
  await page.goto("/");

  await page.keyboard.press("Tab");
  await expect(page.getByText("跳到主内容")).toBeFocused();

  await page.keyboard.press("Tab");
  await expect(page.getByRole("button", { name: "概览" }).first()).toBeFocused();

  const focusedOutline = await page
    .getByRole("button", { name: "概览" })
    .first()
    .evaluate((element) => getComputedStyle(element).outlineStyle);
  expect(focusedOutline).not.toBe("none");

  await page.getByRole("button", { name: "新建小说" }).first().click();
  const dialog = page.getByRole("dialog", { name: "新建小说" });
  await expect(dialog).toBeVisible();
  await expect(page.getByRole("heading", { name: "新建小说" })).toBeVisible();
  await expect(page.getByLabel("标题")).toBeVisible();
  await page.getByRole("button", { name: "取消" }).click();

  await page.getByRole("button", { name: "编辑器" }).first().click();
  await expect(page.getByLabel("场景草稿")).toBeVisible();

  await page.getByRole("button", { name: "设置" }).first().click();
  await page.keyboard.press("Tab");
  await expect(page.getByRole("textbox", { name: "Provider 类型" })).toBeVisible();
  await page.getByRole("textbox", { name: "Provider 类型" }).focus();
  await expect(page.getByRole("textbox", { name: "Provider 类型" })).toBeFocused();
  await expect(page.getByRole("textbox", { name: "模型" })).toBeVisible();
});
