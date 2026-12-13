// Run from the repository root with Node.js, Playwright and Chromium.
// All page requests, including release downloads, are served locally.
import assert from "node:assert/strict";
import { chromium } from "playwright";

const origin = "https://seere.rights.tokyo";
const host = "https://github.com/tokyo-rights-service/seere/releases/download/v0.1.4/";
const assets = {
  "windows-x64": "seere-0.1.4-windows-x64-setup.exe",
  "windows-arm64": "seere-0.1.4-windows-arm64-setup.exe",
  "macos-arm64": "seere-0.1.4-macos-arm64.dmg",
};
const active = {
  schema: 1, status: "active", version: "0.1.4", notes: "Release notes",
  signature: "test", expires: Math.floor(Date.now() / 1000) + 3600,
  assets: Object.fromEntries(Object.entries(assets).map(([key, file]) =>
    [key, { file, size: 100, sha256: "a".repeat(64) }])),
};
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  const errors = [], downloads = [];
  page.on("pageerror", error => errors.push(error));
  let feed, requests = 0;
  await page.route("**/*", route => {
    const url = route.request().url();
    if (url === origin + "/updates/stable.json") {
      requests++;
      return feed ? route.fulfill({ json: feed }) : route.fulfill({ status: 503 });
    }
    if (url.startsWith("https://github.com/tokyo-rights-service/seere/releases/download/")) {
      downloads.push(url);
      return route.fulfill({ headers: { "Content-Disposition": "attachment" }, body: "local fixture" });
    }
    const name = new URL(url).pathname;
    if (url.startsWith(origin + "/") && /^\/[\w.-]+$/.test(name)) {
      return route.fulfill({ path: "site" + name });
    }
    return route.abort();
  });
  await page.addInitScript(() => {
    const [platform, architecture, bitness, mobile] = new URLSearchParams(location.search).get("hints").split(",");
    Object.defineProperty(navigator, "userAgentData", { value: platform && {
      platform, mobile: Boolean(mobile),
      getHighEntropyValues: async () => ({ architecture, bitness }),
    } });
  });
  const status = page.locator("#download [role=status]");
  const links = page.locator("#download a[href]");
  const retry = page.locator("#download button");
  const recommended = page.locator("#download .recommended");
  async function open(lang, hints = "") {
    const query = new URLSearchParams({ hints, test: requests });
    await page.goto(origin + "/" + lang + ".html?" + query + "#download");
    await page.waitForLoadState("networkidle");
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  }
  for (const lang of ["index", "en", "ko", "zh-CN"]) {
    feed = { schema: 1, status: "pending" };
    await page.setViewportSize({ width: 320, height: 760 });
    await open(lang);
    assert.equal(await status.textContent(), await status.getAttribute("data-pending"));
    assert.equal(await links.count(), 0);
    feed = active;
    await retry.click();
    await links.first().waitFor();
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    assert.equal(await recommended.count(), 0);
    assert.equal(await links.count(), 3);
    for (const [key, file] of Object.entries(assets)) {
      const link = page.locator('[data-target="' + key + '"] a');
      assert.equal(await link.getAttribute("href"), host + file);
      assert.equal(await link.getAttribute("download"), file);
      assert.ok(await link.getAttribute("aria-label"));
    }
  }
  assert.deepEqual(downloads, []);
  await page.setViewportSize({ width: 1366, height: 900 });
  for (const [hints, target] of [
    ["Windows,x86,64", "windows-x64"], ["Windows,arm,64", "windows-arm64"],
    ["macOS,arm,64", "macos-arm64"], ["macOS,x86,64"], ["Windows,x86,32"],
    ["Android,arm,64,mobile"], ["Windows,arm,64,mobile"],
  ]) {
    await open("index", hints);
    if (target) assert.equal(await recommended.getAttribute("data-target"), target);
    else assert.equal(await recommended.count(), 0);
  }
  const beforeClick = requests;
  feed = { schema: 1, status: "paused" };
  await links.first().click();
  await retry.waitFor();
  assert.equal(await status.textContent(), await status.getAttribute("data-paused"));
  assert.equal(await links.count(), 0);
  assert.equal(downloads.length, 0);
  feed = active;
  await retry.click();
  await links.first().waitFor();
  feed = JSON.parse(JSON.stringify(active).replaceAll("0.1.4", "0.1.5"));
  await links.first().click();
  await status.filter({ hasText: "0.1.5" }).waitFor();
  assert.match(await status.textContent(), /もう一度/);
  assert.equal(await links.first().getAttribute("href"), (host + assets["windows-x64"]).replaceAll("0.1.4", "0.1.5"));
  assert.equal(downloads.length, 0);
  feed = { ...feed, assets: { ...feed.assets, "windows-x64": {
    ...feed.assets["windows-x64"], sha256: "b".repeat(64),
  } } };
  await links.first().click();
  await page.locator('#download a[data-digest="' + "b".repeat(64) + '"]').waitFor();
  assert.equal(downloads.length, 0);
  const [download] = await Promise.all([page.waitForEvent("download"), links.first().click()]);
  assert.equal(download.url(), (host + assets["windows-x64"]).replaceAll("0.1.4", "0.1.5"));
  assert.equal(requests, beforeClick + 5);
  feed = active;
  assert.equal(downloads.length, 1);
  const item = active.assets["windows-x64"];
  for (const change of [
    { status: "paused" }, { status: "draft" }, { schema: 2 }, { version: "0.1.4-beta" },
    { expires: 1 }, { signature: "" }, { assets: {} },
    ...[{ file: "../another.exe" }, { file: assets["windows-arm64"] }, { size: -1 }, { sha256: "wrong" }]
      .map(patch => ({ assets: { ...active.assets, "windows-x64": { ...item, ...patch } } })),
    null,
  ]) {
    feed = change && { ...active, ...change };
    await open("en");
    assert.equal(await links.count(), 0);
    assert.equal(await retry.isVisible(), true);
    const state = change?.status === "paused" ? "paused" : "error";
    assert.equal(await status.textContent(), await status.getAttribute("data-" + state));
  }
  feed = active;
  await retry.click();
  await links.first().waitFor();
  await page.clock.setFixedTime(new Date((active.expires + 1) * 1000));
  await links.first().click();
  assert.equal(await links.count(), 0);
  assert.equal(downloads.length, 1);
  assert.deepEqual(errors, []);
  console.log("Passed four locales, mobile layout, CPU hints, direct download, pause and version changes before click, invalid feeds and retry.", requests, "mocked feeds");
} finally {
  await browser.close();
}
