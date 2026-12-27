import { control } from './chrome-controls.mjs';
// WP-38 (LT-10, LT-13): values inside subsystems. A run names a block inside
// by the subsystem blocks down to it (`outer/x`, ADR-0035); its values stand
// on that block when the subsystem is open, live and from the record, and two
// blocks of one subflow have their own.
import { chromium } from "playwright";
import fs from "node:fs";
const S = process.env.M1_SHOTS ?? ".";
const PORT = process.env.PORT ?? 8080, ROOT = process.env.M1_ROOT;
const block = (id, x, more = {}) => ({ id, kind: "lux/input", x, y: 160, params: {}, ...more });
const subsystem = (id, x) => ({ id, kind: "subflow", subflow: "amp", x, y: 160, params: {} });
fs.writeFileSync(`${ROOT}/nested.flow.json`, JSON.stringify({
  version: 1,
  subflows: [{ id: "amp", name: "Amplifier", blocks: [block("x", 200)], wires: [], inputs: [], outputs: [], connections: [] }],
  blocks: [block("top", 80), subsystem("one", 260), subsystem("two", 440)],
  wires: [],
}));
const say = (m) => `echo '${JSON.stringify(m)}'`;
const lines = [say({ moonkale: "start", v: 1, kind: "example", title: "Inside", params: {} })];
for (let n = 1; n <= 3; n++) lines.push(say({ moonkale: "step", n, nodes: { top: { value: n }, "one/x": { mean: n, var: 4 }, "two/x": { mean: 10 * n, var: 4 } } }));
lines.push(say({ moonkale: "end", ok: true }));
fs.writeFileSync(`${ROOT}/inside.sh`, lines.join("\n") + "\n");
const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1500, height: 900 } });
const logs = [];
page.on("console", (m) => { const t = m.text(); if (!t.includes("session[")) logs.push(`[${m.type()}] ${t.slice(0, 300)}`); });
const step = async (n, f) => { process.stdout.write(`- ${n} … `); await f(); console.log("ok"); };
const equal = (a, b, what) => { if (a !== b) throw new Error(`${what}: ${JSON.stringify(a)}, not ${JSON.stringify(b)}`); };
const shows = (id, text) => page.waitForFunction(({ id, text }) => document.querySelector(`.mk-flow-run-value[data-block="${id}"]`)?.textContent === text, { id, text }, { timeout: 15000 });
const labelled = () => page.$$eval(".mk-flow-run-value", (all) => all.map((e) => e.dataset.block).sort().join(" "));
const has = (id) => page.waitForFunction((id) => {
  const v = Object.values(window.moonkale.flowViews || {})[0];
  try { return Object.keys(JSON.parse(v.node_positions())).includes(id); } catch { return false; }
}, id, { timeout: 15000 });
// Double-clicks a subsystem block until its inside is drawn: a refit may
// still be moving the camera.
const enter = async (id) => {
  for (let i = 0; i < 4; i++) {
    await page.waitForTimeout(500);
    const p = await page.evaluate((id) => Object.values(window.moonkale.flowViews)[0].node_screen_position(id), id);
    await page.dblclick(".mk-flow-canvas:visible .mk-flow-ov", { position: { x: p[0], y: p[1] } });
    await page.waitForTimeout(500);
    if ((await page.textContent(".mk-flow .mk-editor-path")).includes("Amplifier")) break;
  }
  await has("x");
};
const leave = async () => {
  await page.locator(".mk-flow-canvas:visible .mk-flow-ov").focus();
  await page.keyboard.press("Escape");
  await has("one");
};
const openFlow = async () => {
  if (!(await page.isVisible(".mk-explorer"))) await control(page, 'click', "#mk-rail-explorer");
  await page.locator(".mk-tree-file").filter({ hasText: "nested.flow.json" }).click();
  await has("one");
};
const openFolder = async () => {
  await control(page, 'click', ".mk-explorer-open button[type=submit]");
  await page.waitForFunction(() => document.querySelector(".wb-status-bar").textContent.includes("index:"), null, { timeout: 30000 });
};
try {
  await step("open a flow with two blocks of one subsystem, run a program", async () => {
    await page.goto(`http://127.0.0.1:${PORT}/`, { waitUntil: "networkidle" });
    await page.waitForSelector(".wb-workspace");
    await openFolder();
    await control(page, 'click', "#mk-rail-extensions");
    await page.waitForSelector(".mk-settings-ext");
    for (const name of ['Flow editor', 'Lux.jl library', 'Runs']) {
      await control(page, 'click', `.mk-settings-ext:has(.mk-settings-ext-name:text-is('${name}')) > label input`);
    }
    await page.waitForSelector(".mk-runs[data-count]", { timeout: 15000 });
    await page.waitForTimeout(1000);
    await openFlow();
    await control(page, 'click', ".mk-menu-button:has-text('View')");
    await control(page, 'click', ".mk-menu-item:has-text('New Terminal')");
    await page.waitForFunction(() => document.querySelector(".xterm-rows")?.textContent.trim().length > 0, null, { timeout: 20000 });
    await control(page, 'click', ".mk-term-session");
    await page.keyboard.type("sh inside.sh\n");
    await shows("top", "value 3.000");
    equal(await labelled(), "top", "labels with the subsystems closed");
  });
  await step("each subsystem, opened, shows its own block's values", async () => {
    await enter("one");
    await shows("one/x", "3.000 ± 2.000");
    equal(await labelled(), "one/x", "labels inside");
    await page.locator(".mk-flow-run-step").fill("2");
    await shows("one/x", "2.000 ± 2.000");
    await page.screenshot({ path: `${S}/flow-inner.png` });
    await leave();
    await shows("top", "value 2.000");
    await enter("two");
    await shows("two/x", "20.00 ± 2.000");
    equal(await labelled(), "two/x", "labels in the other");
    await leave();
  });
  await step("the run plot names them the same way", async () => {
    await control(page, 'click', ".wb-status-bar");
    await page.keyboard.press("Control+Shift+P");
    await page.waitForSelector(".mk-palette-input", { timeout: 10000 });
    await page.type(".mk-palette-input", "Plot a run");
    await page.waitForFunction(() => document.querySelector(".mk-palette-item")?.dataset.key === "plot.run", null, { timeout: 5000 });
    await page.keyboard.press("Enter");
    await page.waitForSelector(".mk-run-plot-value", { timeout: 15000 });
    await page.selectOption(".mk-run-plot-value", "two/x.mean");
    await page.waitForFunction(() => document.querySelector(".mk-run-plot-at").textContent.includes("two/x.mean 20.00"), null, { timeout: 10000 });
  });
  await step("the record shows them too, after a reload", async () => {
    await control(page, 'click', "#mk-rail-runs");
    await page.waitForSelector('.mk-runs-run[data-state="done"]', { timeout: 15000 });
    await page.reload({ waitUntil: "networkidle" });
    await page.waitForSelector(".wb-workspace");
    if (!(await page.isVisible(".mk-explorer"))) await control(page, 'click', "#mk-rail-explorer");
    await openFolder();
    await openFlow();
    await control(page, 'click', "#mk-rail-runs");
    await page.locator(".mk-runs-run .mk-runs-head").first().click();
    await page.waitForSelector('.mk-runs-series tr[data-series="one/x.mean"]', { timeout: 15000 });
    await page.locator(".mk-runs-show").first().click();
    await page.waitForSelector('.mk-flow-run[data-recorded="true"]', { timeout: 15000 });
    await shows("top", "value 3.000");
    await enter("one");
    await shows("one/x", "3.000 ± 2.000");
    await page.locator(".mk-flow-run-step").fill("1");
    await shows("one/x", "1.000 ± 2.000");
  });
  const errors = logs.filter((l) => /panicked|\[error\]/i.test(l) && !/favicon|404/.test(l));
  if (errors.length) throw new Error("console errors: " + errors.join("\n"));
  console.log("FLOW INNER E2E: PASS");
} catch (e) {
  console.log("FAIL:", e.message);
  await page.screenshot({ path: `${S}/flow-inner-fail.png` });
  console.log(logs.slice(-15).join("\n"));
  process.exitCode = 1;
} finally {
  await browser.close();
}
