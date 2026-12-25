// Zooming and moving along in time on the time ruler, as on the waves (the
// user's request, 2026-12-22). A click there still places the cursor.
import { test, expect, type Page } from "@playwright/test";
import * as fs from "node:fs";
import * as path from "node:path";
import { PAGES, hostCalls, open } from "./helpers";

type View = { start: number; end: number; cursor: number | null; marker: number | null };
const span = (v: View) => v.end - v.start;
/** Not zoomed; the saved ends are rounded to whole time steps. */
const sameSpan = (a: View, b: View) => expect(Math.abs(span(a) - span(b))).toBeLessThanOrEqual(1);

/** The view the page last saved to its host: after a gesture has been
 * recorded, a wheel's 450 ms after it pauses. */
async function view(page: Page): Promise<View> {
  await page.waitForTimeout(600);
  const saved = (await hostCalls(page)).filter((c) => c[0] === "writeDeclared" && c[1] === "view");
  const v = JSON.parse(saved[saved.length - 1][2] as string);
  return { start: v.view.from, end: v.view.to, cursor: v.cursor ?? null, marker: v.marker ?? null };
}

/** Opens the page zoomed in on the middle half of the run, and returns the ruler's box. */
async function zoomedIn(page: Page) {
  await open(page, "plain");
  await page.locator("#zoomIn").click();
  return (await page.locator("#ruler").boundingBox())!;
}

test("the wheel over the time ruler zooms around the pointer, and is one step to undo", async ({ page }) => {
  const box = await zoomedIn(page);
  const before = await view(page);
  await page.mouse.move(box.x + box.width / 4, box.y + box.height / 2);
  await page.mouse.wheel(0, -100);
  await page.mouse.wheel(0, -100);
  expect(span(await view(page))).toBeLessThan(span(before) * 0.8);
  const after = await view(page);
  // The time under the pointer stays there.
  const at = (v: View) => v.start + span(v) / 4;
  expect(Math.abs(at(after) - at(before))).toBeLessThan(span(before) * 0.01);
  await page.mouse.wheel(0, 100);
  expect(span(await view(page))).toBeGreaterThan(span(after));
  // Each whole zoom, up to its pause, is one step.
  await page.locator("#undoBtn").click();
  expect(await view(page)).toEqual(after);
  await page.locator("#undoBtn").click();
  expect(await view(page)).toEqual(before);
});

test("a pinch over the time ruler zooms, a sideways swipe or Shift+wheel moves along", async ({ page }) => {
  const box = await zoomedIn(page);
  const before = await view(page);
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.wheel(100, 0);
  expect((await view(page)).start).toBeGreaterThan(before.start);
  const swiped = await view(page);
  sameSpan(swiped, before);
  await page.keyboard.down("Shift");
  await page.mouse.wheel(0, 100);
  await page.keyboard.up("Shift");
  expect((await view(page)).start).toBeGreaterThan(swiped.start);
  // The browser sends a pinch as Ctrl+wheel.
  const moved = await view(page);
  sameSpan(moved, before);
  await page.locator("#ruler").dispatchEvent("wheel", { deltaY: -40, ctrlKey: true, clientX: box.x + box.width / 2, clientY: box.y + 5 });
  expect(span(await view(page))).toBeLessThan(span(before) * 0.8);
});

test("dragging the time ruler moves along in time and leaves the cursor and marker", async ({ page }) => {
  const box = await zoomedIn(page);
  const y = box.y + box.height / 2;
  await page.mouse.click(box.x + box.width / 2, y);
  const before = await view(page);
  expect(before.cursor).not.toBeNull();
  await page.mouse.move(box.x + box.width / 2, y);
  await page.mouse.down();
  // Past the ruler's edge too: the drag goes on.
  await page.mouse.move(box.x + box.width / 4, y + 100, { steps: 5 });
  await page.mouse.up();
  const after = await view(page);
  expect(Math.abs(after.start - before.start - span(before) / 4)).toBeLessThan(span(before) * 0.01);
  sameSpan(after, before);
  expect([after.cursor, after.marker]).toEqual([before.cursor, before.marker]);
  // The drag is over: moving the mouse does nothing more.
  await page.mouse.move(box.x + box.width / 2, y);
  expect((await view(page)).start).toBe(after.start);
  // One step to undo.
  await page.locator("#undoBtn").click();
  expect((await view(page)).start).toBe(before.start);
});

