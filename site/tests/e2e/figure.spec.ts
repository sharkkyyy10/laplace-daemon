import { expect, test } from "@playwright/test";

test("the figure responds to input", async ({ page }) => {
  await page.goto("/");
  const stat = page.locator("#stat");
  await page.locator("#input").fill("abc");
  await expect(stat).toContainText("3 bytes");
});
