import { control } from './chrome-controls.mjs';
// WP-38 (LT-12, LT-13, LT-19): a run's messages on the wires. Labels of the
// chosen wires or of all, a mark where a message is no number, going back,
// into a subsystem, two runs side by side, and the run plot.
import { chromium } from "playwright";
import fs from "node:fs";
const S = process.env.M1_SHOTS ?? ".";
const PORT = process.env.PORT ?? 8080, ROOT = process.env.M1_ROOT;
const block = (id, kind, x, y, more = {}) => ({ id, kind, x, y, params: {}, ...more });
const wire = (id, from_block, from_port, to_block, to_port) => ({ id, from_block, from_port, to_block, to_port });
fs.writeFileSync(`${ROOT}/wired.flow.json`, JSON.stringify({
  version: 1,
  subflows: [{ id: "amp", name: "Amplifier", blocks: [block("g", "lux/dense", 300, 100, { params: { out: "4" } })],
    wires: [wire("i1", "boundary/x", "x", "g", "in")], inputs: [{ name: "x", ty: { kind: "any" } }], outputs: [], connections: [] }],
  blocks: [block("x", "lux/input", 80, 160), block("d", "lux/dense", 340, 80, { params: { out: "4" } }),
    block("s", "subflow", 340, 260, { subflow: "amp" })],
  wires: [wire("w1", "x", "out", "d", "in"), wire("w2", "x", "out", "s", "x")],
}));
const say = (m) => `echo '${JSON.stringify(m)}'`;
const normal = (mean, v = 4) => ({ mean, var: v });
const lines = (title, steps) => [say({ moonkale: "start", v: 1, kind: "example", title, params: {} }),
  ...steps.map((edges, i) => say({ moonkale: "step", n: i + 1, edges })), say({ moonkale: "end", ok: true })].join("\n") + "\n";
fs.writeFileSync(`${ROOT}/talk.sh`, lines("Talking", [
  { "x>d": normal(1), "d>x": normal(-1, 1), "x>s/g": normal(5) },
  { "x>d": normal(2), "x>s/g": normal(6) },
  { "x>d": { mean: "NaN", var: 4 }, "x>s/g": normal(7) },
]));
fs.writeFileSync(`${ROOT}/other.sh`, lines("Other", [{}, {}, { "x>d": normal(9) }]));
const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1600, height: 900 } });
const logs = [];
page.on("console", (m) => { const t = m.text(); if (!t.includes("session[")) logs.push(`[${m.type()}] ${t.slice(0, 300)}`); });
const step = async (n, f) => { process.stdout.write(`- ${n} … `); await f(); console.log("ok"); };
const equal = (a, b, what) => { if (a !== b) throw new Error(`${what}: ${JSON.stringify(a)}, not ${JSON.stringify(b)}`); };
// Every wire's mark: its id, whether it is bad and its lines.
const marks = () => page.$$eval(".mk-flow-run-wire", (all) => all.map((e) =>
  `${e.dataset.wire}${e.dataset.bad === "true" ? "!" : ""} ${[...e.querySelectorAll(".mk-flow-run-message")].map((l) => l.textContent).join("; ")}`.trim()).sort().join(" | "));
