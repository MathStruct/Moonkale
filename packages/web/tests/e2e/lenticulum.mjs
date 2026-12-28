// WP-09c: a Lenticulum chain, end to end. It is drawn in the flow panel,
//   x0 ~ N(1, 2)  →  x1 = 2 x0 + 1 ± 0.1  →  y = -0.5 x1 + 3 ± 0.5,  y = 1.2,
// one wire gets a direction from the toolbar, the flow is saved and reloaded
// (the direction and its arrow are still there), `model.jl` is generated, and
// the Run button runs it with real Julia. The values shown at x0 and x1 are
// compared with a dense solve of the same Gaussian, worked out here.
// Lenticulum sends nothing for factors, so only variables are checked.
//
// Only the run needs Julia. It is skipped, and the last line says why, unless
// `$JULIA` (default `julia`) loads Lenticulum from the project `$LENTICULUM_ENV`
// (default the e2e cache's julia-lenticulum). How to make one: README.md.
import { control } from './chrome-controls.mjs';
import { chromium } from "playwright";
import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
const S = process.env.M1_SHOTS ?? ".";
const PORT = process.env.PORT ?? 8080, ROOT = process.env.M1_ROOT;
const ENV = path.resolve(process.env.LENTICULUM_ENV ?? `${process.env.HOME}/.cache/moonkale-e2e/julia-lenticulum`);
const FILE = `${ROOT}/untitled.flow.json`;

// The chain's numbers, typed into the blocks below.
const prior = { mean: 1, variance: 2 };
const first = { A: 2, b: 1, noise: 0.1 };
const second = { A: -0.5, b: 3, noise: 0.5 };
const observed = 1.2;

// The exact marginals: precision J and h of (x0, x1) given y, then J⁻¹.
const dense = () => {
  const j00 = 1 / prior.variance + first.A ** 2 / first.noise;
  const j01 = -first.A / first.noise;
  const j11 = 1 / first.noise + second.A ** 2 / second.noise;
  const h0 = prior.mean / prior.variance - first.A * first.b / first.noise;
  const h1 = first.b / first.noise + second.A * (observed - second.b) / second.noise;
  const det = j00 * j11 - j01 * j01;
  return {
    x0: { mean: (j11 * h0 - j01 * h1) / det, variance: j11 / det },
    x1: { mean: (j00 * h1 - j01 * h0) / det, variance: j00 / det },
  };
};
// How the panel writes a number: about four digits that say something.
const short = (n) => {
  const digits = Math.floor(Math.log10(Math.abs(n)));
  return n.toFixed(Math.min(6, Math.max(0, 3 - digits)));
};

