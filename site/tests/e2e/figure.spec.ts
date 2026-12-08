import { readFileSync } from "node:fs";
import { expect, test } from "@playwright/test";

const golden = JSON.parse(readFileSync("public/data/golden-hashes.json", "utf8")) as {
  samples: Record<string, { sha256: string }>;
};

test("the surprise map responds to input", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("html")).toHaveAttribute("data-ready", "true", { timeout: 30_000 });
  await page.locator("#input").fill("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa Zq9#");
  await expect(page.locator("#stat")).toContainText("41 bytes", { timeout: 10_000 });
  await expect(page.locator("#map")).toContainText("Zq9#");
  // The predictable run stays pale; the novel tail is shaded darker.
  const shades = await page
    .locator("#map span")
    .evaluateAll((s) => s.map((e) => ({ text: e.textContent ?? "", shade: Number(e.className.slice(1)) })));
  const run = shades.find((s) => s.text.includes("aaaaaaaa"));
  const tail = shades.filter((s) => /[Zq9#]/.test(s.text));
  expect(run?.shade ?? 9).toBeLessThanOrEqual(2);
  expect(Math.max(...tail.map((s) => s.shade))).toBeGreaterThanOrEqual(5);
});

test("browser compression matches the native golden hash for each sample", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("html")).toHaveAttribute("data-ready", "true", { timeout: 30_000 });
  for (const [name, meta] of Object.entries(golden.samples)) {
    await page.locator("#sample").selectOption(name);
    await expect(page.locator("#badge")).toHaveAttribute("data-state", "match", { timeout: 20_000 });
    await expect(page.locator("#badge")).toHaveAttribute("title", meta.sha256);
  }
});

test("the daemon lists surprising log lines", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("html")).toHaveAttribute("data-ready", "true", { timeout: 30_000 });
  await page.locator("#sample").selectOption("logs");
  await expect(page.locator("#found li")).toHaveCount(5, { timeout: 20_000 });
});

test("results are drawn from mbb.json", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("#pareto svg")).toBeVisible();
  await expect(page.locator("#dots svg")).toBeVisible();
  await expect(page.locator("table.results tbody tr")).not.toHaveCount(0);
  await expect(page.locator('[data-bind="ours-bpb"]').first()).not.toHaveText("…");
});

test("layout holds at 360 px", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 800 });
  await page.goto("/");
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(0);
});
