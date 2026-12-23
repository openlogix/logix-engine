// The diagram page opens, draws the design and offers Export.
import { test, expect } from "@playwright/test";
import { PAGES, hostScript, hostCalls } from "./helpers";
import * as os from "node:os";
import * as fs from "node:fs";
import * as path from "node:path";

test("the diagram page draws the design without errors", async ({ page }) => {
  const dir = path.join(PAGES, "diagram");
  const file = fs.readdirSync(dir).find((f) => f.endsWith(".html"))!;
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto("file://" + path.join(dir, file) + "?theme=light");
  await expect(page.locator("svg.logix-diagram").first()).toBeVisible();
  await expect(page.getByRole("button", { name: /Export/ })).toBeVisible();
  expect(errors).toEqual([]);
});

test("Export saves the design as a web page that opens at the zoom shown", async ({ page }) => {
  // The user's request, 2026-11-23: a live page, as the waveform page's.
  const dir = path.join(PAGES, "diagram");
  const file = fs.readdirSync(dir).find((f) => f.endsWith(".html"))!;
  await page.addInitScript(hostScript);
  await page.goto("file://" + path.join(dir, file) + "?theme=light");
  await expect(page.locator("svg.logix-diagram").first()).toBeVisible();
  await page.locator("#zoomIn").click();
  await page.locator("#zoomIn").click();
  const shown = await page.locator("svg.logix-diagram").getAttribute("viewBox");
  await page.getByRole("button", { name: /Export/ }).click();
  await page.getByRole("menuitem", { name: /Web viewer/ }).click();
  await expect.poll(async () => (await hostCalls(page)).some((c) => c[0] === "saveAs")).toBe(true);
  const [, name, mime, html] = (await hostCalls(page)).find((c) => c[0] === "saveAs")!;
  expect(name).toMatch(/^diagram-.*\.html$/);
  expect(mime).toBe("text/html");

  // The saved page, in a plain browser: the same zoom, no errors.
  const saved = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "diagram-page-")), name as string);
  fs.writeFileSync(saved, html as string);
  const other = await page.context().newPage();
  const errors: string[] = [];
  other.on("pageerror", (e) => errors.push(e.message));
  await other.goto("file://" + saved + "?theme=light");
  await expect(other.locator("svg.logix-diagram").first()).toBeVisible();
  expect(await other.locator("svg.logix-diagram").getAttribute("viewBox")).toBe(shown);
  expect(errors).toEqual([]);
});

