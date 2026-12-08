import { expect, test } from "@playwright/test";

test("retention demo keeps more lines as the budget grows", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("html")).toHaveAttribute("data-ready", "true", { timeout: 30_000 });
  const kept = page.locator("#ticker-lines li.kept");
  await expect(page.locator("#retain-stat")).toContainText("lines kept verbatim");
  const at12 = await kept.count();
  expect(at12).toBe(48);
  await page.locator("#budget").fill("3");
  await expect(page.locator("#budget-out")).toHaveText("3%");
  await expect(kept).toHaveCount(12);
  await expect(page.locator("#retain-stat")).toContainText("injected anomalies kept");
  await expect(page.locator("#ticker-lines li.anomaly")).toHaveCount(6);
});

test.describe("reduced motion", () => {
  test.use({ reducedMotion: "reduce" });
  test("the log does not scroll by itself", async ({ page }) => {
    await page.goto("/");
    await expect(page.locator("html")).toHaveAttribute("data-motion", "off");
    const anim = await page.locator("#ticker-lines").evaluate((e) => getComputedStyle(e).animationName);
    expect(anim).toBe("none");
  });
});
