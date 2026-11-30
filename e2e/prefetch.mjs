// SPDX-License-Identifier: GPL-3.0-or-later
import assert from "node:assert/strict";
import { chromium } from "playwright";

const base = process.env.ELZEVIR_URL ?? "http://127.0.0.1:8080";
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  const requests = [];
  page.on("request", request => requests.push(new URL(request.url()).pathname));
  // Serve fixture pages alongside the real module to control cache headers and mutations.
  await page.route("**/navigation-test/*", route => {
    const path = new URL(route.request().url()).pathname;
    return route.fulfill({contentType: "text/html", body: `<!doctype html>
      <title>${path}</title><script src="/static/prefetch.js" defer></script>
      <header></header><main><a href="next">Next</a><a href="last">Last</a>
      <a data-no-prefetch href="skip">Skip</a></main>`});
  });
  await page.goto(base + "/navigation-test/start");
  await page.evaluate(() => {
    window.swaps = 0;
    document.addEventListener("elzevir:navigate", () => window.swaps++);
  });
  await page.getByText("Skip").hover();
  const next = page.getByText("Next");
  await Promise.all([page.waitForResponse("**/navigation-test/next"), next.hover()]);
  await next.click();
  await page.waitForFunction(() => window.swaps === 1);
  assert.equal(await page.title(), "/navigation-test/next");
  await page.goBack();
  await page.waitForFunction(() => window.swaps === 2);
  await page.goForward();
  await page.waitForFunction(() => window.swaps === 3);
  assert.equal(requests.filter(path => path.endsWith("/next")).length, 1);
  const last = page.getByText("Last");
  await Promise.all([page.waitForResponse("**/navigation-test/last"), last.hover()]);
  await page.evaluate(() => fetch("change", {method: "PATCH"}).then(r => r.text()));
  await last.click();
  await page.waitForFunction(() => window.swaps === 4);
  assert.equal(requests.filter(path => path.endsWith("/last")).length, 2);
  assert.ok(!requests.includes("/navigation-test/skip"));
} finally {
  await browser.close();
}
