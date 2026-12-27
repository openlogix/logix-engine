// The page contract (docs/tool-api.md, Logix Viewer): both pages ask their
// host through window.logixHost, the one way for a host's own window (the
// user's decision, 2026-11-22).
import { test, expect, type Page } from "@playwright/test";
import { open, row, hostCalls, hostScript, showSignal, PAGES, VIEWER_FEATURES } from "./helpers";
import * as fs from "node:fs";
import * as path from "node:path";

test("the waveform page saves the view with writeDeclared, as the .view file's text", async ({ page }) => {
  await open(page, "plain");
  await row(page, "led_on").click({ button: "right" });
  await page.locator('.ctx [data-color="3"]').click();
  await expect.poll(async () => (await hostCalls(page)).filter((c) => c[0] === "writeDeclared").length).toBeGreaterThan(0);
  const [, id, text] = (await hostCalls(page)).filter((c) => c[0] === "writeDeclared").pop()!;
  expect(id).toBe("view");
  expect((text as string).endsWith("\n")).toBe(true);
  expect(JSON.parse(text as string).version).toBe(1);
});

test("the waveform page opens a signal's declaration with openSource", async ({ page }) => {
  await open(page, "plain");
  await row(page, "led_on").dblclick();
  const call = (await hostCalls(page)).find((c) => c[0] === "openSource");
  expect(call?.[1]).toBe("morse_tb.v");
  expect(Number(call?.[2])).toBeGreaterThan(0);
});

test("double-clicking a signal's wave opens its declaration too", async ({ page }) => {
  await open(page, "plain");
  const r = (await row(page, "led_on").boundingBox())!;
  const w = (await page.locator("#waves").boundingBox())!;
  await page.mouse.dblclick(w.x + w.width / 2, r.y + r.height / 2);
  const call = (await hostCalls(page)).find((c) => c[0] === "openSource");
  expect(call?.[1]).toBe("morse_tb.v");
});

test("double-clicking a design signal says its place isn't known, and opens nothing", async ({ page }) => {
  await open(page, "plain");
  await showSignal(page, "dut", "pattern");
  await row(page, "pattern").dblclick();
  await expect(page.locator("#toast")).toContainText("isn't known");
  expect((await hostCalls(page)).some((c) => c[0] === "openSource")).toBe(false);
});

test("a waveform opened without its testbench says so on a double-click, and opens nothing", async ({ page }) => {
  await open(page, "no-testbench");
  await row(page, "led_on").dblclick();
  await expect(page.locator("#toast")).toContainText("opened without its testbench");
  expect((await hostCalls(page)).some((c) => c[0] === "openSource")).toBe(false);
});

test("the help list fits a short window and scrolls to its last line", async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 320 });
  await open(page, "plain");
  await page.locator("#helpBtn").click();
  const pop = page.locator(".pop");
  const box = (await pop.boundingBox())!;
  expect(box.y).toBeGreaterThanOrEqual(0);
  expect(box.y + box.height).toBeLessThanOrEqual(320);
  const last = pop.locator(".keys span").last();
  await last.scrollIntoViewIfNeeded();
  await expect(last).toBeInViewport();
  expect(await pop.evaluate((e) => e.scrollHeight > e.clientHeight)).toBe(true);
});

test("a testbench signal's place is in its hover boxes", async ({ page }) => {
  await open(page, "plain", VIEWER_FEATURES);
  expect(await row(page, "led_on").getAttribute("title")).toMatch(/^morse_tb\.led_on\nDeclared in morse_tb\.v, line \d+$/);
  const r = (await row(page, "led_on").boundingBox())!;
  const w = (await page.locator("#waves").boundingBox())!;
  await page.mouse.move(w.x + w.width / 2, r.y + r.height / 2);
  await expect(page.locator("#tip")).toContainText("Declared in morse_tb.v, line");
  // A design signal has no known place: its hover box has none.
  await showSignal(page, "dut", "pattern");
  expect(await row(page, "pattern").getAttribute("title")).toBe("morse_tb.dut.pattern");
});

test("in Logix Viewer, with no openSource, double-clicking a signal opens nothing and shows no message", async ({ page }) => {
  await open(page, "plain", VIEWER_FEATURES);
  await row(page, "led_on").dblclick();
  await showSignal(page, "dut", "pattern");
  await row(page, "pattern").dblclick();
  await expect(page.locator("#toast")).toBeHidden();
  expect((await hostCalls(page)).some((c) => c[0] === "openSource")).toBe(false);
});

