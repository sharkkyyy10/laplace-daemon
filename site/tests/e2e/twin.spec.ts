import { expect, test } from "@playwright/test";

test("twin demo highlights the canary's new error type", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("html")).toHaveAttribute("data-ready", "true", { timeout: 30_000 });
  await expect(page.locator("#twin-stat")).toContainText("Divergence");
  const rows = await page
    .locator("#twin-canary li")
    .evaluateAll((li) => li.map((e) => ({ text: e.textContent ?? "", shade: Number(e.className.slice(1)) })));
  const newError = rows.filter((r) => r.text.includes("replica lag exceeded"));
  const routine = rows.filter((r) => !r.text.includes("replica lag exceeded"));
  expect(newError.length).toBeGreaterThan(0);
  const mean = (xs: number[]) => xs.reduce((a, b) => a + b, 0) / Math.max(1, xs.length);
  expect(mean(newError.map((r) => r.shade))).toBeGreaterThan(mean(routine.map((r) => r.shade)) + 2);
});
