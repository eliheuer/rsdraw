// With Playwright and Chromium installed, run against a local rsdraw site:
// node web/test-renderers.cjs http://127.0.0.1:8794/
const assert = require('node:assert/strict');
const { chromium } = require('playwright');

const base = new URL(process.argv[2] || 'http://127.0.0.1:8794/');
const labels = { webgpu: 'WebGPU', webgl2: 'WebGL2', cpu: 'CPU' };

async function painted(page, backend) {
  await page.waitForFunction(label => document.querySelector('#renderer').textContent === label
    && document.querySelector('#loader').hidden, labels[backend]);
  await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
}

async function drawing(page) {
  await page.keyboard.press('n');
  await page.mouse.click(560, 320);
  await page.keyboard.insertText('Canvas proof');
  await page.keyboard.press('Escape');
  await page.keyboard.press('d');
  await page.mouse.move(270, 270);
  await page.mouse.down();
  await page.mouse.move(310, 375, { steps: 6 });
  await page.mouse.move(385, 280, { steps: 6 });
  await page.mouse.up();
  await page.mouse.move(400, 470);
}

async function save(page) {
  const [download] = await Promise.all([page.waitForEvent('download'), page.keyboard.press('Control+s')]);
  const chunks = [];
  for await (const chunk of await download.createReadStream()) chunks.push(chunk);
  return JSON.parse(Buffer.concat(chunks));
}

async function capture(page, backend) {
  await painted(page, backend);
  return (await page.locator('#board canvas').screenshot({ scale: 'css' })).toString('base64');
}

async function compare(page, cpu, gpu) {
  // Compare compositor screenshots so this also checks surface presentation.
  const stats = await page.evaluate(async ([cpu, gpu]) => {
    async function pixels(png) {
      const bytes = Uint8Array.from(atob(png), c => c.charCodeAt(0));
      const image = await createImageBitmap(new Blob([bytes], { type: 'image/png' }));
      const canvas = new OffscreenCanvas(image.width, image.height);
      const ctx = canvas.getContext('2d');
      ctx.drawImage(image, 0, 0);
      image.close();
      return ctx.getImageData(0, 0, canvas.width, canvas.height);
    }
    const [a, b] = await Promise.all([pixels(cpu), pixels(gpu)]);
    if (a.width !== b.width || a.height !== b.height) throw Error('Canvas dimensions differ');
    const delta = (u, i, v, j) => Math.max(...[0, 1, 2].map(k => Math.abs(u[i + k] - v[j + k])));
    function region(x0, y0, w, h) {
      let error = 0, max = 0, edges = 0, missed = 0;
      for (let y = y0; y < y0 + h; y++) for (let x = x0; x < x0 + w; x++) {
        const i = (y * a.width + x) * 4;
        const diff = delta(a.data, i, b.data, i);
        error += diff;
        max = Math.max(max, diff);
        if (Math.max(delta(a.data, i, a.data, i - 4), delta(a.data, i, a.data, i - 4 * a.width)) > 30) {
          edges++;
          if (diff > 38) missed++;
        }
      }
      return { mean: error / (w * h), max, edges, missed: missed / edges };
    }
    return {
      canvas: region(1, 1, a.width - 2, a.height - 2),
      drawing: region(240, 145, 450, 270),
    };
  }, [cpu, gpu]);
  for (const region of Object.values(stats)) {
    assert.ok(region.edges > 200 && region.mean < 3 && region.missed < 0.08, JSON.stringify(stats));
  }
  return stats;
}