test("the waveform page saves an image with saveAs", async ({ page }) => {
  await open(page, "plain");
  await page.locator("#imageBtn").click();
  await page.getByRole("menuitem", { name: /SVG/ }).first().click();
  await expect.poll(async () => (await hostCalls(page)).some((c) => c[0] === "saveAs")).toBe(true);
  const [, name, mime] = (await hostCalls(page)).find((c) => c[0] === "saveAs")!;
  expect(name).toMatch(/\.svg$/);
  expect(mime).toBe("image/svg+xml");
});

test("the diagram page opens a block's source with openSource, and saves images with saveAs", async ({ page }) => {
  const dir = path.join(PAGES, "diagram");
  const file = fs.readdirSync(dir).find((f) => f.endsWith(".html"))!;
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.addInitScript(hostScript);
  await page.goto("file://" + path.join(dir, file) + "?theme=light");
  // Hosted: the module's "Go to source" shows, and goes through the host.
  await page.locator("#source").click();
  const open_ = (await hostCalls(page)).find((c) => c[0] === "openSource");
  expect(open_?.[1]).toBe("main.v");
  await page.getByRole("button", { name: /Export/ }).click();
  await page.getByRole("menuitem", { name: /SVG/ }).first().click();
  await expect.poll(async () => (await hostCalls(page)).some((c) => c[0] === "saveAs")).toBe(true);
  // Plain colors, no CSS variables: older librsvg, as Ubuntu 22.04's image
  // viewer uses, drops var() rules and showed a blank picture (2026-11-23),
  const [, , mime, svg] = (await hostCalls(page)).find((c) => c[0] === "saveAs")!;
  expect(mime).toBe("image/svg+xml");
  // and each shape's paint as attributes, with no stylesheet: Inkscape
  // showed a blank canvas on macOS too.
  expect(svg as string).not.toContain("var(");
  expect(svg as string).not.toContain("<style");
  expect(svg as string).toMatch(/<rect[^>]*class="body"[^>]*fill="rgb\(/);
  // As big as on screen: it fills the drawing's box in one direction
  // (apps showed it small at its units' size, 2026-11-23).
  const box = (await page.locator("svg.logix-diagram").boundingBox())!;
  const [w, h] = [/ width="(\d+)"/, / height="(\d+)"/].map((r) => Number((svg as string).match(r)![1]));
  expect(Math.abs(w - box.width) <= 2 || Math.abs(h - box.height) <= 2).toBe(true);
  expect(errors).toEqual([]);
});

test("in a host that opens sources, double-clicking a diagram block opens no source: only Go to source does", async ({ page }) => {
  const dir = path.join(PAGES, "diagram");
  const file = fs.readdirSync(dir).find((f) => f.endsWith(".html"))!;
  await page.addInitScript(hostScript);
  await page.goto("file://" + path.join(dir, file) + "?theme=light");
  await expect(page.locator("svg.logix-diagram")).toBeVisible();
  // A block that isn't a module, with a place in the source.
  const block = page.locator("svg.logix-diagram g[data-block]:not(.cat-module)").first();
  const b = (await block.boundingBox())!;
  await page.mouse.dblclick(b.x + b.width / 2, b.y + b.height / 2);
  await page.waitForTimeout(200);
  expect((await hostCalls(page)).some((c) => c[0] === "openSource")).toBe(false);
  await page.locator("#helpBtn").click();
  await expect(page.locator(".help")).not.toContainText("Double-click a block");
  await expect(page.locator(".help")).toContainText("Go to source");
});

test("the diagram's module path has clear room before the zoom buttons", async ({ page }) => {
  const dir = path.join(PAGES, "diagram");
  const file = fs.readdirSync(dir).find((f) => f.endsWith(".html"))!;
  await page.goto("file://" + path.join(dir, file) + "?theme=light");
  await expect(page.locator("svg.logix-diagram")).toBeVisible();
  const crumbs = (await page.locator("#crumbs").boundingBox())!;
  const zoom = (await page.locator("#zoomOut").boundingBox())!;
  expect(zoom.x - (crumbs.x + crumbs.width)).toBeGreaterThanOrEqual(30);
});

test("the diagram's Go to source is right of Fit", async ({ page }) => {
  const dir = path.join(PAGES, "diagram");
  const file = fs.readdirSync(dir).find((f) => f.endsWith(".html"))!;
  await page.addInitScript(hostScript);
  await page.goto("file://" + path.join(dir, file) + "?theme=light");
  await expect(page.locator("#source")).toBeVisible();
  const fit = (await page.locator("#fit").boundingBox())!;
  const source = (await page.locator("#source").boundingBox())!;
  expect(source.x).toBeGreaterThan(fit.x + fit.width);
  expect(Math.abs(source.y + source.height / 2 - (fit.y + fit.height / 2))).toBeLessThan(4);
});

test("in Logix Viewer, with no openSource, the diagram offers no source: its places are in the hover boxes", async ({ page }) => {
  const dir = path.join(PAGES, "diagram");
  const file = fs.readdirSync(dir).find((f) => f.endsWith(".html"))!;
  await page.addInitScript(hostScript, VIEWER_FEATURES);
  await page.goto("file://" + path.join(dir, file) + "?theme=light");
  await expect(page.locator("svg.logix-diagram")).toBeVisible();
  await expect(page.locator("#source")).toBeHidden();
  await page.locator("#helpBtn").click();
  await expect(page.locator(".help")).toBeVisible();
  await expect(page.locator(".help")).not.toContainText("Double-click a block");
  expect((await hostCalls(page)).some((c) => c[0] === "openSource")).toBe(false);
});

// Right-click (the user's request, 2026-12-20): never the browser's menu;
// a module offers Expand and Go to source, another block Go to source, and
// the background nothing. Without openSource, only Expand.
/** The middle of an element's width, `dy` down its height, from the page:
 *  Playwright's boundingBox is off for text in an SVG. */
async function pointIn(page: import("@playwright/test").Page, selector: string, dy = 0.5) {
  return page.locator(selector).first().evaluate((el, dy) => {
    const b = el.getBoundingClientRect();
    return [b.left + b.width / 2, b.top + b.height * dy];
  }, dy);
}
async function rightClick(page: import("@playwright/test").Page, selector: string) {
  const [x, y] = await pointIn(page, selector);
  await page.mouse.click(x, y, { button: "right" });
}
/** blinky's diagram ("diagram"), or blinky with its counter in a submodule
 * ("diagram-modules"; tests/diagram.rs). */
async function openDiagram(page: import("@playwright/test").Page, which: string, features?: string[]) {
  const dir = path.join(PAGES, which);
  const file = fs.readdirSync(dir).find((f) => f.endsWith(".html"))!;
  await page.addInitScript(hostScript, features);
  // Notes whether the last right-click's browser menu was turned off.
  await page.addInitScript(() => window.addEventListener("contextmenu", (e) => { (window as any).lastPrevented = e.defaultPrevented; }));
  await page.goto("file://" + path.join(dir, file) + "?theme=light");
  await expect(page.locator("svg.logix-diagram")).toBeVisible();
}
const MODULE = "svg.logix-diagram g[data-block].cat-module";
const OTHER = "svg.logix-diagram g[data-block].cat-reg";

test("right-clicking the diagram's background shows no menu, not even the browser's", async ({ page }) => {
  await openDiagram(page, "diagram-modules");
  const c = (await page.locator("#canvas").boundingBox())!;
  await page.mouse.click(c.x + 4, c.y + c.height - 4, { button: "right" });
  expect(await page.evaluate(() => (window as any).lastPrevented)).toBe(true);
  await expect(page.locator(".ctx")).toHaveCount(0);
});

test("right-clicking a module offers Expand and Go to source", async ({ page }) => {
  await openDiagram(page, "diagram-modules");
  await rightClick(page, MODULE);
  expect(await page.evaluate(() => (window as any).lastPrevented)).toBe(true);
  await expect(page.locator(".ctx .it")).toHaveText(["Expand", "Go to source", "Copy name (blink)", "Copy instance name (led)"]);
  await page.locator(".ctx .it", { hasText: "Go to source" }).click();
  await expect(page.locator(".ctx")).toHaveCount(0);
  expect((await hostCalls(page)).some((c) => c[0] === "openSource")).toBe(true);
  const before = await page.locator("#crumbs").textContent();
  await rightClick(page, MODULE);
  await page.locator(".ctx .it", { hasText: "Expand" }).click();
  await expect(page.locator("#crumbs")).not.toHaveText(before!);
});

test("right-clicking another block offers Go to source, which opens its line", async ({ page }) => {
  await openDiagram(page, "diagram");
  await rightClick(page, OTHER);
  await expect(page.locator(".ctx .it")).toHaveText(["Go to source", /^Copy name \((LED0|count)\)$/]);
  await page.locator(".ctx .it", { hasText: "Go to source" }).click();
  const call = (await hostCalls(page)).find((c) => c[0] === "openSource");
  expect(call).toBeTruthy();
  expect(typeof call![2]).toBe("number");
});

test("in Logix Viewer, with no openSource, a module offers Expand and its names, no source", async ({ page }) => {
  await openDiagram(page, "diagram-modules", VIEWER_FEATURES);
  await rightClick(page, MODULE);
  await expect(page.locator(".ctx .it")).toHaveText(["Expand", "Copy name (blink)", "Copy instance name (led)"]);
});

test("in Logix Viewer, with no openSource, another block offers only its name", async ({ page }) => {
  await openDiagram(page, "diagram", VIEWER_FEATURES);
  await rightClick(page, OTHER);
  expect(await page.evaluate(() => (window as any).lastPrevented)).toBe(true);
  await expect(page.locator(".ctx .it")).toHaveText([/^Copy name \((LED0|count)\)$/]);
});

// The user's request, 2026-12-23.
// Also between a letter's strokes, where WebKit on Linux and Windows doesn't
// find the text: here with text that's never found.
for (const missed of [false, true])
test(`right-click copies the name of a module, its instance, a port, a pin and a signal${missed ? ", between the letters' strokes too" : ""}`, async ({ page }) => {
  await openDiagram(page, "diagram-modules");
  if (missed) await page.addStyleTag({ content: "svg.logix-diagram text { pointer-events: none !important; }" });
  await page.evaluate(() => {
    const w = window as any;
    w.copied = [];
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (t: string) => void w.copied.push(t) } });
  });
  const copied = () => page.evaluate(() => (window as any).copied as string[]);
  const copy = async (item: string) => {
    await page.locator(".ctx .it", { hasText: item }).click();
    await expect(page.locator(".ctx")).toHaveCount(0);
  };
  await rightClick(page, MODULE);
  await copy("Copy name");
  await expect(page.locator(".toast")).toHaveText("Copied blink");
  await rightClick(page, MODULE);
  await copy("Copy instance name");
  await rightClick(page, `${MODULE} .portname`);
  await expect(page.locator(".ctx .it", { hasText: "instance" })).toHaveCount(0);
  await copy("Copy name");
  await rightClick(page, "svg [data-pin]");
  await copy("Copy name");
  // The block's own name, above it: the block's menu.
  await rightClick(page, `${MODULE} .nodelabel`);
  await expect(page.locator(".ctx .it", { hasText: "Expand" })).toHaveCount(1);
  await page.keyboard.press("Escape");
  // A wire: at its middle.
  const at = await page.locator("svg .wire").first().evaluate((w: SVGPathElement) => {
    const p = w.getPointAtLength(w.getTotalLength() / 2).matrixTransform(w.getScreenCTM()!);
    return { x: p.x, y: p.y };
  });
  await page.mouse.click(at.x, at.y, { button: "right" });
  await copy("Copy name");
  const names = await copied();
  expect(names.slice(0, 2)).toEqual(["blink", "led"]);
  expect(names).toHaveLength(5);
  for (const n of names.slice(2)) expect(["CLK", "LED0"]).toContain(n);
});

