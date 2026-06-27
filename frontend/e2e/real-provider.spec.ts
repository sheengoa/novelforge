import { expect, test } from "@playwright/test";

test.skip(
  process.env.NOVELFORGE_REAL_PROVIDER_E2E !== "1",
  "real provider e2e is opt-in",
);

test("runs a real provider smoke workflow", async ({ page }) => {
  await page.goto("/");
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
  await page.getByRole("button", { name: "Save provider" }).click();
  await page.getByRole("button", { name: "Run real provider check" }).click();
  await expect(page.getByText(/real provider check passed/i)).toBeVisible({
    timeout: 60_000,
  });
});
