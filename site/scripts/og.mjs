// Renders public/og.png (1200x630) from an inline design with the same fonts as the site.
// Run manually after design changes: node scripts/og.mjs
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "@playwright/test";

const font = (p) => readFileSync(new URL(`../node_modules/${p}`, import.meta.url)).toString("base64");
const serif = font("@fontsource/newsreader/files/newsreader-latin-600-normal.woff2");
const mono = font("@fontsource/ibm-plex-mono/files/ibm-plex-mono-latin-400-normal.woff2");

const quiet = "2026-03-14T08:15:18Z INFO  [api-gateway] GET /api/v1/users/12 200 9ms";

const html = `<!doctype html><html><head><style>
@font-face { font-family: S; src: url(data:font/woff2;base64,${serif}); }
@font-face { font-family: M; src: url(data:font/woff2;base64,${mono}); }
body { margin: 0; width: 1200px; height: 630px; background: #FBFAF6; color: #1F2328; font-family: S; }
.wrap { padding: 72px 80px; }
.k { font-family: M; font-size: 22px; letter-spacing: .08em; text-transform: uppercase; color: #545a62; }
h1 { font-size: 108px; margin: 18px 0 8px; font-weight: 600; }
p { font-size: 38px; margin: 0 0 40px; }
.log { font-family: M; font-size: 22px; line-height: 1.8; }
.hot { background: rgba(176,137,0,.85); box-shadow: 0 0 14px rgba(176,137,0,.8); }
.warm { background: rgba(176,137,0,.18); }
.bar { position: absolute; left: 0; right: 0; bottom: 0; height: 14px; background: #B08900; }
</style></head><body><div class="wrap">
<div class="k">Meaning Budget Lab · compression</div>
<h1>Laplace Daemon</h1>
<p>Spend bits only where the world surprises you.</p>
<div class="log"><div>${quiet}</div><div><span class="warm">2026-03-14T08:15:18Z</span> <span class="hot">ERROR [kernel] Out of memory: Killed process 6321</span></div><div>${quiet.replace("12 200 9", "40 200 7")}</div></div>
</div><div class="bar"></div></body></html>`;

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1200, height: 630 } });
await page.setContent(html);
await page.evaluate(() => document.fonts.ready);
await page.screenshot({ path: fileURLToPath(new URL("../public/og.png", import.meta.url)) });
await browser.close();
console.log("wrote public/og.png");
