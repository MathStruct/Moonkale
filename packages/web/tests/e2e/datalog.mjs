import { control } from './chrome-controls.mjs';
// Datalog over a source's graph (WP-20): the palette opens the query box on a whole folder index,
// a mistake names the relations, "Show in Graph" draws the answer, and a database table offers
// `datalog` beside its own language.
import { chromium } from "playwright";
const S = process.env.M1_SHOTS ?? ".";
const PORT = process.env.PORT ?? 8080;
const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1500, height: 900 } });
const logs = [];
page.on("console", (m) => { const t = m.text(); if (!t.includes("session[")) logs.push(`[${m.type()}] ${t.slice(0, 300)}`); });
const step = async (n, f) => { process.stdout.write(`- ${n} … `); await f(); console.log("ok"); };
const meta = () => page.$eval(".mk-table-meta", (e) => e.textContent.trim()).catch(() => "");
const nodes = () => page.$eval(".mk-graph-info", (e) => e.getAttribute("data-nodes"));
const run = () => control(page, "click", ".mk-table-query button:has-text('Run')");
const waitMeta = (re) => page.waitForFunction((re) => new RegExp(re).test(document.querySelector(".mk-table-meta")?.textContent || ""), re.source, { timeout: 30000 });
try {
  await step("open folder", async () => {
    await page.goto(`http://127.0.0.1:${PORT}/`, { waitUntil: "networkidle" });
    await page.waitForSelector(".wb-workspace");
    await control(page, "click", ".mk-explorer-open button[type=submit]");
    await page.waitForFunction(() => document.querySelector(".wb-status-bar").textContent.includes("index:"), null, { timeout: 30000 });
  });
  await step("the palette offers a Datalog query on the index, not on the folder", async () => {
    await control(page, "click", ".wb-status-bar");
    await page.keyboard.press("Control+Shift+P");
    await page.waitForSelector(".mk-palette-input", { timeout: 10000 });
    const keys = (await page.$$eval(".mk-palette-item", (l) => l.map((x) => x.dataset.key))).filter((k) => k.startsWith("table.datalog:"));
    console.log("\n  commands:", keys.join(", "));
    if (!keys.some((k) => k.startsWith("table.datalog:index:")) || keys.some((k) => k.startsWith("table.datalog:folder:"))) throw new Error("wrong sources");
    await page.click(".mk-palette-item[data-key^='table.datalog:index:']");
  });
  await step("the query box opens with every node, and says which relations there are", async () => {
    await page.waitForSelector(".mk-table-sql", { timeout: 15000 });
    const q = await page.$eval(".mk-table-sql", (t) => t.value);
    if (q !== "select n, k where node(n, k)") throw new Error(`default is ${q}`);
    await page.waitForSelector(".mk-table-grid .mk-table-row", { timeout: 30000 });
    const relations = await page.$eval(".mk-table-relations", (e) => e.textContent);
    if (!relations.includes("edge(from, to, kind)")) throw new Error(relations);
  });
  await step("a rule over links answers: what Home.md reaches", async () => {
    await page.fill(".mk-table-sql", 'query reached\n  to(a, b) = edge(a, b, :Links)\n  to(a, c) = to(a, b) && edge(b, c, :Links)\n  select b where key(h, "Home.md") && to(h, b)\nend');
    await run();
    // Alpha, Beta and Missing; over Alpha's links back also Home itself and lib.rs.
    await waitMeta(/5 rows/);
    console.log("\n  meta:", await meta());
    await page.screenshot({ path: `${S}/wp20-datalog.png` });
  });
  await step("the Example button puts a closure over links in the box, and it runs", async () => {
    await page.click(".mk-table-example");
    const q = await page.$eval(".mk-table-sql", (t) => t.value);
    if (!q.startsWith("query reached")) throw new Error(q);
    await run();
    await waitMeta(/\d+ rows · 2 columns/);
    console.log("\n  meta:", await meta());
  });
  await step("a mistake names the relations of graph@1", async () => {
    await page.fill(".mk-table-sql", "select x where def(x, _)");
    await run();
    await page.waitForSelector(".mk-table-error", { timeout: 15000 });
    const e = await page.$eval(".mk-table-error", (x) => x.textContent);
    if (!e.includes("`def`") || !e.includes("graph@1 are node(n, kind)")) throw new Error(e);
  });
  await step("Show in Graph draws the answer of the index query", async () => {
    await page.fill(".mk-table-sql", 'select a, b where edge(a, b, :Links) && key(a, "Home.md")');
    await run();
    await waitMeta(/3 rows/);
    await control(page, "click", ".mk-table-graph");
    await page.waitForFunction(() => document.querySelector(".mk-graph-info")?.getAttribute("data-nodes") === "4", null, { timeout: 30000 });
    const on = await page.$eval(".mk-graph-modes .mk-btn-on", (b) => b.textContent.trim());
    if (on !== "Query") throw new Error(`mode is ${on}`);
  });
  await step("Whole shows the folder graph again, Query the answer", async () => {
    await control(page, "click", ".mk-graph-modes button:has-text('Whole')");
    await page.waitForFunction(() => Number(document.querySelector(".mk-graph-info")?.getAttribute("data-nodes")) > 4, null, { timeout: 30000 });
    await control(page, "click", ".mk-graph-modes button:has-text('Query')");
    await page.waitForFunction(() => document.querySelector(".mk-graph-info")?.getAttribute("data-nodes") === "4", null, { timeout: 30000 });
    console.log("\n  nodes:", await nodes());
  });
  await step("a database table offers sql and datalog; datalog answers with its columns", async () => {
    await control(page, "click", ".mk-tree-row >> text=data.sqlite");
    await control(page, "click", ".mk-tree-row >> text=users");
    // The index's query box stays open behind this one (with one dialect, so
    // no switch): only what is visible counts.
    const dialectBar = page.locator(".mk-table-dialects");
    await dialectBar.waitFor({ state: "attached", timeout: 20000 });
    const dialects = (await dialectBar.locator("button").allTextContents()).map((t) => t.trim());
    if (dialects.join() !== "sql,datalog") throw new Error(dialects.join());
    await control(dialectBar.locator("button", { hasText: "datalog" }), "click");
    await page.locator(".mk-table-meta:visible", { hasText: "3 rows · 2 columns" }).waitFor({ timeout: 30000 });
    const q = await page.locator(".mk-table-sql:visible").inputValue();
    console.log("\n  query:", q);
    if (!q.includes('key(a, "table:users")')) throw new Error(q);
    await page.screenshot({ path: `${S}/wp20-datalog-sqlite.png` });
  });
  console.log("\nDATALOG E2E: PASS");
} catch (e) {
  console.log("\nFAIL:", e.message);
  console.log(logs.slice(-10).join("\n"));
  await page.screenshot({ path: `${S}/wp20-fail.png` });
  process.exitCode = 1;
} finally {
  await browser.close();
}