// The user's request, 2026-12-23: hovering lights the name that Copy name
// would copy, and only it.
test("hovering a block, a port or a pin highlights its name", async ({ page }) => {
  await openDiagram(page, "diagram-modules");
  const lit = page.locator("svg text.hlName");
  const hoverOn = async (selector: string, dy = 0.5) => {
    const [x, y] = await pointIn(page, selector, dy);
    await page.mouse.move(x, y);
  };
  const title = page.locator("#pop .title");
  // The module, by its box (between its ports' names) or its name.
  await hoverOn(`${MODULE} > .body`, 0.15);
  await expect(lit).toHaveText(["blink"]);
  await hoverOn(`${MODULE} .nodelabel`);
  await expect(lit).toHaveText(["blink"]);
  // A port, by its name or its square: its name alone, and the port's details.
  const port = (await page.locator(`${MODULE} .portname`).first().textContent())!;
  await hoverOn(`${MODULE} .portname`);
  await expect(lit).toHaveText([port]);
  await expect(title).toHaveText(port);
  await expect(page.locator(`svg .portbox[data-port="${port}"].hl`)).toHaveCount(1);
  await hoverOn(`svg .portbox[data-block][data-port="${port}"]`);
  await expect(lit).toHaveText([port]);
  const pin = (await page.locator("svg [data-pin]").first().getAttribute("data-pin"))!;
  await hoverOn("svg [data-pin]");
  await expect(lit).toHaveText([pin]);
  // In the highlight's color, and off again when the pointer leaves.
  const fill = () => page.locator("svg [data-pin] text").first().evaluate((el) => getComputedStyle(el).fill);
  const on = await fill();
  await page.mouse.move(2, 2);
  await expect(lit).toHaveCount(0);
  expect(await fill()).not.toBe(on);
});