async function checkRepeatedPan(page, backend) {
  // Use enough finished ink to exercise retained GPU rendering.
  const points = Array.from({ length: 1024 }, (_, i) => ({
    x: i / 4, y: 10 * Math.sin(i / 20), z: 0.5,
  }));
  const shapes = Array.from({ length: 12 }, (_, i) => ({
    id: i + 1, x: 50 + (i % 2) * 280, y: 80 + Math.floor(i / 2) * 56,
    kind: { type: 'draw', closed: false, complete: true, points },
  }));
  const doc = { version: 1, next_id: 13, pages: [{ name: 'Ink', shapes }] };
  await page.locator('#open-file').setInputFiles({
    name: 'retained-ink.rsdraw', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(doc)),
  });
  await page.waitForFunction(() => document.title.includes('retained-ink.rsdraw'));
  const board = page.locator('#board');
  async function panAndCapture(dx) {
    await board.evaluate((board, deltaX) => board.dispatchEvent(new WheelEvent('wheel', {
      bubbles: true, cancelable: true, clientX: 500, clientY: 340, deltaX,
    })), dx);
    return capture(page, backend);
  }
  const start = await panAndCapture(6);
  const moved = await panAndCapture(4);
  const returned = await panAndCapture(-4);
  assert.ok(start !== moved, 'Panning must move finished ink');
  const { canvas } = await compare(page, start, returned);
  assert.ok(canvas.max <= 5, 'Returning to the same camera changed ink or toolbar opacity: ' + JSON.stringify(canvas));
}

async function run() {
  const browser = await chromium.launch({ channel: process.env.RSDRAW_CHROMIUM_CHANNEL || undefined });
  try {
    let reference, original;
    for (const backend of ['cpu', 'webgl2', 'webgpu']) {
      const page = await browser.newPage({
        viewport: { width: 960, height: 680 }, deviceScaleFactor: Number(process.env.RSDRAW_TEST_DPR || 1),
      });
      const errors = [];
      page.on('pageerror', e => errors.push(e.message));
      await page.addInitScript(() => {
        if (!window.GPUAdapter) return;
        const request = GPUAdapter.prototype.requestDevice;
        GPUAdapter.prototype.requestDevice = async function (...args) {
          const device = await request.apply(this, args);
          window.testDevice = device;
          window.testAdapter = this.info?.description || this.info?.architecture;
          return device;
        };
      });
      const url = new URL(base);
      url.searchParams.set('renderer', backend);
      await page.goto(url.href);
      await painted(page, backend);
      await drawing(page);
      assert.match(await page.title(), /\(edited\)/);
      const png = await capture(page, backend);
      if (backend === 'cpu') {
        reference = png;
        original = await save(page);
        assert.equal(original.pages[0].shapes.length, 2);
        assert.ok(JSON.stringify(original).includes('Canvas proof'));
      } else {
        console.log(backend, await compare(page, reference, png));
      }
      if (backend === 'webgl2') assert.deepEqual(await save(page), original);
      if (backend === 'webgpu') {
        console.log('WebGPU adapter:', await page.evaluate(() => window.testAdapter));
        await page.evaluate(() => window.testDevice.destroy());
        await compare(page, reference, await capture(page, 'webgl2'));
        assert.match(await page.title(), /\(edited\)/);
        await page.evaluate(() => document.querySelector('#board canvas').getContext('webgl2')
          .getExtension('WEBGL_lose_context').loseContext());
        await compare(page, reference, await capture(page, 'cpu'));
        assert.match(await page.title(), /\(edited\)/);
        assert.deepEqual(await save(page), original);
        await page.keyboard.press('Control+z');
        assert.equal((await save(page)).pages[0].shapes.length, 1);
        await page.keyboard.press('Control+Shift+z');
        assert.deepEqual(await save(page), original);
      }
      assert.deepEqual(errors, []);
      await page.close();
    }
    for (const backend of ['webgl2', 'webgpu']) {
      const page = await browser.newPage({ viewport: { width: 960, height: 680 }, deviceScaleFactor: 2 });
      const url = new URL(base);
      url.searchParams.set('renderer', backend);
      await page.goto(url.href);
      await painted(page, backend);
      await checkRepeatedPan(page, backend);
      await page.close();
    }
    for (const expected of ['webgl2', 'cpu']) {
      const page = await browser.newPage();
      await page.addInitScript(disableGL => {
        if (window.GPU) GPU.prototype.requestAdapter = async () => null;
        if (disableGL) {
          const get = HTMLCanvasElement.prototype.getContext;
          HTMLCanvasElement.prototype.getContext = function (type, ...args) {
            return type === 'webgl2' ? null : get.call(this, type, ...args);
          };
        }
      }, expected === 'cpu');
      await page.goto(base.href);
      await painted(page, expected);
      await page.close();
    }
    console.log('Device loss, context loss, history and unavailable-adapter startup passed');
  } finally {
    await browser.close();
  }
}

run().catch(err => { console.error(err); process.exitCode = 1; });