const marked = async (want) => {
  const deadline = Date.now() + 15000;
  let got = await marks();
  while (got !== want && Date.now() < deadline) { await page.waitForTimeout(150); got = await marks(); }
  equal(got, want, "the wires' marks");
};
const has = (id) => page.waitForFunction((id) => {
  const v = Object.values(window.moonkale.flowViews || {})[0];
  try { return Object.keys(JSON.parse(v.node_positions())).includes(id); } catch { return false; }
}, id, { timeout: 15000 });
const screenOf = (id) => page.evaluate((id) => Object.values(window.moonkale.flowViews)[0].node_screen_position(id), id);
const click = async (id) => {
  const p = await screenOf(id);
  await page.click(".mk-flow-canvas:visible .mk-flow-ov", { position: { x: p[0], y: p[1] } });
};
const slider = (n) => page.locator(".mk-flow-run-step").fill(`${n}`);
const run = async (script) => {
  await control(page, 'click', ".mk-term-session");
  await page.keyboard.type(`sh ${script}\n`);
};
try {
  await step("open the flow, run a program that sends messages", async () => {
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
    await page.locator(".mk-tree-file").filter({ hasText: "wired.flow.json" }).click();
    await has("d");
    await control(page, 'click', ".mk-menu-button:has-text('View')");
    await control(page, 'click', ".mk-menu-item:has-text('New Terminal')");
    await page.waitForFunction(() => document.querySelector(".xterm-rows")?.textContent.trim().length > 0, null, { timeout: 20000 });
    await run("talk.sh");
    await page.waitForSelector('.mk-flow-run[data-state="done"]', { timeout: 15000 });
  });
  await step("without a selection only the wire with no number is marked", async () => {
    await marked("w1!");
  });
  await step("the switch labels every wire that has a message; the slider goes back", async () => {
    await page.check(".mk-flow-run-messages");
    await marked("w1! ← -1.000 ± 1.000; → NaN ± 2.000 | w2 → 7.000 ± 2.000");
    await slider(1);
    await marked("w1 ← -1.000 ± 1.000; → 1.000 ± 2.000 | w2 → 5.000 ± 2.000");
    // Each label stands at its wire's middle, between the two blocks.
    const at = await page.evaluate(() => {
      const c = document.querySelector(".mk-flow-canvas").getBoundingClientRect();
      const view = Object.values(window.moonkale.flowViews)[0];
      const [a, b] = [view.port_screen_position("x", "out"), view.port_screen_position("d", "in")];
      const l = document.querySelector('.mk-flow-run-wire[data-wire="w1"]').getBoundingClientRect();
      return { x: l.left + l.width / 2 - c.left - (a[0] + b[0]) / 2, y: l.top + l.height / 2 - c.top - (a[1] + b[1]) / 2 };
    });
    if (Math.abs(at.x) > 3 || Math.abs(at.y) > 3) throw new Error(`the label is misplaced: ${JSON.stringify(at)}`);
    await page.screenshot({ path: `${S}/flow-messages.png` });
    await page.uncheck(".mk-flow-run-messages");
    await marked("");
  });
  await step("a selected block shows the messages of its wires", async () => {
    await click("d");
    await marked("w1 ← -1.000 ± 1.000; → 1.000 ± 2.000");
    await click("x");
    await marked("w1 ← -1.000 ± 1.000; → 1.000 ± 2.000 | w2 → 5.000 ± 2.000");
  });
  await step("inside the subsystem the message is on the wire from the pin", async () => {
    await page.check(".mk-flow-run-messages");
    for (let i = 0; i < 4; i++) {
      await page.waitForTimeout(500);
      const p = await screenOf("s");
      await page.dblclick(".mk-flow-canvas:visible .mk-flow-ov", { position: { x: p[0], y: p[1] } });
      await page.waitForTimeout(500);
      if ((await page.textContent(".mk-flow .mk-editor-path")).includes("Amplifier")) break;
    }
    await has("g");
    await marked("i1 → 5.000 ± 2.000");
    await page.locator(".mk-flow-canvas:visible .mk-flow-ov").focus();
    await page.keyboard.press("Escape");
    await has("s");
  });
  await step("a second run stands under the first", async () => {
    await run("other.sh");
    await page.waitForFunction(() => [...document.querySelectorAll(".mk-flow-run-list:not(.mk-flow-run-other) option")].some((o) => o.textContent.startsWith("Other")), null, { timeout: 15000 });
    // The newest run is shown; the first is chosen again and compared with it.
    const value = (title) => page.$$eval(".mk-flow-run-list:not(.mk-flow-run-other) option", (all, title) => all.find((o) => o.textContent.startsWith(title)).value, title);
    await page.selectOption(".mk-flow-run-list:not(.mk-flow-run-other)", await value("Talking"));
    await page.selectOption(".mk-flow-run-other", await value("Other"));
    await page.locator(".mk-flow-run-follow").click({ timeout: 2000 }).catch(() => {});
    await page.waitForFunction(() => document.querySelector('.mk-flow-run-wire[data-wire="w1"]')?.textContent.includes("vs 9.000 ± 2.000"), null, { timeout: 15000 });
    await page.selectOption(".mk-flow-run-other", "");
  });
  await step("the run plot draws a message's numbers", async () => {
    await control(page, 'click', ".wb-status-bar");
    await page.keyboard.press("Control+Shift+P");
    await page.waitForSelector(".mk-palette-input", { timeout: 10000 });
    await page.type(".mk-palette-input", "Plot a run");
    await page.waitForFunction(() => document.querySelector(".mk-palette-item")?.dataset.key === "plot.run", null, { timeout: 5000 });
    await page.keyboard.press("Enter");
    await page.waitForSelector(".mk-run-plot-value", { timeout: 15000 });
    const talking = await page.$$eval(".mk-run-plot-run option", (all) => all.find((o) => o.textContent.startsWith("Talking")).value);
    await page.selectOption(".mk-run-plot-run", talking);
    await page.selectOption(".mk-run-plot-value", "x>s/g.mean");
    await page.waitForFunction(() => document.querySelector(".mk-run-plot-at").textContent.includes("x>s/g.mean 7.000"), null, { timeout: 10000 });
  });
  const errors = logs.filter((l) => /panicked|\[error\]/i.test(l) && !/favicon|404/.test(l));
  if (errors.length) throw new Error("console errors: " + errors.join("\n"));
  console.log("FLOW MESSAGES E2E: PASS");
} catch (e) {
  console.log("FAIL:", e.message);
  await page.screenshot({ path: `${S}/flow-messages-fail.png` });
  console.log(logs.slice(-15).join("\n"));
  process.exitCode = 1;
} finally {
  await browser.close();
}
