// node web/bench-startup.cjs BASELINE_DIR CANDIDATE_DIR [pairs]
const assert = require('node:assert/strict');
const fs = require('node:fs');
const http = require('node:http');
const path = require('node:path');
const { gzipSync } = require('node:zlib');
const { chromium } = require('playwright');

const renderers = { webgpu: 'WebGPU', webgl2: 'WebGL2', cpu: 'CPU' };
const profiles = ['loopback', '10 Mbps / 40 ms'];
const mime = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript', '.wasm': 'application/wasm' };

function prepareBuild(root, label, routes) {
  const html = fs.readFileSync(path.join(root, 'index.html'));
  const [assets] = html.toString().match(/assets-[a-f0-9]{16}/) || [];
  assert(assets, 'Expected an rsdraw release index in ' + root);
  const prefix = '/' + label + '/';
  const wasmPath = prefix + assets + '/pkg/rsdraw_web_bg.wasm';
  function add(url, file, bytes) {
    routes.set(url, {
      gzip: gzipSync(bytes, { level: 6 }), size: bytes.length,
      type: mime[path.extname(file)] || 'application/octet-stream',
      cache: url === prefix ? 'no-cache' : 'public, max-age=600, immutable', etag: '"' + assets + '"',
    });
  }
  function addAssets(dir, url) {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const file = path.join(dir, entry.name);
      const location = url + '/' + entry.name;
      if (entry.isDirectory()) addAssets(file, location);
      else if (entry.isFile()) add(location, file, fs.readFileSync(file));
    }
  }
  add(prefix, 'index.html', html);
  addAssets(path.join(root, assets), prefix + assets);
  const wasm = routes.get(wasmPath);
  assert(wasm, 'Missing WASM module in ' + root);
  return { prefix, wasmPath, encoded: wasm.gzip.length, decoded: wasm.size };
}

function serve(routes) {
  // Only serve the in-memory snapshot of each release. Compression is outside the timed run.
  return http.createServer((req, res) => {
    const file = routes.get(req.url.split('?')[0]);
    if (!file) { res.writeHead(404).end(); return; }
    const headers = { 'Cache-Control': file.cache, ETag: file.etag };
    if (req.headers['if-none-match'] === file.etag) { res.writeHead(304, headers).end(); return; }
    res.writeHead(200, { ...headers, 'Content-Type': file.type, 'Content-Encoding': 'gzip', 'Content-Length': file.gzip.length });
    res.end(file.gzip);
  });
}

function observeFirstPaint() {
  const observer = new MutationObserver(() => {
    if (document.querySelector('#loader')?.hidden) {
      // The editor hides its loader immediately after the first Rust paint returns.
      const time = performance.now();
      observer.disconnect();
      requestAnimationFrame(() => { window.rsdrawFirstPaint = time; });
    }
  });
  observer.observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ['hidden'] });
}

async function capture(page, renderer, build, cached) {
  await page.waitForFunction(() => window.rsdrawFirstPaint !== undefined);
  const sample = await page.evaluate(() => {
    const modules = performance.getEntriesByType('resource').filter(r => new URL(r.name).pathname.endsWith('.wasm'));
    if (modules.length !== 1) throw Error('Expected exactly one completed WASM resource');
    const wasm = modules[0];
    return { paint: window.rsdrawFirstPaint, renderer: document.querySelector('#renderer').textContent,
      path: new URL(wasm.name).pathname, decoded: wasm.decodedBodySize, encoded: wasm.encodedBodySize,
      transfer: wasm.transferSize, navigation: performance.getEntriesByType('navigation')[0].type };
  });
  assert.equal(sample.renderer, renderers[renderer]);
  assert.equal(sample.path, build.wasmPath);
  assert.equal(sample.decoded, build.decoded);
  assert.equal(sample.encoded, build.encoded);
  assert.equal(sample.navigation, cached ? 'reload' : 'navigate');
  if (cached) assert.equal(sample.transfer, 0);
  else assert(sample.transfer >= build.encoded, 'Fresh context must fetch the WASM');
  return sample.paint;
}

