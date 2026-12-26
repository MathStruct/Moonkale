import { control } from './chrome-controls.mjs';
// WP-38 (LT-10, LT-12): a program in a Moonkale terminal sends what it
// computes; the flow with its blocks shows it, follows it and goes back. The
// Runs extension keeps its record (LT-13, ADR-0037).
import { chromium } from "playwright";
import fs from "node:fs";
const S = process.env.M1_SHOTS ?? ".";
const PORT = process.env.PORT ?? 8080, ROOT = process.env.M1_ROOT;
const block = (id, x) => ({ id, kind: "lux/input", x, y: 160, params: {} });
const before = JSON.stringify({ version: 1, blocks: [block("x", 120), block("y", 360)], wires: [] });
fs.writeFileSync(`${ROOT}/chain.flow.json`, before);
// Twelve steps, then it waits for a file: the test decides when it ends.
const go = `${ROOT}/go.txt`;
fs.rmSync(go, { force: true });
const say = (m) => `echo '${JSON.stringify(m)}'`;
const lines = [say({ moonkale: "start", v: 1, kind: "example", title: "A chain", params: { rate: 0.1 } }), "echo reading data"];
for (let n = 1; n <= 12; n++) lines.push(say({ moonkale: "step", n, scalars: { free_energy: 100 / n }, nodes: { x: { mean: n, var: 4 } } }));
lines.push(`while [ ! -f go.txt ]; do sleep 0.1; done`, say({ moonkale: "step", n: 13, nodes: { x: { mean: 13, var: 4 }, y: { value: 0.5 } } }), say({ moonkale: "end", ok: true }));
fs.writeFileSync(`${ROOT}/run.sh`, lines.join("\n") + "\n");
// A second run, with another parameter, to compare the first one with.
const second = [say({ moonkale: "start", v: 1, kind: "example", title: "Another chain", params: { rate: 0.2 } }),
  say({ moonkale: "step", n: 13, scalars: { free_energy: 9 }, nodes: { x: { mean: 4, var: 1 } } }), say({ moonkale: "end", ok: true })];
