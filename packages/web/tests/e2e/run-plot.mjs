import { control } from './chrome-controls.mjs';
// WP-40 (LT-12): the plot of a run's values and the flow's slider share one
// cursor, on a run that is still arriving and on a recorded one.
import { chromium } from "playwright";
import fs from "node:fs";
const S = process.env.M1_SHOTS ?? ".";
const PORT = process.env.PORT ?? 8080, ROOT = process.env.M1_ROOT;
const block = (id, x) => ({ id, kind: "lux/input", x, y: 160, params: {} });
fs.writeFileSync(`${ROOT}/chain.flow.json`, JSON.stringify({ version: 1, blocks: [block("x", 120), block("y", 360)], wires: [] }));
// Ten steps, then it waits for a file: the test decides when it ends.
const go = `${ROOT}/go.txt`;
fs.rmSync(go, { force: true });
const say = (m) => `echo '${JSON.stringify(m)}'`;
const lines = [say({ moonkale: "start", v: 1, kind: "example", title: "A curve", params: {} })];
for (let n = 1; n <= 10; n++) lines.push(say({ moonkale: "step", n, scalars: { free_energy: 100 / n }, nodes: { x: { mean: n, var: 4 } } }));
lines.push(`while [ ! -f go.txt ]; do sleep 0.1; done`, say({ moonkale: "step", n: 11, scalars: { free_energy: 9 }, nodes: { x: { mean: 11, var: 4 } } }), say({ moonkale: "end", ok: true }));
fs.writeFileSync(`${ROOT}/curve.sh`, lines.join("\n") + "\n");
const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1600, height: 900 } });
const logs = [];
page.on("console", (m) => { const t = m.text(); if (!t.includes("session[")) logs.push(`[${m.type()}] ${t.slice(0, 300)}`); });
const step = async (n, f) => { process.stdout.write(`- ${n} … `); await f(); console.log("ok"); };
const equal = (a, b, what) => { if (a !== b) throw new Error(`${what}: ${JSON.stringify(a)}, not ${JSON.stringify(b)}`); };
const plot = ".mk-run-plot";
const bar = () => page.$eval(".mk-flow-run", (e) => `${e.dataset.state} ${e.dataset.step}`);
const plotAt = (n, follows) => page.waitForFunction(({ n, follows }) => {
  const e = document.querySelector(".mk-run-plot");
  return e?.dataset.step === `${n}` && e.dataset.follows === `${follows}`;
}, { n, follows }, { timeout: 15000 });
const barAt = (n) => page.waitForFunction((n) => document.querySelector(".mk-flow-run")?.dataset.step === `${n}`, n, { timeout: 15000 });
const shows = (text) => page.waitForFunction((text) => document.querySelector('.mk-flow-run-value[data-block="x"]')?.textContent === text, text, { timeout: 15000 });
try {
  await step("open a flow, run a program that sends values", async () => {
    await page.goto(`http://127.0.0.1:${PORT}/`, { waitUntil: "networkidle" });
    await page.waitForSelector(".wb-workspace");
    await control(page, 'click', ".mk-explorer-open button[type=submit]");
    await page.waitForFunction(() => document.querySelector(".wb-status-bar").textContent.includes("index:"), null, { timeout: 30000 });
    await control(page, 'click', "#mk-rail-extensions");
    await page.waitForSelector(".mk-settings-ext");
    for (const name of ['Flow editor', 'Lux.jl library']) {
      await control(page, 'click', `.mk-settings-ext:has(.mk-settings-ext-name:text-is('${name}')) > label input`);
    }
    await page.waitForTimeout(1000);
    if (!(await page.isVisible(".mk-explorer"))) await control(page, 'click', "#mk-rail-explorer");
    await page.locator(".mk-tree-file").filter({ hasText: "chain.flow.json" }).click();
    await page.waitForFunction(() => document.querySelector(".mk-flow-status")?.dataset.blocks === "2", null, { timeout: 20000 });
    await control(page, 'click', ".mk-menu-button:has-text('View')");
    await control(page, 'click', ".mk-menu-item:has-text('New Terminal')");
    await page.waitForFunction(() => document.querySelector(".xterm-rows")?.textContent.trim().length > 0, null, { timeout: 20000 });
    await control(page, 'click', ".mk-term-session");
    await page.keyboard.type("sh curve.sh\n");
    await shows("10.00 ± 2.000");
  });
  await step("the plot opens from the palette and stands beside the flow", async () => {
    await control(page, 'click', ".wb-status-bar");
    await page.keyboard.press("Control+Shift+P");
    await page.waitForSelector(".mk-palette-input", { timeout: 10000 });
    await page.type(".mk-palette-input", "Plot a run");
    await page.waitForFunction(() => document.querySelector(".mk-palette-item")?.dataset.key === "plot.run", null, { timeout: 5000 });
    await page.keyboard.press("Enter");
    await page.waitForSelector(plot, { timeout: 15000 });
    // Drag its tab to the right edge of its tile → split.
    const tab = page.locator(".wb-tab", { hasText: "Run plot" }).first();
    const tile = page.locator(".wb-tile").filter({ has: page.locator(plot) }).first();
    const tb = await tab.boundingBox(), tl = await tile.boundingBox();
    await page.mouse.move(tb.x + tb.width / 2, tb.y + tb.height / 2);
    await page.mouse.down();
    await page.mouse.move(tb.x + 40, tb.y + 40, { steps: 5 });
    await page.mouse.move(tl.x + tl.width - 20, tl.y + tl.height / 2, { steps: 15 });
    await page.mouse.up();
    // The flow's tab again, in the tile the plot left.
    await page.locator(".wb-tab", { hasText: "chain.flow" }).first().click();
    await page.waitForFunction(() => {
      const seen = (s) => document.querySelector(s)?.getBoundingClientRect().width > 0;
      return seen(".mk-run-plot-canvas") && seen(".mk-flow-run-step");
    }, null, { timeout: 15000 });
    await plotAt(10, true);
    equal(await page.locator(`${plot} .mk-run-plot-value`).inputValue(), "free_energy", "the value plotted");
    await page.screenshot({ path: `${S}/run-plot.png` });
  });
  await step("the flow's slider moves the plot's cursor", async () => {
    await page.locator(".mk-flow-run-step").fill("4");
    await plotAt(4, false);
    if (!(await page.textContent(`${plot} .mk-run-plot-at`)).includes("free_energy 25.00")) throw new Error("the plot does not say the value of step 4");
  });
  await step("the plot's keys and pointer move the flow", async () => {
    const canvas = page.locator(".mk-run-plot-canvas");
    await canvas.press("ArrowRight");
    await plotAt(5, false);
    await barAt(5);
    await shows("5.000 ± 2.000");
    await canvas.press("Home");
    await barAt(1);
    // A click at the left edge of the plotting area, then at its middle.
    const at = await page.$eval(`${plot} .mk-run-plot-canvas`, (svg) => {
      const r = svg.getBoundingClientRect(), [w] = svg.getAttribute("viewBox").split(" ").slice(2).map(Number);
      return { x: r.left, y: r.top, scale: r.width / w, height: r.height, width: w };
    });
    const across = (part) => at.x + (64 + part * (at.width - 80)) * at.scale;
    await page.mouse.click(across(1 / 3), at.y + at.height / 2);
    await plotAt(4, false);
    await barAt(4);
    // A drag to the right end follows the run again.
    await page.mouse.move(across(1 / 3), at.y + at.height / 2);
    await page.mouse.down();
    await page.mouse.move(across(1), at.y + at.height / 2, { steps: 8 });
    await page.mouse.up();
    await plotAt(10, true);
    await barAt(10);
  });
  await step("gone back, new steps do not move it; the plot's Follow returns both", async () => {
    await page.locator(".mk-flow-run-step").fill("4");
    await plotAt(4, false);
    fs.writeFileSync(go, "");
    await page.waitForSelector('.mk-flow-run[data-state="done"]', { timeout: 15000 });
    equal(await bar(), "done 4", "the bar");
    await page.waitForFunction(() => document.querySelector(".mk-run-plot-canvas").getAttribute("aria-valuemax") === "11", null, { timeout: 15000 });
    await plotAt(4, false);
    await control(page, 'click', ".mk-run-plot-follow");
    await plotAt(11, true);
    await barAt(11);
    await shows("11.00 ± 2.000");
  });
  await step("a value of a block is plotted; 'no run' on the flow leaves the plot", async () => {
    await page.selectOption(".mk-run-plot-value", "x.mean");
    await page.waitForFunction(() => document.querySelector(".mk-run-plot-at").textContent.includes("x.mean 11.00"), null, { timeout: 10000 });
    await page.selectOption(".mk-flow-run-list", "");
    await plotAt(11, true);
  });
  const errors = logs.filter((l) => /panicked|\[error\]/i.test(l) && !/favicon|404/.test(l));
  if (errors.length) throw new Error("console errors: " + errors.join("\n"));
  console.log("RUN PLOT E2E: PASS");
} catch (e) {
  console.log("FAIL:", e.message);
  await page.screenshot({ path: `${S}/run-plot-fail.png` });
  console.log(logs.slice(-15).join("\n"));
  process.exitCode = 1;
} finally {
  await browser.close();
}
