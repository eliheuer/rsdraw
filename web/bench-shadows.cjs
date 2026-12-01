// With Playwright and Chromium installed, pass two running release builds:
// node web/bench-shadows.cjs http://localhost:8798/baseline/ http://localhost:8798/candidate/
const assert = require('node:assert/strict');
const { chromium } = require('playwright');

const points = Array.from({ length: 64 }, (_, i) => ({
  x: i * 2, y: Math.round(1200 * Math.sin(i / 6)) / 100, z: 0.5,
}));
const small = [
  [100, 120, { type: 'note', text: 'Layout and notes' }],
  [370, 120, { type: 'geo', geo: 'rectangle', w: 180, h: 72, text: 'Editor' }],
  [405, 255, { type: 'geo', geo: 'ellipse', w: 155, h: 70, text: 'Render' }],
  [180, 320, { type: 'line', points: [[0, 0], [40, 45], [175, 45]] }],
  [180, 350, { type: 'draw', closed: false, complete: true, points }],
].map(([x, y, kind], i) => ({ id: i + 1, x, y, kind }));
const notes = Array.from({ length: 24 }, (_, i) => ({
  id: i + 1, x: 136 * (i % 6), y: 114 * Math.floor(i / 6),
  kind: { type: 'note', text: 'Note ' + (i + 1) },
}));
const boards = [
  { name: 'five-shapes', shapes: small, warmup: 5, measured: 16 },
  { name: '24-notes', shapes: notes, warmup: 4, measured: 12 },
];

async function observePaints() {
  const script = document.querySelector('script[type=module]').src;
  const { WebApp } = await import(new URL('./pkg/rsdraw_web.js', script).href);
  const paint = WebApp.prototype.paintCpu;
  const state = window.shadowBenchmark = {};
  WebApp.prototype.paintCpu = function (...args) {
    const start = performance.now();
    const result = paint.apply(this, args);
    state.paints?.push({ duration: performance.now() - start, tick: document.timeline.currentTime });
    return result;
  };
  document.querySelector('#board').addEventListener('pointerdown', event => {
    state.pointerId = event.pointerId;
  });
  document.querySelector('#board').addEventListener('pointerup', () => { delete state.pointerId; });
}

async function pan(page, board) {
  const name = board.name + '.rsdraw';
  const doc = { version: 1, next_id: board.shapes.length + 1, pages: [{ name: board.name, shapes: board.shapes }] };
  await page.locator('#open-file').setInputFiles({
    name, mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(doc)),
  });
  await page.waitForFunction(name => document.title.includes(name), name);
  await page.mouse.move(510, 380);
  await page.mouse.down({ button: 'middle' });
  const count = board.warmup + 1 + board.measured;
  const paints = await page.evaluate(async count => {
    const board = document.querySelector('#board');
    const state = window.shadowBenchmark;
    if (!state.pointerId) throw Error('Middle-button drag did not start');
    const nextFrame = () => new Promise(resolve => requestAnimationFrame(resolve));
    await nextFrame();
    await nextFrame();
    state.paints = [];
    for (let i = 0; i < count; i++) {
      await nextFrame();
      board.dispatchEvent(new PointerEvent('pointermove', {
        bubbles: true, pointerId: state.pointerId, pointerType: 'mouse', isPrimary: true,
        buttons: 4, button: -1, clientX: 510 + Math.round(18 * Math.sin(i * 0.19)),
        clientY: 380 + Math.round(13 * Math.cos(i * 0.13)),
      }));
    }
    await nextFrame();
    const paints = state.paints;
    delete state.paints;
    return paints;
  }, count);
  await page.mouse.up({ button: 'middle' });
  assert.equal(await page.locator('#renderer').innerText(), 'CPU');
  assert.equal(paints.length, count, 'Expected one CPU paint per pan input');
  // The extra warmup paint supplies the interval preceding the first measured paint.
  return paints.slice(board.warmup + 1).map((paint, i) => {
    const interval = paint.tick - paints[board.warmup + i].tick;
    assert(interval > 0 && paint.duration >= 0);
    return { duration: paint.duration, interval };
  });
}

function summarize({ build, dpr, board, samples }) {
  const times = samples.map(frame => frame.duration).sort((a, b) => a - b);
  const middle = (times.length - 1) / 2;
  const median = (times[Math.floor(middle)] + times[Math.ceil(middle)]) / 2;
  const p95 = times[Math.ceil(0.95 * times.length) - 1];
  const elapsed = samples.reduce((total, frame) => total + frame.interval, 0);
  return {
    build, renderer: 'CPU', dpr, board, paints: samples.length,
    medianMs: Number(median.toFixed(2)), p95Ms: Number(p95.toFixed(2)),
    callbacksPerSecond: Number((1000 * samples.length / elapsed).toFixed(1)),
  };
}

async function main() {
  assert.equal(process.argv.length, 4, 'Usage: node web/bench-shadows.cjs BASELINE_URL CANDIDATE_URL');
  const builds = ['baseline', 'candidate'].map((name, i) => {
    const url = new URL(process.argv[i + 2]);
    url.searchParams.set('renderer', 'cpu');
    return { name, url };
  });
  const browser = await chromium.launch({ channel: process.env.RSDRAW_CHROMIUM_CHANNEL });
  const rows = new Map();
  try {
    console.log('Chromium', browser.version(), ...builds.map(build => build.name + '=' + build.url.href));
    for (let trial = 0; trial < 3; trial++) {
      for (const dpr of [1, 2]) {
        const order = (trial + dpr) % 2 ? builds : builds.slice().reverse();
        for (const build of order) {
          const page = await browser.newPage({ viewport: { width: 1024, height: 768 }, deviceScaleFactor: dpr });
          try {
            await page.goto(build.url.href);
            await page.waitForFunction(() => document.querySelector('#loader')?.hidden
              && document.querySelector('#renderer')?.textContent === 'CPU');
            await page.evaluate(observePaints);
            for (const board of boards) {
              const key = [build.name, dpr, board.name].join('/');
              if (!rows.has(key)) rows.set(key, { build: build.name, dpr, board: board.name, samples: [] });
              rows.get(key).samples.push(...await pan(page, board));
            }
          } finally {
            await page.close();
          }
        }
      }
    }
    console.table(Array.from(rows.values(), summarize));
  } finally {
    await browser.close();
  }
}

main().catch(error => { console.error(error); process.exitCode = 1; });