// The user's report, 2026-12-22: the browser's find counted a match but
// didn't move the drawing to it.
test("Find moves the drawing to each name it finds, and highlights it", async ({ page }) => {
  const dir = path.join(PAGES, "diagram");
  const file = fs.readdirSync(dir).find((f) => f.endsWith(".html"))!;
  await page.goto("file://" + path.join(dir, file) + "?theme=light");
  const svg = page.locator("svg.logix-diagram");
  await expect(svg).toBeVisible();
  // Zoomed in to a corner, away from the pins.
  for (let i = 0; i < 6; i++) await page.locator("#zoomIn").click();
  const pin = await page.locator("svg [data-pin]").first().getAttribute("data-pin");
  const before = await svg.getAttribute("viewBox");
  await page.keyboard.press("ControlOrMeta+f");
  const box = page.getByLabel("Find in this module");
  await expect(box).toBeFocused();
  await page.keyboard.type(pin!.toUpperCase());
  const count = page.locator("#findCount");
  await expect(count).toHaveText(/^1 of \d+$/);
  await expect(page.locator("svg .found")).toHaveCount(1);
  await expect(page.locator("svg .found")).toBeInViewport();
  expect(await svg.getAttribute("viewBox")).not.toBe(before);
  // Every match in turn comes into view, and the last goes back to the first.
  const total = Number((await count.textContent())!.split(" of ")[1]);
  for (let i = 2; i <= total; i++) {
    await page.keyboard.press("Enter");
    await expect(count).toHaveText(`${i} of ${total}`);
    await expect(page.locator("svg .found")).toBeInViewport();
  }
  await page.keyboard.press("Enter");
  await expect(count).toHaveText(`1 of ${total}`);
  await box.fill("no such name");
  await expect(count).toHaveText("Not found");
  await expect(page.locator("svg .found")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(box).toBeHidden();
  // The button opens it as well.
  await page.getByRole("button", { name: "Find", exact: true }).click();
  await expect(box).toBeFocused();
});

// The user's report, 2026-12-23: a port's name turned red, a block's didn't,
// only its outline.
test("Find colors a found block's name as it does a port's", async ({ page }) => {
  await page.goto("file://" + path.join(PAGES, "diagram-modules", "diagram-main.html") + "?theme=light");
  const label = page.locator("svg g[data-block] .nodelabel").first();
  await expect(label).toBeVisible();
  const name = (await label.textContent())!;
  const color = (t: typeof label) => t.evaluate((el) => getComputedStyle(el).fill);
  const plain = await color(label);
  await page.keyboard.press("ControlOrMeta+f");
  const box = page.getByLabel("Find in this module");
  await box.fill(name.toUpperCase());
  await expect(page.locator("svg g[data-block].found .nodelabel.found-name").first()).toHaveText(name);
  const found = await color(page.locator("svg .found-name").first());
  expect(found).not.toBe(plain);
  // The same color as a found port's name.
  const port = page.locator("svg .portname").first();
  await box.fill((await port.textContent())!);
  for (let i = 0; i < 20 && !(await page.locator("svg text.portname.found").count()); i++) await page.keyboard.press("Enter");
  expect(await color(page.locator("svg text.portname.found"))).toBe(found);
  // Closing it leaves nothing colored.
  await page.keyboard.press("Escape");
  await expect(page.locator("svg .found, svg .found-name")).toHaveCount(0);
  expect(await color(label)).toBe(plain);
});

// A module deeper than the diagram goes (the user's request, 2026-12-21):
// why it isn't drawn, with what to do about it, not a dead end.
const deep = "file://" + path.join(PAGES, "diagram-deep", "diagram-main.html") + "?theme=light";
const IDE_FEATURES = ["saveAs", "writeDeclared", "openSource", "openUrl", "openDiagram"];

test("a module below the diagram's levels offers Back and Create diagram, in a host that can", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.addInitScript(hostScript, IDE_FEATURES);
  await page.goto(deep + "#main/mid");
  await page.locator("svg.logix-diagram g[data-block].cat-module").dblclick();
  const note = page.locator(".note");
  await expect(note.locator("h2")).toHaveText("This diagram stops above leaf");
  await expect(note.locator("p")).toHaveText(
    "It shows 1 level of modules below main. Create a diagram that starts at leaf to see inside it.",
  );
  await note.getByRole("button", { name: "Back to mid" }).click();
  await expect(page.locator("svg.logix-diagram")).toBeVisible();
  await expect(page.locator("#crumbs b")).toHaveText("mid");

  // Create: asks the host, once, and waits for it, with Cancel.
  await page.locator("svg.logix-diagram g[data-block].cat-module").dblclick();
  await note.getByRole("button", { name: "Create diagram of leaf" }).click();
  await expect(note).toContainText("Preparing the diagram of leaf…");
  await expect(note.locator("progress")).toBeVisible();
  // Shown again, this page opens at the module above.
  expect(new URL(page.url()).hash).toBe("#main/mid");
  await note.getByRole("button", { name: "Cancel" }).click();
  const calls = (await hostCalls(page)).filter((c) => /Diagram/.test(c[0] as string));
  expect(calls).toEqual([["openDiagram", "leaf"], ["cancelDiagram"]]);
  // It ended with no new page: the choices again, with the reason if any.
  const ended = (problem?: string) =>
    page.evaluate((problem) => window.postMessage({ type: "logix-diagram:prepared", problem }, "*"), problem);
  await ended();
  await expect(note.locator("h2")).toHaveText("This diagram stops above leaf");
  await expect(note.locator(".problem")).toHaveCount(0);
  expect(new URL(page.url()).hash).toBe("#main/mid/leaf");
  await note.getByRole("button", { name: "Create diagram of leaf" }).click();
  await ended("The design has errors.");
  await expect(note.locator(".problem")).toHaveText("Couldn't create the diagram of leaf. The design has errors.");
  expect(errors).toEqual([]);
});

test("without a host that can create diagrams, a module below its levels offers only Back", async ({ page }) => {
  await page.goto(deep + "&from=other#main/mid/leaf");
  const note = page.locator(".note");
  await expect(note).toContainText("To see inside leaf, make a diagram that starts at it.");
  await expect(note.getByRole("button")).toHaveText(["← Back to mid"]);
  await expect(page.locator("#from")).toHaveCount(0);
});

test("a diagram opened from another has a link back to it", async ({ page }) => {
  await page.addInitScript(hostScript, IDE_FEATURES);
  await page.goto(deep + "&from=top_one#main/mid");
  await expect(page.locator("#crumbs")).toHaveText("← Diagram of top_one|main›mid");
  await page.locator("#from").click();
  expect((await hostCalls(page)).pop()).toEqual(["openDiagram", "top_one"]);
  await expect(page.locator(".note")).toContainText("Preparing the diagram of top_one…");
  // It couldn't: the drawing again, with the reason.
  await page.evaluate(() => window.postMessage({ type: "logix-diagram:prepared", problem: "It's busy." }, "*"));
  await expect(page.locator(".toast")).toHaveText("Couldn't create the diagram of top_one. It's busy.");
  await expect(page.locator("svg.logix-diagram")).toBeVisible();
});

test("in a saved web page, a module below its levels says so and offers only Back", async ({ page }) => {
  await page.addInitScript(hostScript, IDE_FEATURES);
  await page.goto(deep + "#main/mid/leaf");
  await page.getByRole("button", { name: /Export/ }).click();
  await page.getByRole("menuitem", { name: /Web viewer/ }).click();
  await expect.poll(async () => (await hostCalls(page)).some((c) => c[0] === "saveAs")).toBe(true);
  const [, name, , html] = (await hostCalls(page)).find((c) => c[0] === "saveAs")!;
  const saved = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "diagram-page-")), name as string);
  fs.writeFileSync(saved, html as string);
  const other = await (await page.context().browser()!.newContext()).newPage();
  await other.goto("file://" + saved);
  const note = other.locator(".note");
  await expect(note.locator("p")).toHaveText(
    "This web page shows 1 level of modules below main, so leaf isn't drawn in it.",
  );
  await expect(note.getByRole("button")).toHaveText(["← Back to mid"]);
  await note.getByRole("button").click();
  await expect(other.locator("svg.logix-diagram")).toBeVisible();
});
