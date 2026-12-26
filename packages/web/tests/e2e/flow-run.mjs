import { control } from './chrome-controls.mjs';
// WP-10: Run on a flow generates its file, asks, and types the command into a
// Moonkale terminal in the flow's folder. The run is found there, its values
// stand at the blocks and the file it wrote is offered. `julia` is a stand-in
// on the server's PATH (serve.sh): no Julia and none of its packages are used.
import { chromium } from "playwright";
import fs from "node:fs";
import path from "node:path";
const S = process.env.M1_SHOTS ?? ".";
const PORT = process.env.PORT ?? 8080, ROOT = process.env.M1_ROOT;
const bin = path.join(path.dirname(ROOT), "bin");
fs.mkdirSync(bin, { recursive: true });
const say = (m) => `echo '${JSON.stringify(m)}'`;
// It refuses any other file, so a wrong command or folder shows.
const julia = ["#!/bin/sh", '[ "$1" = model.jl ] && [ -f model.jl ] || { echo "stand-in: no model.jl here: $*"; exit 1; }',
  "sleep 2", say({ moonkale: "start", v: 1, kind: "example", title: "Stand-in" }),
  say({ moonkale: "step", n: 1, nodes: { x: { mean: 3, var: 1 } } }), "printf 'a,1\\n' > result.csv",
  say({ moonkale: "output", name: "result.csv", kind: "table", path: "result.csv" }),
  say({ moonkale: "output", name: "outside", kind: "table", path: "../outside.txt" }),
  say({ moonkale: "end", ok: true })];
fs.writeFileSync(path.join(bin, "julia"), julia.join("\n") + "\n", { mode: 0o755 });
// A chain Lux can generate: input, one layer, the loss.
const block = (id, kind, x) => ({ id, kind: `lux/${kind}`, x, y: 160, params: kind === "input" ? { shape: "4" } : {} });
const wire = (from_block, to_block, to_port) => ({ id: `${from_block}-${to_block}`, from_block, from_port: "out", to_block, to_port });
const before = JSON.stringify({ version: 1, blocks: [block("x", "input", 120), block("d", "dense", 360), block("l", "loss", 600)], wires: [wire("x", "d", "in"), wire("d", "l", "prediction")] });
fs.writeFileSync(`${ROOT}/chain.flow.json`, before);
const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1500, height: 900 } });
const logs = [];
page.on("console", (m) => { const t = m.text(); if (!t.includes("session[")) logs.push(`[${m.type()}] ${t.slice(0, 300)}`); });
const step = async (n, f) => { process.stdout.write(`- ${n} … `); await f(); console.log("ok"); };
const equal = (a, b, what) => { if (a !== b) throw new Error(`${what}: ${JSON.stringify(a)}, not ${JSON.stringify(b)}`); };
try {
  await step("open the flow; Run asks before anything starts", async () => {
    await page.goto(`http://127.0.0.1:${PORT}/`, { waitUntil: "networkidle" });
    await page.waitForSelector(".wb-workspace");
    await control(page, 'click', ".mk-explorer-open button[type=submit]");
    await page.waitForFunction(() => document.querySelector(".wb-status-bar").textContent.includes("index:"), null, { timeout: 30000 });
    await control(page, 'click', "#mk-rail-extensions");
    await page.waitForSelector(".mk-settings-ext");
    await control(page, 'click', ".mk-settings-ext:has(.mk-settings-ext-name:text-is('Flow editor')) > label input");
    await control(page, 'click', ".mk-settings-ext:has(.mk-settings-ext-name:text-is('Lux.jl library')) > label input");
    if (!(await page.isVisible(".mk-explorer"))) await control(page, 'click', "#mk-rail-explorer");
    await page.locator(".mk-tree-file").filter({ hasText: "chain.flow.json" }).click();
    await page.waitForFunction(() => document.querySelector(".mk-flow-status")?.dataset.blocks === "3", null, { timeout: 20000 });
    await control(page, 'click', ".mk-flow-start-ask");
    await page.waitForSelector(".mk-flow-start-command", { timeout: 20000 });
    equal(await page.textContent(".mk-flow-start-command"), "julia model.jl", "the command");
    equal(fs.existsSync(`${ROOT}/model.jl`), true, "the generated file");
    await control(page, 'click', ".mk-flow-start-no");
    equal(await page.locator(".mk-flow-start").count(), 0, "questions after Cancel");
    equal(await page.locator(".mk-term-session").count(), 0, "terminals after Cancel");
  });
  await step("the second click runs it, and the run is shown", async () => {
    await control(page, 'click', ".mk-flow-start-ask");
    await page.waitForSelector(".mk-flow-start-yes", { timeout: 20000 });
    // Reading the generated file and coming back keeps the question.
    await control(page, 'click', ".mk-flow-start-view");
    await page.waitForSelector(".mk-flow-start", { state: "hidden", timeout: 10000 });
    await page.locator(".mk-tree-file").filter({ hasText: "chain.flow.json" }).click();
    await control(page, 'click', ".mk-flow-start-yes");
    await page.waitForSelector(".mk-flow-run-waiting", { timeout: 15000 });
    await page.waitForSelector('.mk-flow-run[data-state="done"]', { timeout: 20000 });
    equal(await page.textContent('.mk-flow-run-value[data-block="x"]'), "3.000 ± 1.000", "the value at the block");
    equal(await page.locator(".mk-flow-run-waiting").count(), 0, "waiting after the run");
    await page.screenshot({ path: `${S}/flow-run.png` });
  });
  await step("a file it wrote opens; one outside the folder does not", async () => {
    await page.click('.mk-flow-run-output[title="../outside.txt"]');
    await page.waitForFunction(() => document.querySelector(".wb-status-bar").textContent.includes("../outside.txt is not beside"), null, { timeout: 10000 });
    await page.click('.mk-flow-run-output[title="result.csv"]');
    await page.waitForFunction(() => document.querySelector(".wb-workspace").textContent.includes("result.csv"), null, { timeout: 15000 });
    equal(fs.readFileSync(`${ROOT}/chain.flow.json`, "utf8"), before, "the flow's file");
  });
  const errors = logs.filter((l) => /panicked|\[error\]/i.test(l) && !/favicon|404/.test(l));
  if (errors.length) throw new Error("console errors: " + errors.join("\n"));
  console.log("FLOW RUN E2E: PASS");
} catch (e) {
  console.log("FAIL:", e.message);
  await page.screenshot({ path: `${S}/flow-run-fail.png` });
  console.log(logs.slice(-10).join("\n"));
  process.exitCode = 1;
} finally {
  fs.rmSync(path.join(bin, "julia"), { force: true });
  await browser.close();
}
