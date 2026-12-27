// WP-19: a Sophia store's annotations as layers of the graph. The server must
// be built with the `sophia` feature; run-all.sh seeds the store with
// `annotations_fixture`.
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { readFile } from "node:fs/promises";
import { control } from "./chrome-controls.mjs";
import { decode } from "./pnglit.mjs";
const S = process.env.M1_SHOTS ?? ".";
const PORT = process.env.PORT ?? 8080;
const root = process.env.M1_ROOT;
const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1500, height: 900 } });
const logs = [];
page.on("console", (m) => logs.push(m.text().slice(0, 300)));
const step = async (n, f) => { process.stdout.write(`- ${n} … `); await f(); console.log("ok"); };
const view = (f, arg) => page.evaluate(([src, a]) => new Function("v", "a", `return (${src})(v, a)`)(Object.values(window.moonkale.graphViews)[0], a), [f.toString(), arg]);
let graph;
try {
  await step("open the store and draw it", async () => {
    await page.goto(`http://127.0.0.1:${PORT}/`, { waitUntil: "networkidle" });
    await page.waitForSelector(".wb-workspace");
    await page.fill(".mk-explorer-open input", `${root}/annotations.sophia`);
    await page.click(".mk-explorer-open button[type=submit]");
    const source = `sophia:${root}/annotations.sophia`;
    await page.locator(".mk-source-label", { hasText: /^annotations$/ }).waitFor();
    await page.click(".wb-tab[id^='wb-tab-graph']");
    await page.waitForSelector(`.mk-graph-source option[value='${source}']`, { state: "attached" });
    await control(page, "selectOption", ".mk-graph-source", source);
    await page.waitForFunction(() => Number(document.querySelector(".mk-graph-info")?.dataset.nodes) > 5);
    await page.waitForFunction(() => /gl|gpu/i.test(document.querySelector(".mk-graph-info")?.dataset.backend || ""), null, { timeout: 30000 });
    const response = await page.request.post(`http://127.0.0.1:${PORT}/api/sources/query`, { data: { source, q: { All: { limit: 10000, kinds: null } } } });
    const body = await response.json();
    graph = body.Ok ?? body;
  });
  const kind = (n) => n.props?.sophia_kind?.Text;
  const node = (k) => graph.nodes.find((n) => kind(n) === k);
  await step("each kind of claim has its layer, with a toggle", async () => {
    for (const [layer, label] of [["proofs", "Proofs (1)"], ["checks", "Checks (1)"], ["other", "Other claims (1)"]]) {
      const toggle = page.locator(`[data-layer='annotations-${layer}']`);
      assert.equal((await toggle.textContent()).trim(), label);
      assert(await toggle.locator("input").isChecked());
    }
    assert.equal(await page.locator("[data-layer='annotations-tests']").count(), 0);
  });
  await step("a label names the status and an earlier version; the payload stays in the store", async () => {
    assert.match(node("proof").label, /^proof \(checked, earlier version\) /);
    assert.equal(node("proof").props.checker.Text, "kernel");
    assert.equal(node("doc").props.asserted_by.Text, "ann");
    assert.equal(node("doc").props.checker, undefined);
    assert(!JSON.stringify(graph).includes("proof of sample.add"));
  });
  const at = async (id) => {
    const box = await page.locator(".mk-graph-overlay").boundingBox();
    const p = await view((v, id) => Array.from(v.node_screen_position(id) ?? []), id);
    return p.length ? [box.x + p[0], box.y + p[1]] : null;
  };
  const settled = () => page.waitForFunction(() => Object.values(window.moonkale.graphViews)[0].layout_state()[0] === 0, null, { timeout: 60000 });
  await step("selecting a definition lists what is claimed, of it and of an earlier version", async () => {
    await settled();
    const edge = graph.edges.find((e) => e.kind?.Custom === "Annotates" && e.from === node("doc").id);
    await view((v) => v.fit());
    await page.waitForTimeout(800);
    await page.mouse.click(...(await at(edge.to)));
    const list = page.locator(".mk-graph-annotations");
    await list.waitFor();
    const text = await list.innerText();
    assert.match(text, /doc · asserted, not checked\n+Claimed by ann/);
    assert.match(text, /proof · checked\n+Checker: kernel 3\n+About an earlier version of sample\.add/);
    assert(!/check-failed/.test(text), text);
    await page.screenshot({ path: `${S}/graph-annotations.png` });
  });
  await step("a layer switched off takes its nodes out of reach, and comes back", async () => {
    const id = node("proof").id;
    const hit = async () => {
      const box = await page.locator(".mk-graph-overlay").boundingBox();
      const p = await at(id);
      await page.mouse.move(p[0] - 30, p[1] - 30);
      await page.mouse.move(p[0], p[1]);
      await page.waitForTimeout(400);
      return (await page.locator(".mk-graph-popup-title").allInnerTexts()).join(" ");
    };
    assert.match(await hit(), /^proof /);
    await control(page, "click", "[data-layer='annotations-proofs'] input");
    await page.keyboard.press("Escape");
    await page.waitForTimeout(300);
    assert(!/^proof /.test(await hit()), "the hidden proof still answers");
    await control(page, "click", "[data-layer='annotations-proofs'] input");
    await page.keyboard.press("Escape");
    await page.waitForTimeout(300);
    assert.match(await hit(), /^proof /);
  });
  await step("after leaving an e-graph, a change of theme recolours the annotations", async () => {
    const count = () => view((v) => v.node_count());
    const drawn = await count();
    await control(page, "click", 'button[title="Paste a stack trace or compiler output and draw it"]');
    await control(page, "fill", ".mk-graph-paste-text", await readFile(`${process.env.MOONKALE_REPO}/packages/graph-render/fixtures/egraph.json`, "utf8"));
    await control(page, "click", ".mk-egraph-load");
    await page.waitForFunction((n) => Object.values(window.moonkale.graphViews)[0].node_count() !== n, drawn);
    const classes = await count();
    // In the e-graph view, the theme must not bring the store's graph back.
    await page.evaluate(() => window.dispatchEvent(new Event("moonkale-theme")));
    await page.waitForTimeout(300);
    assert.equal(await count(), classes);
    await control(page.getByRole("button", { name: "Back to sources", exact: true, includeHidden: true }), "click");
    await page.waitForFunction((n) => Object.values(window.moonkale.graphViews)[0].node_count() === n, drawn);
    await settled();
    await view((v) => v.fit());
    await page.waitForTimeout(800);
    // How many pixels of the proof's disc are the colour now given to `checked`.
    const magenta = async () => {
      await page.mouse.move(0, 0);
      const [x, y] = await at(node("proof").id);
      const { width, height, bpp, data } = decode(await page.screenshot({ clip: { x: x - 3, y: y - 3, width: 6, height: 6 } }));
      let n = 0;
      for (let i = 0; i < width * height; i++) n += data[i * bpp] > 200 && data[i * bpp + 1] < 80 && data[i * bpp + 2] > 200 ? 1 : 0;
      return n;
    };
    assert.equal(await magenta(), 0);
    await page.evaluate(() => {
      document.querySelector(".mk-graph-host").style.setProperty("--mk-good", "#ff00ff");
      window.dispatchEvent(new Event("moonkale-theme"));
    });
    await page.waitForTimeout(500);
    assert((await magenta()) > 4, "the proof kept its old colour");
  });
  console.log("GRAPH ANNOTATIONS E2E: PASS");
} catch (error) {
  console.error(error, logs.slice(-10));
  await page.screenshot({ path: `${S}/graph-annotations-fail.png` });
  process.exitCode = 1;
} finally {
  await browser.close();
}
