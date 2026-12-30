// Run from the repository root with Node.js, Playwright and Chromium.
// Use --live after deployment to exercise the same paths on Cloudflare Pages.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { chromium } from "playwright";

const origin = "https://seere.rights.tokyo";
const live = process.argv.includes("--live");
const previewVersion = "0.1.5-preview.11";
const releases = "https://github.com/tokyo-rights-service/seere/releases";
const previewUrl = releases + "/tag/v" + previewVersion;
const macUrl = releases + "/download/v0.1.5-preview.13/seere-0.1.5-preview.13-macos-arm64.dmg";
const installers = ["x64", "ARM64"].map(cpu => ({
  cpu,
  url: `${releases}/download/v${previewVersion}/seere-${previewVersion}-windows-${cpu.toLowerCase()}-setup.exe`,
}));
for (const file of ["README.md", "wiki/Installation.md"]) {
  const markdown = await readFile(file, "utf8");
  assert.ok(markdown.includes(`](${previewUrl})`), file);
  for (const { cpu, url } of installers) {
    const row = markdown.split("\n").find(line => line.includes(`[Download ${cpu}](${url})`));
    assert.ok(row?.includes(`[${cpu} SHA-256](${url}.sha256)`), file + " " + cpu);
  }
}
const locales = {
  ja: {
    total: "合計 8",
    intro: ["誰でも無料", "オープンソース"],
    languages: ["日本語", "英語", "中国語（簡体字）", "韓国語"],
    labels: ["適用", "データ → 集計して比較"],
    sidebar: ["境界線を左右にドラッグ", "選んだ幅が復元"],
    table: ["縦スクロールバー", "横スクロールバー", "タブ名の右の ×", "タブ列の右端の ×"],
    nisaba: ["ファイル → nisaba で開く", "nisaba の場所を指定…"],
  },
  en: {
    total: "Sum 8",
    intro: ["free for everyone", "open-source"],
    languages: ["Japanese", "English", "Simplified Chinese", "Korean"],
    labels: ["Apply", "Data → Compare totals"],
    sidebar: ["Drag the divider", "restores the width"],
    table: ["vertical scrollbar", "horizontal scrollbar", "× next to a tab’s name", "× at the far right of the tab bar"],
    nisaba: ["File → Open in nisaba", "Locate nisaba…"],
  },
  ko: {
    total: "합계 8",
    intro: ["누구나 무료", "오픈 소스"],
    languages: ["일본어", "영어", "중국어 간체", "한국어"],
    labels: ["적용", "데이터 → 집계 비교"],
    sidebar: ["경계선을 좌우로 드래그", "설정한 너비가 복원"],
    table: ["세로 스크롤 막대", "가로 스크롤 막대", "탭 이름 오른쪽의 ×", "탭 표시줄 맨 오른쪽의 ×"],
    nisaba: ["파일 → nisaba에서 열기", "nisaba 위치 선택…"],
  },
  "zh-CN": {
    total: "合计 8",
    intro: ["任何人都可以免费", "开源"],
    languages: ["日语", "英语", "简体中文", "韩语"],
    labels: ["应用", "数据 → 汇总比较"],
    sidebar: ["拖动侧栏和表格之间的分隔线", "恢复每个窗口各自的侧栏宽度"],
    table: ["垂直滚动条", "水平滚动条", "标签页名称右侧的 ×", "标签栏最右侧的 ×"],
    nisaba: ["文件 → 在 nisaba 中打开", "选择 nisaba 的位置…"],
  },
};
const guide = lang => lang === "ja" ? "guide" : "guide-" + lang;
const guideScreens = {
  "#open": "tables",
  "#filter": "filtered",
  "#values": "values",
  "#compare": "compare",
  "#result": "result",
  "#export": "export",
};
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("response", res => {
    if (res.status() >= 400) errors.push(res.url());
  });
  async function checkFavicon() {
    const icon = page.locator('head link[rel~="icon"]');
    const href = await icon.evaluate(link => link.href);
    assert.equal(href, new URL("favicon.ico", page.url()).href);
    await page.evaluate(async url => {
      const image = new Image();
      image.src = url;
      await image.decode();
    }, href);
  }
  async function checkWidths() {
    for (const width of [320, 390, 768, 928, 960, 1024, 1440]) {
      await page.setViewportSize({ width, height: 900 });
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
        page.url() + " overflows at " + width);
    }
  }
  async function checkCopy(selector, phrases) {
    const element = page.locator(selector);
    assert.ok(await element.isVisible(), selector);
    const text = await element.innerText();
    for (const phrase of phrases) assert.ok(text.includes(phrase), text);
  }
  for (const [lang, { intro, languages, labels, sidebar, table, total, nisaba }] of Object.entries(locales)) {
    const home = (lang === "ja" ? "index" : lang) + ".html";
    const path = lang === "ja" ? "" : lang;
    await page.goto(live ? origin + "/" + path : pathToFileURL("site/" + home).href);
    await checkFavicon();
    await checkWidths();
    await checkCopy(".intro strong", intro);
    await checkCopy(".hero .languages", languages);
    await checkCopy("#guide", ["Language", ...labels]);
    await page.locator('.hero a[href="#windows-preview"]').click();
    await checkCopy("#windows-preview", ["Windows", previewVersion, "x64", "ARM64"]);
    const releaseLink = page.locator(`#windows-preview a[href="${previewUrl}"]`);
    assert.ok(await releaseLink.isVisible());
    assert.equal(await releaseLink.getAttribute("href"), previewUrl);
    const previewLinks = page.locator("#windows-preview dl a, #windows-preview dl + p a");
    assert.equal(await previewLinks.count(), 8);
    for (const { cpu, url } of installers) {
      const row = page.locator("#windows-preview dl div").filter({ hasText: "Windows " + cpu });
      const exe = row.getByRole("link", { name: new RegExp(cpu + " EXE") });
      const hash = row.getByRole("link", { name: "Windows " + cpu + " SHA-256" });
      assert.equal(await exe.getAttribute("href"), url);
      assert.equal(await hash.getAttribute("href"), url + ".sha256");
    }
    for (const [width, height] of [[320, 568], [768, 600], [1440, 900]]) {
      await page.setViewportSize({ width, height });
      await page.evaluate(() => document.querySelector("#download").scrollIntoView());
      assert.ok(await previewLinks.evaluateAll(links => links.every(link => {
        const rect = link.getBoundingClientRect();
        return !link.closest("#download") && rect.width > 0 && rect.height > 0 &&
          rect.top >= 0 && rect.bottom <= innerHeight;
      })), lang + " preview link off screen at #download, width " + width);
    }
    const macRow = page.locator("#windows-preview dl div").filter({ hasText: "macOS" });
    await macRow.locator(`a[href="${guide(lang)}.html#macos"]`).click();
    assert.equal(new URL(page.url()).hash, "#macos");
    assert.equal(await page.locator("html").getAttribute("lang"), lang);
    await page.locator("#macos h2").waitFor();
    assert.ok(await page.locator("#macos h2").evaluate(el => {
      const rect = el.getBoundingClientRect();
      return rect.top >= 0 && rect.bottom <= innerHeight;
    }));
    await page.goBack();
    const preview = page.locator("#guide .preview img");
    const image = lang === "ja" ? "totals.png" : "totals-" + lang + ".png";
    assert.equal(await preview.getAttribute("src"), image);
    await preview.scrollIntoViewIfNeeded();
    await preview.evaluate(el => el.decode());
    assert.ok(await preview.evaluate(el => el.src === el.closest("a").href &&
      el.naturalWidth === 1220 && el.naturalHeight === 780));
    assert.ok(await page.locator('.hero a[href="https://github.com/tokyo-rights-service/seere"]').isVisible());
    await page.locator('.hero a[href="' + guide(lang) + '.html"]').click();
    assert.equal(await page.locator("html").getAttribute("lang"), lang);
    await checkFavicon();
    await checkCopy(".start", ["Language", "F10", "Ctrl+Shift+N", ...languages]);
    await checkCopy("article", labels);
    assert.equal(await page.locator('link[rel=canonical]').getAttribute("href"), origin + "/" + guide(lang));
    assert.equal(await page.locator("nav [aria-current]").getAttribute("lang"), lang);
    for (const other of Object.keys(locales)) {
      assert.equal(await page.locator('nav a[lang="' + other + '"]').getAttribute("href"), guide(other) + ".html");
    }
    for (const summary of await page.locator("summary").all()) await summary.click();
    await checkCopy("#open", ["Ctrl+W", ...table, '"12"""', '"A" B', '"""A"" B"']);
    await checkCopy("#filter", [total]);
    await checkCopy("#open", ["Ctrl+Shift+O", "Ctrl+B", ...sidebar, "nisaba.exe", ...nisaba]);
    await checkWidths();
    const topics = page.locator(".manual nav a");
    assert.equal(await topics.count(), Object.keys(guideScreens).length + 1);
    await topics.filter({ hasText: "Mac" }).click();
    assert.equal(new URL(page.url()).hash, "#macos");
    await checkCopy("#macos", ["Intel", "DMG", "seere"]);
    assert.equal(await page.locator("#macos ol li").count(), 3);
    assert.equal(await page.locator("#macos a.button").getAttribute("href"), macUrl);
    assert.equal(await page.locator("#macos a", { hasText: "SHA-256" }).getAttribute("href"), macUrl + ".sha256");
    for (const [hash, name] of Object.entries(guideScreens)) {
      await page.locator(`.manual nav a[href="${hash}"]`).click();
      assert.equal(new URL(page.url()).hash, hash);
      const screenshot = "screens/" + name + (lang === "ja" ? "" : "-" + lang) + ".png";
      const enlarge = page.locator(hash + " a.preview");
      const img = enlarge.locator("img");
      assert.equal(await enlarge.getAttribute("href"), screenshot);
      assert.equal(await img.getAttribute("src"), screenshot);
      await img.scrollIntoViewIfNeeded();
      await img.evaluate(el => el.decode());
      assert.ok(await img.getAttribute("alt"));
      assert.ok(await img.evaluate(el => el.naturalWidth === 1220 && el.naturalHeight === 780 &&
        el.naturalWidth === Number(el.getAttribute("width")) && el.naturalHeight === Number(el.getAttribute("height"))), screenshot);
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
    await page.locator('footer a[href="' + home + '#windows-preview"]').click();
    await releaseLink.waitFor();
    assert.equal(new URL(page.url()).hash, "#windows-preview");
    await page.locator("#download").waitFor();
    assert.equal(await page.locator("html").getAttribute("lang"), lang);
    console.log(lang, "LP, guide, navigation, screenshots, sample files and widths passed");
  }
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
