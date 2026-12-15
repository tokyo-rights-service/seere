// Run from the repository root with Node.js, Playwright and Chromium.
// Use --live after deployment to exercise the same paths on Cloudflare Pages.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { chromium } from "playwright";

const origin = "https://seere.rights.tokyo";
const live = process.argv.includes("--live");
const locales = {
  ja: ["誰でも無料", "オープンソース"],
  en: ["free for everyone", "open-source"],
  ko: ["누구나 무료", "오픈 소스"],
  "zh-CN": ["任何人都可以免费", "开源"],
};
const guide = lang => lang === "ja" ? "guide" : "guide-" + lang;
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("response", res => {
    if (res.status() >= 400) errors.push(res.url());
  });
  async function checkWidths() {
    for (const width of [320, 390, 768, 928, 960, 1024, 1440]) {
      await page.setViewportSize({ width, height: 900 });
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
        page.url() + " overflows at " + width);
    }
  }
  for (const [lang, phrases] of Object.entries(locales)) {
    const home = (lang === "ja" ? "index" : lang) + ".html";
    const path = lang === "ja" ? "" : lang;
    await page.goto(live ? origin + "/" + path : pathToFileURL("site/" + home).href);
    await checkWidths();
    const intro = await page.locator(".intro strong").textContent();
    for (const phrase of phrases) assert.ok(intro.includes(phrase), intro);
    assert.ok(await page.locator('.hero a[href="https://github.com/tokyo-rights-service/seere"]').isVisible());
    await page.locator('.hero a[href="' + guide(lang) + '.html"]').click();
    assert.equal(await page.locator("html").getAttribute("lang"), lang);
    assert.equal(await page.locator('link[rel=canonical]').getAttribute("href"), origin + "/" + guide(lang));
    assert.equal(await page.locator("nav [aria-current]").getAttribute("lang"), lang);
    for (const other of Object.keys(locales)) {
      assert.equal(await page.locator('nav a[lang="' + other + '"]').getAttribute("href"), guide(other) + ".html");
    }
    for (const summary of await page.locator("summary").all()) await summary.click();
    await checkWidths();
    const topics = await page.locator(".manual nav a").all();
    assert.equal(topics.length, 6);
    for (const link of topics) {
      const hash = await link.getAttribute("href");
      await link.click();
      assert.equal(new URL(page.url()).hash, hash);
      const img = page.locator(hash + " .preview img");
      await img.scrollIntoViewIfNeeded();
      await img.evaluate(el => el.decode());
      assert.ok(await img.getAttribute("alt"));
      assert.ok(await img.evaluate(el => el.src === el.closest("a").href &&
        el.naturalWidth === Number(el.getAttribute("width")) && el.naturalHeight === Number(el.getAttribute("height"))));
    }
    for (const file of ["multiple-tables.tsv", "left.csv", "right.csv"]) {
      const [download] = await Promise.all([
        page.waitForEvent("download"),
        page.locator('a[download][href="examples/' + file + '"]').click(),
      ]);
      assert.equal(download.suggestedFilename(), file);
      const data = await readFile(await download.path());
      assert.ok(data.equals(await readFile("examples/" + file)), file);
    }
    await page.locator('footer a[href="' + home + '#download"]').click();
    await page.locator("#download").waitFor();
    assert.equal(await page.locator("html").getAttribute("lang"), lang);
    console.log(lang, "LP, guide, navigation, screenshots, sample files and widths passed");
  }
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
