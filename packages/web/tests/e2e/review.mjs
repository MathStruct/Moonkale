// WP-80: flashcards and exercises of the MathStruct sites. The site is this file: every request to
// mathstruct.org is answered here. Published HTML is rebuilt before it is shown (ADR-0033), an
// answer survives a reload, and the history goes out as a file and comes back.
import * as playwright from "playwright";
import crypto from "node:crypto";
import fs from "node:fs";
const S = process.env.M1_SHOTS ?? ".";
const PORT = process.env.PORT ?? 8080;
const TAB = ".wb-tab:has-text('Review')";
const SITE = "mathstruct.org/CategoryTheory-ML-Wiki";

const katex = '<span class="katex"><span class="katex-mathml"><math xmlns="http://www.w3.org/1998/Math/MathML"><mi>x</mi></math></span><span class="katex-html" aria-hidden="true"><span class="base"><span class="strut" style="height:0.4306em;"></span><span class="mord mathnormal">x</span></span></span></span>';
const item = (id, more) => ({ id, kind: "flashcard", ask: "recall", title: `Card ${id}`, front: `<p>Front of ${id}</p>`, back: `<p>Back of ${id}</p><pre><code><span data-line=""><span class="token" style="--shiki-light:#112233;--shiki-dark:#ddeeff">let</span></span></code></pre>`, hash: `h-${id}`, ...more });
const pages = {
  Basics: [item("b1", {
    front: `<p id="own" onclick="window.ran=1">What is ${katex}?</p><script>window.ran=1</script><img src="x" onerror="window.ran=1"><iframe srcdoc="x"></iframe><a href="javascript:window.ran=1">bad</a> <a href="https://mathstruct.org/A">good</a>`,
  })],
  "Chapter 1": [
    item("c1", { kind: "exercise", ask: "solve", title: "Exercise 1", hints: ["<p>First hint</p>", "<p>Second hint</p>"], hidden: true }),
    item("c2", { ask: "fill", front: '<p>A <span class="text-highlight" data-gap="1">functor</span> maps <span class="text-highlight" data-gap="2">arrows</span></p>', back: "", gaps: 2 }),
  ],
};
const files = {};
for (const [page, items] of Object.entries(pages))
  files[`static/items/${page}.json`] = JSON.stringify({ format: 1, page, title: page, lang: "en", items });
const hash = (text) => crypto.createHash("sha256").update(text).digest("hex").slice(0, 16);
files["static/items.json"] = JSON.stringify({
  format: 1, site: SITE, title: "A wiki", requires: { "Chapter 1": [{ page: "Basics", title: "Basics" }] },
  pages: Object.entries(pages).map(([page, items]) => ({ page, title: page, hash: hash(files[`static/items/${page}.json`]), items: items.map(({ id, kind }) => ({ id, kind })) })),
});

const browser = await playwright[process.env.MOONKALE_BROWSER ?? "firefox"].launch();
const context = await browser.newContext({ viewport: { width: 1400, height: 900 }, acceptDownloads: true });
const asked = [];
let down = false;
await context.route("https://**/*", (route) => {
  const url = new URL(route.request().url());
  asked.push(url.href);
  if (down) return route.abort();
  const path = decodeURIComponent(url.pathname).replace("/CategoryTheory-ML-Wiki/", "");
  const body = url.hostname === "mathstruct.org" ? files[path] : undefined;
  return route.fulfill({ status: body ? 200 : 404, body: body ?? "", contentType: "application/json", headers: { "access-control-allow-origin": "*" } });
});
const page = await context.newPage();
page.on("pageerror", (e) => console.log("  page error:", String(e).slice(0, 300)));
page.on("dialog", (d) => { throw new Error("dialog: " + d.message()); });
const step = async (n, f) => { process.stdout.write(`- ${n} … `); await f(); console.log("ok"); };
const equal = (a, b, what) => { if (JSON.stringify(a) !== JSON.stringify(b)) throw new Error(`${what}: ${JSON.stringify(a)}, expected ${JSON.stringify(b)}`); };
const card = (id) => page.waitForSelector(`.mk-review-card[data-card="${SITE}/${id}"]`, { timeout: 10000 });
const idle = () => page.waitForSelector('.mk-review-side[data-busy="false"][data-loaded="true"]', { timeout: 15000 });
const open = async () => {
  await page.goto(`http://127.0.0.1:${PORT}/`, { waitUntil: "networkidle" });
  await page.waitForSelector(".wb-workspace");
};
const showPanel = async () => {
  if (!(await page.locator(".mk-review-side").isVisible())) await page.click(TAB);
  await idle();
};
const grade = (name) => page.click(`.mk-review-grade[data-grade="${name}"]`);