fs.writeFileSync(`${ROOT}/second.sh`, second.join("\n") + "\n");
const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1500, height: 900 } });
const logs = [];
page.on("console", (m) => { const t = m.text(); if (!t.includes("session[")) logs.push(`[${m.type()}] ${t.slice(0, 300)}`); });
const step = async (n, f) => { process.stdout.write(`- ${n} … `); await f(); console.log("ok"); };
const value = (id) => page.locator(`.mk-flow-run-value[data-block="${id}"]`);
const shows = (id, text) => page.waitForFunction(({ id, text }) => document.querySelector(`.mk-flow-run-value[data-block="${id}"]`)?.textContent === text, { id, text }, { timeout: 15000 });
const run = '.mk-runs-run:has(.mk-runs-name:text-is("A chain"))';
const openRuns = async () => {
  if (!(await page.isVisible(".mk-runs"))) {
    await control(page, 'click', "#mk-rail-runs");
  }
  await page.waitForSelector(".mk-runs[data-count]", { timeout: 15000 });
};
const equal = (a, b, what) => { if (a !== b) throw new Error(`${what}: ${JSON.stringify(a)}, not ${JSON.stringify(b)}`); };
const bar = () => page.$eval(".mk-flow-run", (e) => `${e.dataset.state} ${e.dataset.step}`);
try {
  await step("open the flow; without a run there is no bar", async () => {
    await page.goto(`http://127.0.0.1:${PORT}/`, { waitUntil: "networkidle" });
    await page.waitForSelector(".wb-workspace");
    await control(page, 'click', ".mk-explorer-open button[type=submit]");
    await page.waitForFunction(() => document.querySelector(".wb-status-bar").textContent.includes("index:"), null, { timeout: 30000 });
    await control(page, 'click', "#mk-rail-extensions");
    await page.waitForSelector(".mk-settings-ext");
    await control(page, 'click', ".mk-settings-ext:has(.mk-settings-ext-name:text-is('Flow editor')) > label input");
    await control(page, 'click', ".mk-settings-ext:has(.mk-settings-ext-name:text-is('Lux.jl library')) > label input");
    await control(page, 'click', ".mk-settings-ext:has(.mk-settings-ext-name:text-is('Runs')) > label input");
    // A new panel comes to the front of its tile, over the Explorer.
    await page.waitForSelector(".mk-runs[data-count]", { timeout: 15000 });
    await page.waitForTimeout(1000);
    if (!(await page.isVisible(".mk-explorer"))) await control(page, 'click', "#mk-rail-explorer");
    await page.locator(".mk-tree-file").filter({ hasText: "chain.flow.json" }).click();
    await page.waitForFunction(() => document.querySelector(".mk-flow-status")?.dataset.blocks === "2", null, { timeout: 20000 });
    equal(await page.locator(".mk-flow-run").count(), 0, "bars");
  });
  await step("a program in the terminal shows its values at its blocks", async () => {
    await control(page, 'click', ".mk-menu-button:has-text('View')");
    await control(page, 'click', ".mk-menu-item:has-text('New Terminal')");
    await page.waitForFunction(() => document.querySelector(".xterm-rows")?.textContent.trim().length > 0, null, { timeout: 20000 });
    await control(page, 'click', ".mk-term-session");
    await page.keyboard.type("sh run.sh\n");
    await shows("x", "12.00 ± 2.000");
    equal(await bar(), "running 12", "the bar");
    equal(await value("y").count(), 0, "a block without a value");
    // The label stands above its block, wherever the camera is.
    const at = await page.evaluate(() => {
      const c = document.querySelector(".mk-flow-canvas").getBoundingClientRect();
      const [x, y] = Object.values(window.moonkale.flowViews)[0].node_screen_position("x");
      const l = document.querySelector('.mk-flow-run-value[data-block="x"]').getBoundingClientRect();
      return { side: Math.abs(l.left + l.width / 2 - c.left - x), above: c.top + y - l.bottom };
    });
    if (at.side > 3 || at.above < 0 || at.above > 80) throw new Error(`the label is misplaced: ${JSON.stringify(at)}`);
    await page.screenshot({ path: `${S}/flow-live.png` });
  });
  await step("the slider goes back; new steps do not move it; Follow returns", async () => {
    await openRuns();
    await page.waitForSelector(`${run}[data-state="running"]`, { timeout: 15000 });
    await page.locator(".mk-flow-run-step").fill("5");
    await shows("x", "5.000 ± 2.000");
    if (!(await page.textContent(".mk-flow-run")).includes("free_energy 20.00")) throw new Error("the run's own number is not that of step 5");
    fs.writeFileSync(go, "");
    await page.waitForSelector('.mk-flow-run[data-state="done"]', { timeout: 15000 });
    equal(await bar(), "done 5", "the bar");
    await control(page, 'click', ".mk-flow-run-follow");
    await shows("x", "13.00 ± 2.000");
    await shows("y", "value 0.5000");
    equal(await page.locator(".mk-flow-run-follow").count(), 0, "Follow buttons");
  });
  await step("'no run' hides the values; the document is untouched", async () => {
    await page.selectOption(".mk-flow-run-list", "");
    await page.waitForFunction(() => !document.querySelector(".mk-flow-run-value"), null, { timeout: 10000 });
    equal(await bar(), "none undefined", "the bar");
    equal(await page.locator(".mk-editor-dirty:visible").count(), 0, "unsaved marks");
    equal(fs.readFileSync(`${ROOT}/chain.flow.json`, "utf8"), before, "the file");
  });
  await step("the record says what came out, after a reload too", async () => {
    await page.waitForSelector(`${run}[data-state="done"]`, { timeout: 15000 });
    await page.reload({ waitUntil: "networkidle" });
    await page.waitForSelector(".wb-workspace");
    await openRuns();
    await page.locator(`${run} .mk-runs-head`).first().click();
    const cells = (name) => page.$$eval(`.mk-runs-series tr[data-series="${name}"] td`, (tds) => tds.map((td) => td.textContent.trim()).join("|"));
    await page.waitForSelector('.mk-runs-series tr[data-series="y.value"]', { timeout: 15000 });
    equal(await cells("x.mean"), "x.mean|13.00|1.000 – 13.00", "the belief's record");
    equal(await cells("free_energy"), "free_energy|8.333|8.333 – 100.0", "the run's own number");
    await page.screenshot({ path: `${S}/runs.png` });
  });
  const other = '.mk-runs-run:has(.mk-runs-name:text-is("Another chain"))';
  const was = (id) => value(id).locator(".mk-flow-run-was");
  await step("a recorded run is shown on its flow and goes back over its steps", async () => {
    // The reload closed the folder; the Runs panel is in front of it.
    if (!(await page.isVisible(".mk-explorer"))) await control(page, 'click', "#mk-rail-explorer");
    await control(page, 'click', ".mk-explorer-open button[type=submit]");
    await page.locator(".mk-tree-file").filter({ hasText: "chain.flow.json" }).click();
    await page.waitForFunction(() => document.querySelector(".mk-flow-status")?.dataset.blocks === "2", null, { timeout: 30000 });
    await openRuns();
    if (!(await page.isVisible(`${run} .mk-runs-show`))) await page.locator(`${run} .mk-runs-head`).click();
    await page.click(`${run} .mk-runs-show`);
    await page.waitForSelector('.mk-flow-run[data-recorded="true"][data-state="done"]', { timeout: 15000 });
    await shows("x", "13.00 ± 2.000");
    await shows("y", "value 0.5000");
    equal(await page.getAttribute(`${run} .mk-runs-show`, "aria-pressed"), "true", "pressed");
    await page.locator(".mk-flow-run-step").fill("5");
    await shows("x", "5.000 ± 2.000");
    equal(await value("y").count(), 0, "a block without a value yet");
    await control(page, 'click', ".mk-flow-run-follow");
    await shows("x", "13.00 ± 2.000");
  });
  await step("two runs side by side, with what they differ by", async () => {
    if (!(await page.isVisible(".mk-term-session"))) {
      await control(page, 'click', ".mk-menu-button:has-text('View')");
      await control(page, 'click', ".mk-menu-item:has-text('New Terminal')");
    }
    await page.waitForFunction(() => document.querySelector(".xterm-rows")?.textContent.trim().length > 0, null, { timeout: 20000 });
    await control(page, 'click', ".mk-term-session");
    await page.keyboard.type("sh second.sh\n");
    await openRuns();
    await page.waitForSelector(`${other}[data-state="done"]`, { timeout: 15000 });
    await page.locator(`${other} .mk-runs-head`).click();
    await page.click(`${other} .mk-runs-compare`);
    await was("x").waitFor({ timeout: 15000 });
    equal(await was("x").textContent(), "vs 4.000 ± 1.000Δ +9.000", "the other run's belief");
    equal((await value("x").textContent()).startsWith("13.00 ± 2.000"), true, "the shown run's belief stays first");
    equal(await was("y").count(), 0, "a block only one run has");
    equal((await page.textContent('.mk-flow-run-differs[data-what="param rate"]')).trim(), "rate: 0.1 ≠ 0.2", "the difference");
    if (!(await page.textContent(".mk-flow-run")).includes("free_energy 8.333 (vs 9.000)")) throw new Error("the runs' own numbers are not side by side");
    await page.screenshot({ path: `${S}/flow-compare.png` });
    await page.selectOption(".mk-flow-run-other", "");
    await page.waitForFunction(() => !document.querySelector(".mk-flow-run-was"), null, { timeout: 10000 });
    equal(fs.readFileSync(`${ROOT}/chain.flow.json`, "utf8"), before, "the file");
  });
  await step("a run is pinned, and deleted only after a second click", async () => {
    await openRuns();
    if (!(await page.isVisible(`${run} .mk-runs-pin`))) await page.locator(`${run} .mk-runs-head`).click();
    const count = await page.locator(".mk-runs-run").count();
    await page.click(".mk-runs-pin");
    await page.waitForSelector(`${run}[data-pinned="true"]`, { timeout: 15000 });
    await page.click(".mk-runs-delete");
    equal(await page.locator(".mk-runs-run").count(), count, "runs before the second click");
    await page.click(".mk-runs-delete-yes");
    await page.waitForFunction((n) => document.querySelector(".mk-runs")?.dataset.count === `${n}`, count - 1, { timeout: 15000 });
    // The deleted record is off the flow too.
    await page.waitForFunction(() => !document.querySelector('.mk-flow-run[data-recorded="true"]'), null, { timeout: 10000 });
  });
  const errors = logs.filter((l) => /panicked|\[error\]/i.test(l) && !/favicon|404/.test(l));
  if (errors.length) throw new Error("console errors: " + errors.join("\n"));
  console.log("FLOW LIVE E2E: PASS");
} catch (e) {
  console.log("FAIL:", e.message);
  await page.screenshot({ path: `${S}/flow-live-fail.png` });
  console.log(logs.slice(-15).join("\n"));
  process.exitCode = 1;
} finally {
  await browser.close();
}
