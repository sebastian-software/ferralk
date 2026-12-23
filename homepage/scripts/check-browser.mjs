/* eslint-disable security/detect-non-literal-fs-filename -- Vite and axe paths are package-owned; pages come from the site route list. */
import assert from "node:assert/strict";
import { mkdir, readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { expect } from "playwright/test";
import { preview } from "vite";

import { expectedPages, pagePath } from "./site-pages.mjs";

const homepageRoot = fileURLToPath(new URL("..", import.meta.url));
const require = createRequire(import.meta.url);
const axeSource = await readFile(require.resolve("axe-core/axe.min.js"), "utf8");
const requestedPort = Number(process.env.FERRALK_PREVIEW_PORT ?? 0);
assert(
  Number.isInteger(requestedPort) && requestedPort >= 0 && requestedPort <= 65_535,
  "FERRALK_PREVIEW_PORT must be a valid TCP port",
);
const selectors = {
  nav: ".mono-header .mono-menu nav",
  // Documentation pages carry Ardo's drawer; the homepage folds its links into the Monografie menu.
  menu: 'button[aria-label="Toggle menu"]',
  homeMenu: ".mono-header .mono-menu-button",
  flyout: '[role="dialog"]',
  search: 'button[aria-label="Search"]',
};

let browser;
let previewServer;
try {
  previewServer = await preview({
    configFile: false,
    root: homepageRoot,
    logLevel: "silent",
    base: "/",
    build: { outDir: "build/client" },
    preview: {
      host: "127.0.0.1",
      port: requestedPort,
      strictPort: requestedPort !== 0,
    },
  });
  const address = previewServer.httpServer.address();
  assert(
    address && typeof address !== "string",
    "Vite preview did not expose a listening TCP address",
  );
  const origin = `http://127.0.0.1:${address.port}`;
  browser = await chromium.launch({ headless: true });
  const page = await browser.newPage({ colorScheme: "light" });
  const runtimeErrors = [];
  page.on("pageerror", (error) => runtimeErrors.push(error.message));
  for (const pageFile of expectedPages) {
    for (const viewport of [
      { name: "phone-small", width: 320, height: 760 },
      { name: "phone-compact", width: 375, height: 812 },
      { name: "phone", width: 390, height: 844 },
      { name: "phone-wide", width: 640, height: 900 },
      { name: "tablet", width: 768, height: 1024 },
      { name: "landscape", width: 844, height: 390 },
      { name: "tablet-wide", width: 1024, height: 900 },
      { name: "desktop", width: 1440, height: 900 },
    ]) {
      await verifyViewport({ page, pageFile, viewport, origin });
    }
  }

  await verifyHomepage(page, origin);
  await verifyNavigation(page, origin);
  await verifySearch(page, origin);
  await page.emulateMedia({ reducedMotion: "reduce" });
  const motion = await page
    .locator(".mono, .mono *")
    .evaluateAll((elements) =>
      elements
        .map((element) => getComputedStyle(element).animationDuration)
        .filter((value) => value !== "0s"),
    );
  assert.deepEqual(motion, [], "Reduced motion still animates the page");
  assert.deepEqual(runtimeErrors, [], "The site raised browser runtime errors");
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await capture(page, origin);
  console.log(
    "Verified all pages at eight widths, the homepage's stages, workbench, chart, dialogs and menu, navigation, search, focus return, reduced motion and runtime errors.",
  );
} finally {
  await browser?.close();
  await previewServer?.close();
}

/** The homepage's photographs, stages, workbench, chart, dialogs and menu. */
async function verifyHomepage(page, origin) {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(new URL("/", origin).href, { waitUntil: "load" });
  await verifyPhotographs(page);
  await verifyHeaderContrast(page);
  await verifyFigures(page);
  await verifyWalk(page);
  await verifyWorkbench(page, origin);
  await verifyChart(page);
  await verifyHomepageMenu(page, origin);
}
/** All six photographs; the opening one returns in the closing band. */
async function verifyPhotographs(page) {
  const sources = await page
    .locator(".mono-banner-photo, .mono-photograph, .mono-interlude img")
    .evaluateAll(async (images) =>
      Promise.all(
        images.map(async (image) => {
          image.loading = "eager";
          await image.decode();
          return image.getAttribute("src");
        }),
      ),
    );
  assert.equal(sources.length, 7);
  assert.equal(new Set(sources).size, 6);
  const opening = page.locator(".mono-banner img.mono-banner-photo");
  assert.equal(await opening.count(), 1);
  assert.equal(await opening.evaluate((image) => image.closest("a, button") === null), true);
}
/** The dark surface must not swallow the header's controls. */
async function verifyHeaderContrast(page) {
  for (const selector of [selectors.homeMenu, selectors.search]) {
    const channels = await page
      .locator(selector)
      .evaluate((button) => getComputedStyle(button).color.match(/\d+/g).slice(0, 3).map(Number));
    assert(
      channels.every((channel) => channel > 180),
      `${selector} is dark on the dark header: ${channels}`,
    );
  }
}
/** Every opening figure leads to a chapter of its own. */
async function verifyFigures(page) {
  const targets = await page
    .locator(".mono-hero-figures a")
    .evaluateAll((links) => links.map((link) => link.getAttribute("href")));
  assert.equal(new Set(targets).size, 4);
  for (const target of targets) assert.equal(await page.locator(target).count(), 1, target);
}
function visibleFiles(section) {
  return section.locator(".mono-file-tree:visible [data-selected] code");
}
async function verifyWalk(page) {
  const example = page.locator("#example");
  const files = visibleFiles(example);
  const skipped = example.locator(".mono-file-tree:visible li", { hasText: "Folder not opened" });
  const choose = (name) => example.getByRole("button", { name, exact: true }).click();
  assert.deepEqual(await files.allTextContents(), ["main.ts", "button.tsx", "index.ts"]);
  assert((await skipped.count()) > 0, "The scoped search should leave folders closed");
  await choose("Whole project");
  await example.getByText("Four files found", { exact: true }).waitFor();
  assert.equal(await files.count(), 4);
  await example.getByText("Unreadable", { exact: true }).first().waitFor();
  await example.getByText("Permission denied", { exact: false }).first().waitFor();
  await choose("Without ignore rules");
  await example.getByText("Five files found", { exact: true }).waitFor();
  assert.equal(await files.count(), 5);
  await choose("Named folders");
}
/** Each workbench tab opens its own panel from its anchor and stays accessible. */
async function verifyWorkbench(page, origin) {
  const visible = page.locator("[id^=mono-panel-]:visible");
  for (const id of ["scopes", "globs", "git-rules", "bytes"]) {
    await page.goto(new URL(`/#${id}`, origin).href, { waitUntil: "load" });
    await page.locator(`#mono-panel-${id}`).waitFor();
    assert.equal(await visible.count(), 1, `#${id} opens more than its own panel`);
    await verifyAccessibility(page, `index.html#${id}`, { name: "desktop" });
  }
  await verifySelections(page, "scopes", [
    ["Folders by name", ["button.ts", "arrow.ts", "main.ts"]],
    ["A star in the path", ["button.ts", "arrow.ts", "server.ts"]],
    ["Star and exclude", ["button.ts", "arrow.ts", "server.ts"]],
  ]);
  await verifySelections(page, "globs", [
    ["**/*.ts", ["main.ts", "main.ts", "main.test.ts"]],
    ["src/**/*.{ts,tsx}", ["main.ts", "main.test.ts", "button.tsx"]],
    ["**/!(*.test).ts", ["main.ts", "main.ts"]],
    ["*.ts", ["main.ts"]],
  ]);
  await verifySelections(page, "git-rules", [
    ["The closest file wins", ["main.rs", "golden.log", "notes.md"]],
    ["Ignored folders stay ignored", ["keep.txt", "main.ts"]],
  ]);
  await verifySelections(page, "bytes", [
    [String.raw`caf\xE9.txt`, [String.raw`caf\xE9.txt`]],
    ["café.txt", ["café.txt"]],
  ]);
}
async function verifySelections(page, tab, choices) {
  await page.locator(`#${tab}`).click();
  const panel = page.locator(`#mono-panel-${tab}`);
  for (const [name, files] of choices) {
    await panel.getByRole("button", { name, exact: true }).click();
    assert.deepEqual(await visibleFiles(panel).allTextContents(), files, `${tab}: ${name}`);
  }
}
async function verifyChart(page) {
  const chart = page.locator("#speed");
  const rows = chart.getByRole("list").first().getByRole("listitem");
  assert.match(await rows.first().textContent(), /Ferralk.*1\.00×/);
  assert.equal(await rows.count(), 7);
  // zlob is ahead of Ferralk here, and the chart has to say so.
  await chart.getByRole("button", { name: "Search every folder", exact: true }).click();
  await chart.getByRole("button", { name: "React", exact: true }).click();
  assert.match(await rows.filter({ hasText: "zlob" }).textContent(), /0\.\d\d×/);
  await chart.getByRole("button", { name: "Match one path", exact: true }).click();
  assert.match(await rows.filter({ hasText: "globset" }).textContent(), /38\sns/);
  await verifyFiguresDialog(page, chart);
  assert.doesNotMatch(await chart.textContent(), /NaN|Infinity|undefined/);
}
async function verifyFiguresDialog(page, chart) {
  await chart.getByRole("button", { name: "Every figure", exact: true }).click();
  const figures = chart.getByRole("dialog", { name: "Every published time" });
  await figures.waitFor();
  assert.equal(await figures.locator("table").count(), 3);
  await verifyAccessibility(page, "index.html dialog", { name: "desktop" });
  await page.keyboard.press("Escape");
  await figures.waitFor({ state: "hidden" });
}
async function verifyHomepageMenu(page, origin) {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(new URL("/", origin).href, { waitUntil: "load" });
  const button = page.locator(selectors.homeMenu);
  await button.click();
  await page.locator(selectors.nav).getByRole("link", { name: "Guide", exact: true }).waitFor();
  await verifyAccessibility(page, "index.html menu", { name: "phone" });
  await page.keyboard.press("Escape");
  assert.equal(await button.getAttribute("aria-expanded"), "false", "The menu did not close");
  assert(
    await button.evaluate((element) => element === document.activeElement),
    "Menu focus was not restored",
  );
}
async function verifyNavigation(page, origin) {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(new URL("/guide/getting-started/", origin).href, { waitUntil: "load" });
  await page.getByRole("heading", { name: "Getting started", level: 1, exact: true }).waitFor();
  const menu = page.locator(selectors.menu);
  await focusMenuByKeyboard(page, menu);
  await openNavigationMenu(page, menu);
  await page.keyboard.press("Escape");
  await page.getByRole("dialog").waitFor({ state: "detached" });
  assert(
    await menu.evaluate((element) => element === document.activeElement),
    "Menu focus was not restored",
  );
  const dialog = await openNavigationMenu(page, menu);
  await dialog.getByRole("link", { name: "Using Ferralk", exact: true }).click();
  await page.waitForURL((url) => url.pathname.startsWith("/guide/usage"));
  await page.getByRole("dialog").waitFor({ state: "detached" });
  await verifyLandscape(page, origin);
}
/** Ardo's document can load before its page module hydrates the menu. */
async function openNavigationMenu(page, menu) {
  await expect
    .poll(
      async () => {
        if ((await menu.getAttribute("aria-expanded")) !== "true") {
          await menu.press("Enter");
        }
        return menu.getAttribute("aria-expanded");
      },
      { timeout: 30_000, message: "The navigation menu did not become interactive" },
    )
    .toBe("true");
  const dialog = page.getByRole("dialog");
  await dialog.waitFor({ state: "visible" });
  return dialog;
}
async function focusMenuByKeyboard(page, menu) {
  let reached = false;
  for (let i = 0; i < 40; i++) {
    await page.keyboard.press("Tab");
    if (await menu.evaluate((element) => element === document.activeElement)) {
      reached = true;
      break;
    }
  }
  assert(reached, "Keyboard navigation does not reach the menu");
}
async function verifyLandscape(page, origin) {
  await page.setViewportSize({ width: 844, height: 390 });
  await page.goto(new URL("/reference/patterns/", origin).href, { waitUntil: "load" });
  const table = page
    .locator('div[role="region"][tabindex="0"]')
    .filter({ has: page.locator("table") })
    .first();
  await table.focus();
  assert(
    await table.evaluate((element) => element === document.activeElement),
    "Markdown tables are not keyboard focusable",
  );
  const menu = page.locator(selectors.menu);
  await menu.focus();
  const dialog = await openNavigationMenu(page, menu);
  const lastLink = dialog.getByRole("link").last();
  await lastLink.focus();
  const bounds = await lastLink.boundingBox();
  assert(
    bounds && bounds.y >= 0 && bounds.y + bounds.height <= 390,
    "Landscape menu link leaves the viewport",
  );
  await page.keyboard.press("Escape");
}
async function verifySearch(page, origin) {
  for (const { path, width } of [
    { path: "/", width: 320 },
    { path: "/architecture/adr/0003-two-published-crates-no-c-abi/", width: 640 },
    { path: "/", width: 1440 },
  ]) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto(new URL(path, origin).href, { waitUntil: "load" });
    const search = page.locator(selectors.search);
    await search
      .locator("kbd")
      .first()
      .evaluate((element) => {
        element.textContent = "Ctrl";
      });
    await verifyShortcut({ page, search, path, width });
    await search.click();
    const dialog = page.getByRole("dialog");
    await dialog.locator("input").fill("consumer pattern contract");
    await dialog.locator('a[href*="/reference/patterns"]').first().waitFor();
    await page.keyboard.press("Escape");
    await dialog.waitFor({ state: "detached" });
    assert(
      await search.evaluate((element) => element === document.activeElement),
      "Search focus was not restored",
    );
  }
}
/** Shortcut hints stay readable from their first visible frame. */
async function verifyShortcut({ page, search, path, width }) {
  await search.hover();
  const shortcut = search.locator('span[aria-hidden="true"]');
  assert.equal(
    await shortcut.evaluate((element) => getComputedStyle(element).opacity),
    "1",
    "The search shortcut should appear at full contrast immediately on hover",
  );
  await verifyAccessibility(page, path, { name: `${width}px search hover` });
  const hint = await shortcut.boundingBox();
  assert(hint && hint.x >= 0 && hint.x + hint.width <= width, "Search hint leaves the viewport");
  await page.mouse.move(0, 0);
  await search.focus();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Shift+Tab");
  assert.equal(
    await shortcut.evaluate((element) => getComputedStyle(element).opacity),
    "1",
    "The search shortcut should appear at full contrast immediately on focus",
  );
  await verifyAccessibility(page, path, { name: `${width}px search focus` });
}
async function capture(page, origin) {
  await mkdir(join(tmpdir(), "ferralk-review"), { recursive: true });
  for (const [path, label] of [
    ["/", "home"],
    ["/guide/getting-started/", "guide"],
    ["/reference/patterns/", "reference"],
    ["/evidence/benchmarks/", "performance"],
  ]) {
    for (const width of [390, 1440]) {
      await page.setViewportSize({ width, height: 1000 });
      await page.goto(new URL(path, origin).href, { waitUntil: "load" });
      await page.screenshot({
        path: join(tmpdir(), `ferralk-review/${label}-${width}.png`),
        fullPage: true,
      });
    }
  }
}