try {
  await step("off until enabled; nothing is asked of the site before that", async () => {
    await open();
    await page.waitForSelector("#mk-rail-extensions", { timeout: 15000 });
    if (await page.locator(TAB).count()) throw new Error("the panel is there");
    await page.click("#mk-rail-extensions");
    await page.locator(".mk-extensions .mk-settings-ext:has(.mk-settings-ext-name:text-is('Review')) input[type=checkbox]").first().click();
    await page.waitForSelector(TAB, { timeout: 10000 });
    await showPanel();
    equal(asked.filter((u) => u.includes("mathstruct.org")), [], "requests");
  });
  await step("choose a collection; what it builds on is offered and asked first", async () => {
    await page.click(".mk-review-choose");
    await page.waitForSelector(".mk-review-offers", { timeout: 15000 });
    await page.click(`.mk-review-offers li[data-collection="${SITE}/Chapter 1"] button`);
    await page.waitForSelector(".mk-review-missing", { timeout: 15000 });
    await idle();
    await page.click(".mk-review-missing button");
    await page.waitForSelector(".mk-review-missing", { state: "detached", timeout: 15000 });
    await idle();
    await page.click(".mk-review-choose");
    if (/⁨|⁩/.test(await page.textContent(".mk-review-counts"))) console.log("(isolates in the text)");
    await page.screenshot({ path: `${S}/review-side.png` });
    await page.click(".mk-review-start");
    await card("Basics#b1");
  });
  await step("published HTML is shown and does nothing", async () => {
    const text = page.locator(".mk-review-text").first();
    equal(await text.locator("script, iframe, img, [onclick], [onerror], #own").count(), 0, "foreign elements");
    equal(await text.locator("a[href]").evaluateAll((l) => l.map((a) => [a.getAttribute("href"), a.target])), [["https://mathstruct.org/A", "_blank"]], "links");
    await page.locator(".mk-review-text p").first().click();
    equal(await page.evaluate(() => window.ran), undefined, "a script ran");
    const font = await text.locator(".katex .mathnormal").evaluate((e) => getComputedStyle(e).fontFamily);
    // the site's KaTeX is older than the app's, and its struts have another name there
    equal(await text.locator(".katex .strut").evaluate((e) => getComputedStyle(e).display), "inline-block", "a strut");
    if (!/KaTeX_Math/.test(font)) throw new Error("the formula has no style: " + font);
  });
  await step("show, grade with a key; the back is hidden before", async () => {
    equal(await page.locator(".mk-review-back").count(), 0, "back");
    await page.click(".mk-review-show");
    await page.waitForSelector(".mk-review-back");
    equal(await page.locator(".mk-review-back .token").evaluate((e) => getComputedStyle(e).color), "rgb(221, 238, 255)", "the code's colour in the dark theme");
    equal((await page.locator(".mk-review-grade small").allTextContents()).length, 4, "grades");
    await page.screenshot({ path: `${S}/review-card.png` });
    await page.keyboard.press("3");
    await card("Chapter 1#c1");
  });
  await step("hints one by one; kept hidden, it is open", async () => {
    await page.click(".mk-review-hint");
    await page.waitForSelector("text=First hint");
    equal(await page.locator("text=Second hint").count(), 0, "second hint");
    await page.click(".mk-review-hide");
    await card("Chapter 1#c2~1");
    await showPanel();
    equal(await page.locator(".mk-review-open li").count(), 1, "open");
  });
  await step("a gap is hidden until shown, the other one is text", async () => {
    equal(await page.locator(".mk-gap").evaluateAll((l) => l.map((e) => [e.textContent, getComputedStyle(e).color, e.getAttribute("aria-hidden")])), [["functor", "rgba(0, 0, 0, 0)", "true"]], "gap");
    await page.click(".mk-review-show");
    await page.waitForSelector(".mk-gap-shown");
    await grade("again");
    // the second gap of the card waits for another day
    await page.waitForSelector(".mk-review[data-left='0']");
  });
  await step("undo brings the card back", async () => {
    await page.click(".mk-review-undo");
    await card("Chapter 1#c2~1");
    await page.click(".mk-review-later");
    await page.click(".mk-review-again");
    await page.click(".mk-review-show");
    await grade("easy");
    await page.waitForSelector(".mk-review[data-left='0']");
  });
  let exported;
  await step("the history survives a reload and is exported as the app's file", async () => {
    await open();
    await showPanel();
    equal(await page.locator(".mk-review-open li").count(), 1, "open");
    equal(await page.locator(".mk-review-start").count(), 0, "something to ask");
    const [download] = await Promise.all([page.waitForEvent("download"), page.click(".mk-review-export")]);
    exported = `${S}/review.events.jsonl`;
    await download.saveAs(exported);
    const [header, ...events] = fs.readFileSync(exported, "utf8").trim().split("\n").map((l) => JSON.parse(l));
    equal(header, { format: "mathstruct-events", version: 1 }, "header");
    equal(events.map((e) => e.answer ?? e.type).sort(), ["again", "easy", "good", "not-now", "undo", "unknown-hidden"], "events");
    const hidden = events.find((e) => e.answer === "unknown-hidden");
    equal([hidden.item, hidden.hash, hidden.revealed, hidden.hints], [`${SITE}/Chapter 1#c1`, "h-c1", false, 1], "an event");
    if (!(hidden.ms > 0) || new Set(events.map((e) => e.device)).size !== 1) throw new Error("ms or device");
  });
  await step("a file with more and with what is here already is united", async () => {
    const lines = fs.readFileSync(exported, "utf8").trim().split("\n");
    const at = new Date(Date.now() + 1000).toISOString();
    lines.push(JSON.stringify({ id: "other", type: "answer", at, device: "app", item: `${SITE}/Chapter 1#c1`, hash: "h-c1", answer: "good", revealed: true, hints: 0, ms: 1, later: { kept: true } }), "broken");
    fs.writeFileSync(exported, lines.join("\n"));
    await page.setInputFiles(".mk-review-import input", exported);
    await page.waitForSelector(".mk-review-side .mk-review-said");
    const said = (await page.textContent(".mk-review-said")).replace(/[⁨⁩]/g, "");
    equal(said.trim(), "1 added, 6 already here. 1 lines could not be read.", "said");
    equal(await page.locator(".mk-review-open li").count(), 0, "open");
  });
  await step("a collection taken away leaves its answers; no other host is asked", async () => {
    const count = asked.length;
    await page.locator(".mk-review-chosen li").first().locator("button").click();
    await idle();
    equal(await page.locator(".mk-review-chosen li").count(), 1, "collections");
    if (asked.length === count) throw new Error("the lists were not asked for");
    if (!(await page.textContent(".mk-review-history")).replace(/[⁨⁩]/g, "").includes("7 entries")) throw new Error("the history changed");
    // the app's own font is not ours
    const elsewhere = asked.filter((u) => !/^https:\/\/(mathstruct\.org|fonts\.googleapis\.com)\//.test(u));
    equal(elsewhere, [], "other hosts");
  });
  await step("without the network a new collection says so, and nothing is lost", async () => {
    await page.click(".mk-review-choose");
    const add = page.locator(".mk-review-offers li button");
    await add.first().waitFor();
    down = true;
    await add.first().click();
    await page.waitForSelector(".mk-review-side .mk-review-said:has-text('could not be downloaded')");
    await idle();
    equal(await page.locator(".mk-review-chosen > ul:first-of-type li").count(), 1, "collections");
  });
} catch (e) {
  console.log("FAILED:", e.message);
  await page.screenshot({ path: `${S}/review-failed.png` });
  process.exitCode = 1;
} finally {
  await browser.close();
}