// Up (the user's request, 2026-12-20): one module up, from anywhere in the
// drawing, its background too; never at the top module.
test("right-click Up goes one module up, only below the top module", async ({ page }) => {
  await openDiagram(page, "diagram-modules");
  const c = (await page.locator("#canvas").boundingBox())!;
  const background = () => page.mouse.click(c.x + 4, c.y + c.height - 4, { button: "right" });
  // At the top: a module has no Up, and the background no menu.
  await rightClick(page, MODULE);
  await expect(page.locator(".ctx .it")).toHaveText(["Expand", "Go to source", "Copy name (blink)", "Copy instance name (led)"]);
  await page.keyboard.press("Escape");
  await background();
  await expect(page.locator(".ctx")).toHaveCount(0);
  // Below it: Up on the background and on a block.
  const top = await page.locator("#crumbs").textContent();
  await rightClick(page, MODULE);
  await page.locator(".ctx .it", { hasText: "Expand" }).click();
  await expect(page.locator("#crumbs")).not.toHaveText(top!);
  await background();
  await expect(page.locator(".ctx .it")).toHaveText(["Up"]);
  await page.keyboard.press("Escape");
  await rightClick(page, "svg.logix-diagram g[data-block]");
  await expect(page.locator(".ctx .it").last()).toHaveText("Up");
  await page.locator(".ctx .it", { hasText: "Up" }).click();
  await expect(page.locator("#crumbs")).toHaveText(top!);
});

