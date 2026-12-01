// Usage: node web/test-editor.cjs http://localhost:8794/
// Set RSDRAW_TEST_BROWSER and RSDRAW_TEST_RENDERER to test a specific engine and backend.
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const { chromium, firefox, webkit } = require('playwright');

async function main() {
  const url = new URL(process.argv[2] || 'http://localhost:8794/');
  const engine = process.env.RSDRAW_TEST_BROWSER || 'chromium';
  const renderer = process.env.RSDRAW_TEST_RENDERER || 'cpu';
  const browserType = { chromium, firefox, webkit }[engine];
  assert(browserType, 'RSDRAW_TEST_BROWSER must be chromium, firefox, or webkit');
  assert(['cpu', 'webgl2', 'webgpu', 'auto'].includes(renderer), 'Unknown requested renderer');
  url.searchParams.set('renderer', renderer);
  const browser = await browserType.launch(engine === 'chromium' ? {channel: process.env.RSDRAW_CHROMIUM_CHANNEL} : {});
  try {
    const errors = [];
    async function openEditor() {
      const page = await browser.newPage({viewport: {width: 1000, height: 720}});
      page.on('pageerror', error => errors.push(String(error)));
      page.on('dialog', dialog => dialog.accept());
      await page.goto(url.href);
      await page.locator('#board canvas').waitFor();
      await page.locator('#loader').waitFor({state: 'hidden'});
      const active = (await page.locator('#renderer').innerText()).toLowerCase();
      assert(['cpu', 'webgl2', 'webgpu'].includes(active));
      if (renderer !== 'auto') assert.equal(active, renderer);
      return page;
    }
    let page = await openEditor();
    const active = await page.locator('#renderer').innerText();
    const shortcut = process.platform === 'darwin' ? 'Meta' : 'Control';
    async function save() {
      const downloading = page.waitForEvent('download');
      await page.keyboard.press(shortcut + '+s');
      const file = await downloading;
      return JSON.parse(await fs.readFile(await file.path(), 'utf8'));
    }
    async function drag(x, y, ex, ey) {
      await page.mouse.move(x, y); await page.mouse.down();
      await page.mouse.move(ex, ey, {steps: 8}); await page.mouse.up();
    }
    await page.keyboard.press('r');
    await drag(180, 200, 300, 290);
    await page.keyboard.press('d');
    await drag(350, 230, 490, 320);
    await page.keyboard.press('t');
    await page.mouse.click(400, 400);
    await page.locator('#text-entry').pressSequentially('First drawing');
    await page.keyboard.insertText(' · שלום');
    await page.keyboard.press('Escape');
    const original = await save();
    const shapes = original.pages[0].shapes;
    assert.equal(shapes.length, 3);
    assert.match(JSON.stringify(shapes), /First drawing · שלום/);

    await page.keyboard.press('e');
    await drag(370, 210, 370, 310);
    assert.equal((await save()).pages[0].shapes.length, 2);
    await page.keyboard.press(shortcut + '+z');
    assert.deepEqual((await save()).pages[0].shapes, shapes);
    await page.keyboard.press(shortcut + '+Shift+z');
    assert.equal((await save()).pages[0].shapes.length, 2);

    await page.keyboard.press(shortcut + '+n');
    assert.equal((await save()).pages[0].shapes.length, 0);
    const choosing = page.waitForEvent('filechooser');
    await page.keyboard.press(shortcut + '+o');
    await (await choosing).setFiles({name: 'roundtrip.rsdraw', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(original))});
    await page.waitForFunction(() => document.title.includes('roundtrip.rsdraw'));
    assert.deepEqual((await save()).pages[0].shapes, shapes);
    const exporting = page.waitForEvent('download');
    await page.keyboard.press(shortcut + '+Shift+e');
    const png = await fs.readFile(await (await exporting).path());
    assert.equal(png.subarray(0,8).toString('hex'), '89504e470d0a1a0a');
    assert(png.length > 1000);

    await page.setViewportSize({width: 390, height: 720});
    await page.keyboard.press('r');
    await drag(80, 260, 180, 390);
    assert.equal((await save()).pages[0].shapes.length, 4);
    // Isolate the connector proof from the preceding file-transfer sequence.
    await page.close();
    page = await openEditor();
    await page.keyboard.press('r');
    await drag(180, 200, 280, 300);
    await page.keyboard.press('r');
    await drag(450, 200, 550, 300);
    await page.keyboard.press('a');
    await drag(230, 250, 500, 250);
    const connected = (await save()).pages[0];
    const [left, right, arrow] = connected.shapes;
    assert.equal(arrow.kind.type, 'arrow');
    assert.deepEqual(connected.bindings.map(b => b.target), [left.id, right.id]);
    await page.keyboard.press('v');
    await drag(180, 240, 220, 260);
    const moved = (await save()).pages[0];
    assert.notDeepEqual(moved.shapes[0], left);
    assert.notDeepEqual(moved.shapes[2].kind.start, arrow.kind.start);
    assert.deepEqual(moved.bindings, connected.bindings);
    await page.keyboard.press(shortcut + '+z');
    assert.deepEqual((await save()).pages[0], connected);
    assert.deepEqual(errors, []);
    console.log(`Passed browser input, text, eraser, history, files, PNG, narrow-viewport and arrow-binding checks on ${engine} ${browser.version()} (${active}).`);
  } finally { await browser.close(); }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