async function verifyViewport({ page, pageFile, viewport, origin }) {
  await page.setViewportSize({ width: viewport.width, height: viewport.height });
  await page.goto(new URL(pagePath(pageFile), origin).href, { waitUntil: "load" });
  const layout = await page.evaluate(() => ({
    width: globalThis.document.documentElement.clientWidth,
    pageWidth: Math.max(
      globalThis.document.documentElement.scrollWidth,
      globalThis.document.body.scrollWidth,
    ),
  }));
  assert(
    layout.pageWidth <= layout.width + 1,
    `${pageFile} has horizontal page overflow at ${viewport.name} width ${viewport.width}px: ${layout.pageWidth}px`,
  );

  await verifyHeader(page, pageFile, viewport);
  await verifyAccessibility(page, pageFile, viewport);
  console.log(`Verified ${pageFile} at ${viewport.name} (${viewport.width}px).`);
}
/** The display of the first element a selector finds, or "none" when there is none. */
async function display(page, selector) {
  const element = page.locator(selector).first();
  if ((await element.count()) === 0) return "none";
  return element.evaluate((node) => getComputedStyle(node).display);
}
async function verifyHeader(page, pageFile, viewport) {
  // The Monografie header folds its links into a menu below 961px. On the
  // homepage the menu button takes them; documentation pages hide it and keep
  // Ardo's drawer, which also stands in for the guide sidebar while it is hidden.
  assert(
    await page.locator(selectors.search).isVisible(),
    "The site should keep search visible at each checked viewport",
  );
  // Documentation pages fold the header's links into Ardo's menu where Ardo's
  // sidebar folds away.
  const wide = viewport.width >= (pageFile === "index.html" ? 961 : 1024);
  const links = await display(page, ".mono-header .mono-menu");
  if (wide) assert.notEqual(links, "none", `${pageFile} hides the header links on wide screens`);
  else assert.equal(links, "none", `${pageFile} shows the header links at ${viewport.name}`);
  const homeMenu = await display(page, selectors.homeMenu);
  if (pageFile === "index.html") {
    assert.equal(homeMenu === "none", wide, `${pageFile} menu button at ${viewport.name}`);
    return;
  }
  assert.equal(homeMenu, "none", `${pageFile} shows a second menu at ${viewport.name}`);
  const drawer = await display(page, selectors.menu);
  const sidebar = await display(page, ".mono-ardo-shell .ardo-sidebar");
  assert(
    drawer !== "none" || sidebar !== "none",
    `${pageFile} offers no documentation navigation at ${viewport.name}`,
  );
}
async function verifyAccessibility(page, pageFile, viewport) {
  await page.addScriptTag({ content: axeSource });
  const results = await page.evaluate(async () =>
    globalThis.axe.run(globalThis.document, {
      runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"] },
    }),
  );
  if (results.violations.length === 0) return;
  const details = results.violations
    .map((violation) => {
      const targets = violation.nodes
        .map((node) => `  ${node.target.join(", ")}: ${node.failureSummary}`)
        .join("\n");
      return `${violation.id} (${violation.impact}): ${violation.help}\n${targets}`;
    })
    .join("\n");
  throw new Error(`Accessibility violations on ${pageFile} at ${viewport.name} width:\n${details}`);
}
