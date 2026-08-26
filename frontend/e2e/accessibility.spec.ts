import { expect, type Page, test } from "@playwright/test";

const sessionHeader = { "x-novelforge-session": "local-dev-token" };

async function createNovel(page: Page) {
  const response = await page.request.post("/api/novels", {
    headers: { "content-type": "application/json", ...sessionHeader },
    data: {
      title: `Accessible Ash Crown ${Date.now()}`,
      target_reader: "Progression readers",
      long_term_promise: "A fallen heir rebuilds a flame empire.",
    },
  });
  expect(response.ok()).toBeTruthy();
}

async function openEditor(page: Page) {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toBeVisible();
  await expect(page.getByRole("link", { name: "小说" }).first()).toHaveAttribute("href", /\/studio\/novel\//);
  await page.getByRole("link", { name: "小说" }).first().click();
  await expect(page.getByTestId("novel-v2-workbench")).toBeVisible();
}

test("keyboard navigation reaches the skip link and primary controls", async ({ page }) => {
  await createNovel(page);
  await page.goto("/");

  await page.keyboard.press("Tab");
  await expect(page.getByText("跳到主内容")).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(page.getByRole("link", { name: "NovelForge" }).first()).toBeFocused();

  const focusedOutline = await page
    .getByRole("link", { name: "NovelForge" })
    .first()
    .evaluate((element) => getComputedStyle(element).outlineStyle);
  expect(focusedOutline).not.toBe("none");
});

test("editor controls remain labelled and word-count settings are keyboard accessible", async ({ page }) => {
  await createNovel(page);
  await openEditor(page);

  await expect(page.getByTestId("agent-chat-panel").getByRole("textbox")).toBeVisible();
  await expect(page.getByRole("button", { name: "档案" })).toBeVisible();
  await expect(page.getByRole("button", { name: "调整 Agent 群聊与正文 workspace 宽度" })).toBeVisible();

  await page.getByTestId("word-count-target").click();
  const settings = page.getByTestId("word-count-popover");
  await expect(settings.getByLabel("最低字数")).toBeVisible();
  await expect(settings.getByLabel("最高字数")).toBeVisible();
  await settings.getByLabel("最低字数").focus();
  await expect(settings.getByLabel("最低字数")).toBeFocused();
});

test("mobile editor has no horizontal overflow and keeps the chat input visible", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await createNovel(page);
  await openEditor(page);

  const dimensions = await page.evaluate(() => ({
    viewport: document.documentElement.clientWidth,
    scrollWidth: document.documentElement.scrollWidth,
  }));
  expect(dimensions.scrollWidth).toBeLessThanOrEqual(dimensions.viewport + 1);
  await expect(page.getByTestId("agent-chat-panel").getByRole("textbox")).toBeVisible();
  await expect(page.getByRole("button", { name: "档案" })).toBeVisible();
});