// The real julia, past any stand-in another suite left beside the fixture.
const bin = path.join(path.dirname(ROOT), "bin");
const wrapper = path.join(bin, "julia");
fs.rmSync(wrapper, { force: true });
const findJulia = () => {
  const asked = process.env.JULIA ?? "julia";
  const res = spawnSync("sh", ["-c", 'command -v "$1"', "sh", asked], { encoding: "utf8" });
  return res.status === 0 ? path.resolve(res.stdout.trim()) : null;
};
const missing = () => {
  const julia = findJulia();
  if (!julia) return { why: "no julia" };
  if (!fs.existsSync(`${ENV}/Project.toml`)) return { why: `no Julia project at ${ENV}` };
  const res = spawnSync(julia, [`--project=${ENV}`, "-e", "using Lenticulum, Mycelium, LenticulumCore, LuxCore, Random"], { timeout: 600000, encoding: "utf8" });
  if (res.status !== 0) return { why: `${ENV} does not load Lenticulum: ${(res.stderr || String(res.error)).trim().split("\n")[0]}` };
  return { julia };
};
const quote = (s) => `'${s.replaceAll("'", `'\\''`)}'`;

const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1500, height: 900 } });
const logs = [];
page.on("console", (m) => { const t = m.text(); if (!t.includes("session[")) logs.push(`[${m.type()}] ${t.slice(0, 300)}`); });
const step = async (n, f) => { process.stdout.write(`- ${n} … `); await f(); console.log("ok"); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const equal = (a, b, what) => { if (a !== b) throw new Error(`${what}: ${JSON.stringify(a)}, not ${JSON.stringify(b)}`); };
const until = async (what, f) => {
  for (let i = 0; i < 100; i++) { if (await f()) return; await sleep(100); }
  throw new Error(`timed out waiting for ${what}`);
};
const status = () => page.$eval(".mk-flow-status:visible", (e) => ({ blocks: +e.dataset.blocks, wires: +e.dataset.wires, issues: +e.dataset.issues }));
const canvasRect = () => page.$eval(".mk-flow-canvas:visible", (e) => { const r = e.getBoundingClientRect(); return { x: r.left, y: r.top }; });
const view = (method, ...args) => page.evaluate(({ method, args }) => Object.values(window.moonkale.flowViews)[0][method](...args), { method, args });
const positions = async () => JSON.parse(await view("node_positions"));
const arrows = async () => (await view("frame_state"))[1];
const selectedWires = async () => JSON.parse(await view("selection_state")).edges;
// Place a palette block and return the id of the block it created.
const place = async (name) => {
  const before = new Set(Object.keys(await positions().catch(() => ({}))));
  await control(page, 'click', `.mk-flow-palette-block:text-is('${name}')`);
  let added = [];
  await until(`placing ${name}`, async () => (added = Object.keys(await positions()).filter((k) => !before.has(k))).length === 1);
  return added[0];
};
const dragPin = async (fromId, fromPort, toId, toPort) => {
  const box = await canvasRect();
  const a = await view("port_screen_position", fromId, fromPort);
  const b = await view("port_screen_position", toId, toPort);
  if (!a || !b) throw new Error(`pins not found for ${fromId}.${fromPort} → ${toId}.${toPort}`);
  await page.mouse.move(box.x + a[0], box.y + a[1]);
  await page.mouse.down();
  await page.mouse.move(box.x + b[0], box.y + b[1], { steps: 20 });
  await sleep(120);
  await page.mouse.up();
  await sleep(300);
};
const clickCanvas = async (x, y) => {
  const box = await canvasRect();
  await page.mouse.click(box.x + x, box.y + y);
  await sleep(200);
};
// Select a block, set parameters in the floating editor, deselect.
const setParams = async (id, values) => {
  let opened = false;
  for (let attempt = 0; attempt < 3 && !opened; attempt++) {
    const p = await view("node_screen_position", id);
    await clickCanvas(p[0], p[1]);
    opened = await page.waitForSelector(".mk-flow-props", { timeout: 3000 }).then(() => true, () => false);
  }
  if (!opened) throw new Error(`could not select ${id}`);
  for (const [name, value] of Object.entries(values)) {
    const field = page.locator(`.mk-flow-props label.mk-flow-param:has(> span:text-is('${name}')) input`);
    await field.click();
    await field.fill(String(value));
    await page.keyboard.press("Enter");
    await sleep(250);
  }
  await clickCanvas(6, 6);
};
const savedWires = () => fs.existsSync(FILE) ? JSON.parse(fs.readFileSync(FILE, "utf8")).wires ?? [] : [];
// Select one wire by its id, next to a factor's pin: only that channel's wire
// leaves there, while wires share their stretches towards a variable.
const selectWire = async (id, factor, port) => {
  for (const d of [10, 16, 24]) {
    for (const [dx, dy] of [[d, 0], [-d, 0], [0, -d], [0, d]]) {
      const pin = await view("port_screen_position", factor, port);
      await clickCanvas(pin[0] + dx, pin[1] + dy);
      if ((await selectedWires()).join() === id && await page.locator(".mk-flow-direction").count()) return;
      await clickCanvas(6, 6);
    }
  }
  throw new Error(`could not select the wire at ${factor}.${port}`);
};
const openFolder = async () => {
  await page.waitForSelector(".wb-workspace");
  await control(page, 'click', ".mk-explorer-open button[type=submit]");
  await page.waitForFunction(() => document.querySelector(".wb-status-bar").textContent.includes("index:"), null, { timeout: 30000 });
};

let skipped = null;
try {
  await step("open folder; enable the Flow editor and the Lenticulum library", async () => {
    await page.goto(`http://127.0.0.1:${PORT}/`, { waitUntil: "networkidle" });
    await openFolder();
    await control(page, 'click', "#mk-rail-extensions");
    await page.waitForSelector(".mk-settings-ext", { timeout: 10000 });
    await control(page, 'click', ".mk-settings-ext:has(.mk-settings-ext-name:text-is('Flow editor')) > label input");
    await control(page, 'click', ".mk-settings-ext:has(.mk-settings-ext-name:text-is('Lenticulum library')) > label input");
    await page.waitForFunction(() => /editor-flow/.test(localStorage.getItem("moonkale.settings") || "") && /ext-lenticulum/.test(localStorage.getItem("moonkale.settings") || ""), null, { timeout: 10000 });
  });
  await step("File → New Flow…", async () => {
    await control(page, 'click', ".mk-menu-button:has-text('File')");
    await control(page, 'click', ".mk-menu-item:has-text('New Flow')");
    await page.waitForSelector(".mk-flow-palette-block", { timeout: 15000 });
  });
  let p, x0, m, x1, s, y;
  await step("place the chain's six blocks and set their parameters", async () => {
    p = await place("Gaussian prior");
    await setParams(p, prior);
    x0 = await place("Variable");
    await setParams(x0, { name: "x0" });
    m = await place("Linear-Gaussian");
    await setParams(m, first);
    x1 = await place("Variable");
    await setParams(x1, { name: "x1" });
    s = await place("Linear-Gaussian");
    await setParams(s, second);
    y = await place("Variable");
    await setParams(y, { name: "y", data: observed });
    equal((await status()).blocks, 6, "blocks");
  });
  await step("wire the chain", async () => {
    await dragPin(p, "x", x0, "x");
    await dragPin(x0, "x", m, "x");
    await dragPin(m, "y", x1, "x");
    await dragPin(x1, "x", s, "x");
    await dragPin(s, "y", y, "x");
    const now = await status();
    equal(now.wires, 5, "wires");
    equal(now.issues, 0, "issues");
    equal(await arrows(), 0, "arrows before a direction is set");
  });
  let priorWire;
  await step("Ctrl+S writes the flow", async () => {
    await clickCanvas(6, 6);
    await page.keyboard.press("Control+s");
    await until("the saved file", () => savedWires().length === 5);
    priorWire = savedWires().find((w) => [w.from_block, w.to_block].includes(p)).id;
  });
  // The prior only ever sends to its variable, so this direction states what
  // happens anyway and leaves the dense solve's answer as it is.
  await step("give the prior's wire a direction with the toolbar control; it draws an arrow", async () => {
    await selectWire(priorWire, p, "x");
    await control(page, 'selectOption', ".mk-flow-direction", "emitting");
    await until("the arrow", async () => await arrows() === 1);
    await page.screenshot({ path: `${S}/lenticulum-direction.png` });
  });
  await step("Ctrl+S writes the direction on that wire only", async () => {
    // The key must reach the panel, so the focus stays inside it.
    await page.locator(".mk-flow-direction").press("Control+s");
    await until("the saved direction", () => savedWires().some((w) => w.direction));
    const wires = savedWires();
    equal(wires.length, 5, "saved wires");
    const directed = wires.filter((w) => w.direction);
    equal(directed.length, 1, "wires with a direction");
    equal(directed[0].direction, "emitting", "the direction");
    equal(directed[0].id, priorWire, "the directed wire");
  });
  await step("reload the page: the direction and its arrow are still there", async () => {
    await page.reload({ waitUntil: "networkidle" });
    await openFolder();
    if (!(await page.isVisible(".mk-explorer"))) await control(page, 'click', "#mk-rail-explorer");
    await page.locator(".mk-tree-file").filter({ hasText: "untitled.flow.json" }).click();
    await page.waitForFunction(() => document.querySelector(".mk-flow-status")?.dataset.wires === "5", null, { timeout: 20000 });
    await until("the view", () => arrows().then((n) => n === 1, () => false));
    await sleep(600); // the camera settles
    await selectWire(priorWire, p, "x");
    equal(await page.locator(".mk-flow-direction").inputValue(), "emitting", "the control after the reload");
    await clickCanvas(6, 6);
    await page.screenshot({ path: `${S}/lenticulum-reloaded.png` });
  });
  await step("Generate writes model.jl with the graph, the data and the direction", async () => {
    await control(page, 'click', ".mk-flow-generate:text-is('Generate Lenticulum')");
    await until("model.jl", () => fs.existsSync(`${ROOT}/model.jl`) && fs.readFileSync(`${ROOT}/model.jl`, "utf8").endsWith("end\n"));
    const text = fs.readFileSync(`${ROOT}/model.jl`, "utf8");
    for (const line of [
      "factor!(b, :prior_1, GaussianPrior(:x, 1.0, 2.0))",
      "connect!(b, :prior_1, :x, :x0; direction = Emitting())",
      "connect!(b, :linear_1, :x, :x0)",
      "connect!(b, :linear_1, :y, :x1)",
      "connect!(b, :linear_2, :x, :x1)",
      "connect!(b, :linear_2, :y, :y)",
      "factor!(b, :moonkale_data_y, DataFactor(:value, [1.2]))",
    ]) if (!text.includes(`${line}\n`)) throw new Error(`no line "${line}" in:\n${text}`);
  });

  const { julia, why } = missing();
  if (!julia) {
    skipped = why;
    console.log(`- run it with Julia … skipped: ${why}`);
  } else {
    await step("Run types `julia model.jl`; the values at x0 and x1 are the dense solve's", async () => {
      fs.mkdirSync(bin, { recursive: true });
      const depot = process.env.JULIA_DEPOT_PATH ? `JULIA_DEPOT_PATH=${quote(process.env.JULIA_DEPOT_PATH)} ` : "";
      fs.writeFileSync(wrapper, `#!/bin/sh\n${depot}JULIA_PROJECT=${quote(ENV)} exec ${quote(julia)} "$@"\n`, { mode: 0o755 });
      // The tree and the status follow the file that Run writes again.
      await page.locator(".mk-tree-file").filter({ hasText: "untitled.flow.json" }).click();
      await control(page, 'click', ".mk-flow-start-ask:text-is('Run Lenticulum')");
      await page.waitForSelector(".mk-flow-start-command", { timeout: 20000 });
      equal(await page.textContent(".mk-flow-start-command"), "julia model.jl", "the command");
      await control(page, 'click', ".mk-flow-start-yes");
      // A first run compiles for a while.
      await page.waitForSelector('.mk-flow-run[data-state="done"], .mk-flow-run[data-state="failed"]', { timeout: 600000 });
      equal(await page.getAttribute(".mk-flow-run", "data-state"), "done", `the run (${await page.textContent(".mk-flow-run-state")})`);
      const want = dense();
      for (const [name, id] of [["x0", x0], ["x1", x1]]) {
        const { mean, variance } = want[name];
        const value = `${short(mean)} ± ${short(Math.sqrt(variance))}`;
        const shown = await page.textContent(`.mk-flow-run-value[data-block="${id}"]`);
        process.stdout.write(`\n  ${name}: ${shown} (dense solve: mean ${mean}, var ${variance}) `);
        equal(shown, value, `${name} at its block`);
      }
      equal(await page.locator(`.mk-flow-run-value[data-block="${y}"]`).count(), 0, "values on the observed variable");
      await page.screenshot({ path: `${S}/lenticulum-run.png` });
    });
  }
  const errors = logs.filter((l) => /panicked|\[error\]/i.test(l) && !/favicon|404/.test(l));
  if (errors.length) throw new Error("console errors: " + errors.join("\n"));
  console.log(skipped ? `\nLENTICULUM E2E: PASS (without the run: ${skipped})` : "\nLENTICULUM E2E: PASS");
} catch (e) {
  console.log("\nFAIL:", e.message);
  await page.screenshot({ path: `${S}/lenticulum-fail.png` }).catch(() => {});
  console.log(logs.slice(-15).join("\n"));
  process.exitCode = 1;
} finally {
  fs.rmSync(wrapper, { force: true });
  await browser.close();
}
