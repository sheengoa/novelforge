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
  // 启动即工作台：根路径直接解析当前小说并渲染。
  await page.goto("/");
  await expect(page.getByTestId("novel-v2-workbench")).toBeVisible();
}

test("keyboard navigation reaches the workbench controls", async ({ page }) => {
  await createNovel(page);
  await page.goto("/");
  await expect(page.getByTestId("novel-v2-workbench")).toBeVisible();

  // 外壳精简后无跳转链接，Tab 数次内焦点必须落入工作台内的可操作控件。
  let focusedInsideWorkbench = false;
  for (let index = 0; index < 15; index += 1) {
    await page.keyboard.press("Tab");
    focusedInsideWorkbench = await page.evaluate(
      () => !!document.activeElement?.closest('[data-testid="novel-v2-workbench"]'),
    );
    if (focusedInsideWorkbench) {
      break;
    }
  }
  expect(focusedInsideWorkbench).toBe(true);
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