async function trial(browser, origin, build, renderer, profile) {
  const context = await browser.newContext({ viewport: { width: 1024, height: 768 }, deviceScaleFactor: 1 });
  try {
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    const cdp = await context.newCDPSession(page);
    await cdp.send('Network.enable');
    if (profile === profiles[1]) await cdp.send('Network.emulateNetworkConditions', {
      offline: false, latency: 40, downloadThroughput: 1250000, uploadThroughput: 625000, connectionType: 'cellular4g',
    });
    await page.addInitScript(observeFirstPaint);
    await page.goto(origin + build.prefix + '?renderer=' + renderer, { waitUntil: 'domcontentloaded' });
    const fresh = await capture(page, renderer, build, false);
    await page.reload({ waitUntil: 'domcontentloaded' });
    const cached = await capture(page, renderer, build, true);
    assert.deepEqual(errors, []);
    return { fresh, cached };
  } finally { await context.close(); }
}

function median(values) {
  const sorted = values.sort((a, b) => a - b);
  const lower = Math.floor((sorted.length - 1) / 2);
  const upper = Math.floor(sorted.length / 2);
  return Number(((sorted[lower] + sorted[upper]) / 2).toFixed(1));
}

async function measure(browser, origin, builds, pairs) {
  const modes = Object.keys(renderers);
  const rows = [];
  for (const mode of modes) {
    for (const build of builds) {
      await trial(browser, origin, build, mode, profiles[0]);
    }
  }
  for (let round = 0; round < pairs; round++) {
    for (let profileOffset = 0; profileOffset < profiles.length; profileOffset++) {
      const profileIndex = (round + profileOffset) % profiles.length;
      const profile = profiles[profileIndex];
      for (let rendererOffset = 0; rendererOffset < modes.length; rendererOffset++) {
        const rendererIndex = (round + rendererOffset) % modes.length;
        const renderer = modes[rendererIndex];
        // Alternate which build goes first within each renderer and network profile.
        const order = (round + profileIndex + rendererIndex) % 2 ? [1, 0] : [0, 1];
        const pair = [];
        for (const index of order) {
          pair[index] = await trial(browser, origin, builds[index], renderer, profile);
        }
        rows.push({ profile, renderer, pair });
      }
    }
    console.log('Completed pair', round + 1, 'of', pairs, 'for every renderer and network profile');
  }
  const summary = [];
  for (const profile of profiles) {
    for (const renderer of modes) {
      const matches = rows.filter(row => row.profile === profile && row.renderer === renderer);
      const pairs = matches.map(row => row.pair);
      summary.push({
        profile, renderer,
        baselineFreshMs: median(pairs.map(p => p[0].fresh)),
        candidateFreshMs: median(pairs.map(p => p[1].fresh)),
        pairedFreshSavedMs: median(pairs.map(p => p[0].fresh - p[1].fresh)),
        baselineReloadMs: median(pairs.map(p => p[0].cached)),
        candidateReloadMs: median(pairs.map(p => p[1].cached)),
      });
    }
  }
  console.table(summary);
}

async function main() {
  const [baseline, candidate, pairArg = '8', ...extra] = process.argv.slice(2);
  const pairs = Number(pairArg);
  assert(baseline && candidate && !extra.length && Number.isSafeInteger(pairs) && pairs > 0,
    'Usage: node web/bench-startup.cjs BASELINE_DIR CANDIDATE_DIR [pairs]');
  const routes = new Map();
  const builds = [prepareBuild(baseline, 'baseline', routes), prepareBuild(candidate, 'candidate', routes)];
  const server = serve(routes);
  await new Promise((resolve, reject) => server.once('error', reject).listen(0, '127.0.0.1', resolve));
  try {
    const browser = await chromium.launch({ channel: process.env.RSDRAW_CHROMIUM_CHANNEL });
    try {
      console.log('Chromium', browser.version(), '| pairs per renderer and profile:', pairs);
      console.table(builds.map(b => ({ build: b.prefix, rawBytes: b.decoded, gzip6Bytes: b.encoded })));
      await measure(browser, 'http://127.0.0.1:' + server.address().port, builds, pairs);
    } finally { await browser.close(); }
  } finally { server.close(); }
}

main().catch(error => { console.error(error); process.exitCode = 1; });