test("a click on the time ruler places the cursor, Shift+click the marker, also after a drag", async ({ page }) => {
  const box = await zoomedIn(page);
  const y = box.y + box.height / 2;
  await page.mouse.move(box.x + box.width / 2, y);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2 + 40, y, { steps: 3 });
  await page.mouse.up();
  expect((await view(page)).cursor).toBeNull();
  const v = await view(page);
  const near = (t: number | null, part: number) =>
    expect(Math.abs((t ?? -1) - (v.start + span(v) * part))).toBeLessThan(span(v) * 0.01);
  await page.mouse.click(box.x + box.width / 4, y);
  near((await view(page)).cursor, 0.25);
  await page.keyboard.down("Shift");
  await page.mouse.click(box.x + box.width * 0.75, y);
  await page.keyboard.up("Shift");
  const end = await view(page);
  near(end.marker, 0.75);
  near(end.cursor, 0.25);
  expect(end.start).toBe(v.start);
});

/** Records the ruler's labels as they're drawn; the returned function gives the last drawing's, left to right. */
async function rulerLabels(page: Page) {
  await page.addInitScript(() => {
    const w = window as unknown as { __labels: { text: string; x: number; end: number }[] };
    w.__labels = [];
    const proto = CanvasRenderingContext2D.prototype;
    const fillRect = proto.fillRect, fillText = proto.fillText;
    // The ruler's drawing starts by clearing it.
    proto.fillRect = function (x, y, width, height) {
      if (this.canvas.id === "ruler" && x === 0 && y === 0) w.__labels = [];
      return fillRect.call(this, x, y, width, height);
    };
    proto.fillText = function (text, x, y) {
      if (this.canvas.id === "ruler") w.__labels.push({ text, x, end: x + this.measureText(text).width });
      return fillText.call(this, text, x, y);
    };
  });
  return () => page.evaluate(() =>
    [...(window as unknown as { __labels: { text: string; x: number; end: number }[] }).__labels].sort((a, b) => a.x - b.x));
}

test("a clock with large gaps has the edges around them labeled too, and no labels overlap", async ({ page }) => {
  const labels = await rulerLabels(page);
  // led_on as a strobe: four pulses, a gap, one alone, a gap, four more.
  const plain = fs.readFileSync(path.join(PAGES, "plain.html"), "utf8");
  const edges = "function risingEdges(v) {";
  expect(plain).toContain(edges);
  const strobe = "[.1, .12, .14, .16, .3, .6, .62, .64, .66].map((f) => Math.round(f * S.wave.end))";
  fs.writeFileSync(path.join(PAGES, "strobe.html"), plain.replace(edges, `${edges} if (v.name === "led_on") return ${strobe};`));
  const { errors } = await open(page, "strobe");
  await page.locator("#tbCycles").click();
  // A steady clock: round numbers only, evenly apart.
  const steady = (await labels()).map((l) => Number(l.text.replace(/,/g, "")));
  expect(steady.length).toBeGreaterThan(2);
  expect(new Set(steady.slice(1).map((n, i) => n - steady[i])).size).toBe(1);
  await page.locator("#clockPick").click();
  await page.getByRole("menuitem", { name: /Other signals/ }).click();
  await page.getByRole("menuitem", { name: /^led_on/ }).click();
  const drawn = await labels();
  // The edges on both sides of each gap, and none made up inside one.
  expect(drawn.map((l) => l.text)).toEqual(["0", "3", "4", "5", "8"]);
  for (let i = 1; i < drawn.length; i++) expect(drawn[i].x).toBeGreaterThan(drawn[i - 1].end);
  expect(errors).toEqual([]);
});