// openHelp: the host's own documentation of the window. Pages offer it only
// to a host that lists it.
const helpHost = (features: string[]) =>
  `window.__help = 0; window.logixHost = { version: 1, features: ${JSON.stringify(features)}, openHelp: () => { window.__help++; } };`;
const helpCalls = (page: Page) => page.evaluate(() => (window as unknown as { __help: number }).__help);
const diagramFile = () => {
  const dir = path.join(PAGES, "diagram");
  return path.join(dir, fs.readdirSync(dir).find((f) => f.endsWith(".html"))!);
};

for (const [name, file, box] of [
  ["waveform", () => path.join(PAGES, "plain.html"), ".pop"],
  ["diagram", diagramFile, ".help"],
] as const) {
  test(`the ${name} page's help opens the host's documentation, when it has one`, async ({ page }) => {
    await page.addInitScript(helpHost(["openHelp"]));
    await page.goto("file://" + file() + "?theme=light");
    await expect(page.locator("#helpBtn")).toHaveAttribute("title", "Help: keyboard, mouse and documentation");
    await page.locator("#helpBtn").click();
    await page.locator(box).getByRole("button", { name: "Documentation" }).click();
    expect(await helpCalls(page)).toBe(1);
    await expect(page.locator(box)).toHaveCount(0);
  });

  test(`the ${name} page's help has no documentation in a host without it`, async ({ page }) => {
    await page.addInitScript(helpHost([]));
    await page.goto("file://" + file() + "?theme=light");
    await expect(page.locator("#helpBtn")).toHaveAttribute("title", "Help: keyboard and mouse");
    await page.locator("#helpBtn").click();
    await expect(page.locator(box)).toContainText("Keyboard and mouse");
    await expect(page.locator(box).getByRole("button", { name: "Documentation" })).toHaveCount(0);
  });
}

test("the debug panel's ? opens the host's documentation, and shows only when it has one", async ({ page }) => {
  const panel = "file://" + path.join(__dirname, "../../src/debug/panel.html");
  await page.goto(panel);
  await expect(page.locator("#help")).toBeHidden();
  await page.addInitScript(helpHost(["openHelp"]));
  await page.goto(panel);
  await page.getByRole("button", { name: "Help" }).click();
  expect(await helpCalls(page)).toBe(1);
});
