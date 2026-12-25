import { control } from './chrome-controls.mjs';
import { clickNativeCommand } from "./native-toolbar.mjs";
import {firefox} from 'playwright';
import fs from 'node:fs';
import assert from 'node:assert/strict';

const root = process.env.M1_ROOT;
if (!root) throw Error('M1_ROOT must name a disposable fixture');
const original = '---\r\n# keep comment\r\ntitle: "Properties"\r\ntags: [demo]\r\naliases:\r\n  - 猫\r\n\r\n---  \r\n\r\n# Body 😀\r\nPreserve **body** and [[Home]].\r\n';
fs.writeFileSync(`${root}/PropertiesPreview.md`, original);
fs.writeFileSync(`${root}/PropertiesOther.md`, '# Other\r\n');
const browser = await firefox.launch();
const context = await browser.newContext({viewport: {width: 1500, height: 1100}});
await context.addInitScript(() => localStorage.setItem('moonkale.settings', JSON.stringify({extensions: {enabled: ['dev.moonkale.editor-code-native']}, editor: {implementation: 'native', markdown_rich: false}})));
const page = await context.newPage(); const errors = [];
page.on('pageerror', error => errors.push(error.message));
const panel = () => page.locator('.mk-crust[data-editor="rust"]:visible');
const input = () => panel().locator('.mk-editor-core-input-sink');
const yaml = () => panel().locator('.mk-properties-yaml');
const ready = () => page.waitForFunction(() => {
  const runs = [...document.querySelectorAll('.mk-crust .mk-proportional-run')].filter(run => run.getBoundingClientRect().height > 0);
  return runs.length && runs.every(run => run.dataset.ready === 'true' && run.dataset.fontLoading === 'false');
});
const save = async () => {
  await input().focus(); await page.keyboard.press('Control+s');
  await page.waitForFunction(() => ![...document.querySelectorAll('.mk-crust')].filter(el => el.getBoundingClientRect().height > 0).some(el => el.querySelector('.mk-editor-dirty')));
};
// The file as it is now, not as it will be: a save is over when the dot is gone. A failure names
// the step, whether the text came later, and where the focus was (WP-80).
const holds = async (file, wanted, step) => {
  const read = () => fs.readFileSync(`${root}/${file}`, 'utf8'); const found = read();
  if (found === wanted) return;
  const focus = await page.evaluate(() => `${document.activeElement?.tagName}.${document.activeElement?.className}`);
  await new Promise(resolve => setTimeout(resolve, 3000));
  throw Error(`${step}: ${file} was ${JSON.stringify(found)}, 3 s later ${read() === wanted ? 'as wanted' : JSON.stringify(read())}; wanted ${JSON.stringify(wanted)}; focus ${focus}`);
};
try {
  await page.goto(`http://127.0.0.1:${process.env.PORT ?? 8094}/`, {waitUntil: 'networkidle'});
  await page.waitForSelector('.wb-workspace'); await control(page, 'click', '.mk-explorer-open button[type=submit]');
  await page.waitForFunction(() => document.querySelector('.wb-status-bar')?.textContent.includes('index:'));
  await control(page.locator('.mk-tree-file').filter({hasText: 'PropertiesPreview.md'}), 'click'); await input().waitFor();
  await clickNativeCommand(panel().locator('.mk-native-preview'));
  await input().focus(); await page.keyboard.press('Control+End'); await ready();
  assert.equal(await panel().locator('.mk-editor-core-row[data-line="0"]').count(), 0);
  assert.match(await panel().locator('.mk-properties-summary').textContent(), /title: Properties.*tags: \[demo\].*aliases/);
  await control(panel().locator('.mk-properties-head'), 'click');
  const initialYaml = await yaml().inputValue();
  await control(yaml(), 'fill', initialYaml.replace('[demo]', '[demo, edited]'));
  await holds('PropertiesPreview.md', original, 'a draft is not written');
  await yaml().focus(); await page.keyboard.press('Control+s');
  await yaml().waitFor({state: 'hidden'});
  const changed = original.replace('[demo]', '[demo, edited]');
  await page.waitForFunction(() => ![...document.querySelectorAll('.mk-crust')].some(el => el.querySelector('.mk-editor-dirty')));
  await holds('PropertiesPreview.md', changed, 'the draft is saved');
  await input().focus(); await page.keyboard.press('Control+z'); await save();
  await holds('PropertiesPreview.md', original, 'undo is saved');
  await page.keyboard.press('Control+Shift+z'); await save();
  await holds('PropertiesPreview.md', changed, 'redo is saved');

  await control(panel().locator('.mk-properties-head'), 'click'); await control(yaml(), 'fill', 'title: Discarded');
  await page.keyboard.press('Escape'); await save();
  await holds('PropertiesPreview.md', changed, 'a discarded draft is not saved');
  // An input method may end its composition before the last input event (Firefox 162): what it typed stays.
  await control(panel().locator('.mk-properties-head'), 'click');
  const composed = await yaml().evaluate(async box => {
    const wanted = box.value.replace('edited', '編集');
    box.dispatchEvent(new CompositionEvent('compositionstart', {bubbles: true})); await new Promise(requestAnimationFrame);
    box.value = wanted;
    box.dispatchEvent(new CompositionEvent('compositionend', {bubbles: true, data: '編集'}));
    await new Promise(resolve => setTimeout(resolve, 200));
    box.dispatchEvent(new InputEvent('input', {bubbles: true, data: '編集', inputType: 'insertCompositionText'}));
    return [box.value, wanted];
  });
  assert.equal(composed[0], composed[1]);
  await yaml().focus(); await page.keyboard.press('Escape'); await save();
  await holds('PropertiesPreview.md', changed, 'a discarded composition is not saved');
  await clickNativeCommand(panel().locator('.mk-native-preview'));
  assert.equal(await panel().locator('.mk-native-properties').count(), 0);
  await input().focus(); await page.keyboard.press('Control+Home');
  await panel().locator('.mk-editor-core-row[data-line="0"]').waitFor();
  assert.equal(await panel().locator('.mk-editor-core-row[data-line="0"]').count(), 1);
  await clickNativeCommand(panel().locator('.mk-native-preview'));

  await control(page.locator('.mk-tree-file').filter({hasText: 'PropertiesOther.md'}), 'click'); await input().waitFor();
  // The previous document's editor stays visible until the new one mounts;
  // give it a moment, then the assertion below reports what is shown.
  await page.waitForFunction(() => [...document.querySelectorAll('.mk-crust[data-editor="rust"]')].some(e => e.checkVisibility()
    && e.querySelector('.mk-properties-summary')?.textContent === 'none'), null, { timeout: 5000 }).catch(() => {});
  assert.equal(await panel().locator('.mk-properties-summary').textContent(), 'none');
  await control(panel().locator('.mk-properties-head'), 'click'); await control(yaml(), 'fill', 'title: Other\naliases: [one, two]');
  await control(panel().locator('.mk-properties-apply'), 'click'); await save();
  await holds('PropertiesOther.md', '---\r\ntitle: Other\r\naliases: [one, two]\r\n---\r\n# Other\r\n', 'front matter is added');
  await control(panel().locator('.mk-properties-head'), 'click'); await control(yaml(), 'fill', '');
  await control(panel().locator('.mk-properties-apply'), 'click'); await save();
  await holds('PropertiesOther.md', '# Other\r\n', 'front matter is removed');
  await holds('PropertiesPreview.md', changed, 'the other file is left alone');
  assert.deepEqual(errors, []); console.log('LIVE PREVIEW PROPERTIES E2E: PASS');
} finally { await browser.close(); }
