# rsdraw browser performance review

December 1, 2026. The release under test is [c36ad5d](https://github.com/eliheuer/rsdraw/commit/c36ad5d18b5270672959845b6da8eac9e2774a7e). The production editor and the local test server served identical WebAssembly. [Live editor](https://elih.net/rsdraw/)

The [fourth pass](#fourth-pass-measurements) measures CPU shadow caching against that release. The [fifth pass](#fifth-pass-startup) measures the impact of a smaller WASM download. The [sixth pass](#sixth-pass-gpu-panning) measures the cost of translating a finished ink page in both GPU renderers.

## Findings

Both GPU paths kept up with Chrome’s 60 Hz animation callbacks while panning a page containing 409,600 ink points at Retina resolution. CPU rendering delivered 39 callbacks/s on the same page and 29 callbacks/s on a much smaller board with a sticky note. A view of a few shapes can be expensive when it contains large, blurred shadows.

## Interactive panning

The small board contained a sticky note, a labeled rectangle, a labeled ellipse, a polyline and a short pen stroke. The dense board contained 400 finished strokes with 1,024 input points each, fit into the viewport. Each sample moved the camera and repainted the scene. The CSS viewport was 1,024 × 768. The canvas below the header measured 1,024 × 728 backing pixels at 1× and 2,048 × 1,457 at 2×.

Each timing pair below gives median / 95th-percentile main-thread milliseconds inside the renderer call. For WebGPU and WebGL2 this includes scene preparation and submission. For CPU it includes rasterization and writing the pixels to Canvas 2D. The last two columns measure the cadence of application paint callbacks on Chrome.

| Renderer | Pixel ratio | Five-shape board, ms | Dense ink board, ms | Five-shape callbacks/s | Dense callbacks/s |
|---|---:|---:|---:|---:|---:|
| WebGPU | 1× | 1.1 / 1.3 | 5.3 / 5.5 | 60 | 60 |
| WebGL2 | 1× | 1.1 / 1.3 | 5.1 / 5.3 | 60 | 60 |
| CPU / Canvas 2D | 1× | 10.1 / 10.3 | 10.8 / 11.0 | 60 | 60 |
| WebGPU | 2× | 1.3 / 1.4 | 6.8 / 6.9 | 60 | 60 |
| WebGL2 | 2× | 1.3 / 1.4 | 6.4 / 6.6 | 60 | 60 |
| CPU / Canvas 2D | 2× | 34.1 / 34.4 | 25.3 / 25.5 | 29 | 39 |

At 2×, the CPU dense-board run had a 33.4 ms 95th-percentile frame interval. The small board reached 49.9 ms. Both GPU paths had a 16.7 ms 95th-percentile interval in both workloads.

## Opening the live editor

Chrome opened the public HTTPS URL in six fresh browser contexts per renderer, with an immediate reload in each context. The timer started at navigation and ended after the first application render returned and the loading indicator disappeared. The browser process was already running. Network conditions and driver caches are specific to this machine and connection.

| Renderer | Fresh context, median | Reload, median |
|---|---:|---:|
| WebGPU | 600 ms | 67 ms |
| WebGL2 | 707 ms | 78 ms |
| CPU / Canvas 2D | 599 ms | 45 ms |

All three paths fetched the same 3,809,623-byte gzip payload, which decoded to a 10,270,185-byte WASM module. The median WASM request took 453–489 ms in fresh contexts. Reloads transferred zero WASM bytes over the network. This download is a larger first-open opportunity than changing the GPU preference.

On an already open blank board, deliberately destroying a WebGPU device took a median **77 ms** to return from the first WebGL2 paint. Losing that WebGL2 context took **16 ms** to return from the first CPU paint. A separate test on the live site kept a populated, unsaved drawing and its undo history through both transitions.

## Firefox and WebKit

Each engine ran three trials per requested mode at 1×, with the same dense ink fixture and frame-paced wheel pans. Browser timestamps and callback ceilings differ. These figures are most useful for comparing backends within the same engine.

| Engine | Active renderer | Median / p95 render call | Paint callbacks/s |
|---|---|---:|---:|
| Firefox 157 | WebGL2, chosen automatically | 6 / 7 ms | 120 |
| Firefox 157 | CPU / Canvas 2D | 12 / 13 ms | 81 |
| WebKit 27.2 | WebGPU, chosen automatically | 6 / 7 ms | 60 |
| WebKit 27.2 | WebGL2 | 6 / 7 ms | 60 |
| WebKit 27.2 | CPU / Canvas 2D | 11 / 11 ms | 60 |

This Firefox build exposed the WebGPU API but could not create a WebGPU canvas. It reached the editor through WebGL2. Both engines selected WebGL2 when the WebGPU API was withheld and CPU when both GPU APIs were unavailable.

## Active pen input

On the five-shape board at 2×, Chrome received three DOM pointer moves per requested animation frame during a continuous drag. Each of the nine saved drawings contained a new 211-point stroke. The table pools 60 measured frames in each of three trials per renderer after 10 warmup frames.

| Renderer | Input dispatch, median | Render call, median / p95 | Paint callbacks/s |
|---|---:|---:|---:|
| WebGPU | 0.1 ms | 1.3 / 1.5 ms | 60 |
| WebGL2 | 0.1 ms | 1.3 / 1.5 ms | 60 |
| CPU / Canvas 2D | 0.1 ms | 34.5 / 34.7 ms | 29 |

The drag reproduces the CPU cost seen while panning the small board. These are synthetic pointer movements through the real input and rendering code. The measurements end on the browser main thread and exclude physical pen latency, display scanout and the user's screen refresh.

## Where the time went

**Dense ink on the GPU paths.** In two diagnostic runs using the same Rust code and board, recording the dense scene took about 0.2 ms. At 2× the extra transformed scene copy took 0.13–0.17 ms. Preparing Vello Hybrid strips for the canvas content took 4.24–4.31 ms at 1× and 5.26–5.31 ms at 2×, before toolbar processing and GPU submission. A direct transformed replay in the diagnostic took 5.27 ms at 2×. Most of the measured time remained in path preparation. This diagnostic ran in V8/WASM independently of the browser traces. [Scene recording](https://github.com/eliheuer/rsdraw/blob/c36ad5d18b5270672959845b6da8eac9e2774a7e/crates/rsdraw_web/src/lib.rs#L82) · [GPU rendering](https://github.com/eliheuer/rsdraw/blob/c36ad5d18b5270672959845b6da8eac9e2774a7e/crates/rsdraw_web/src/renderer.rs#L109)

Chrome hardware timestamp queries measured GPU execution separately across 32 dense-board paints per renderer and pixel ratio.

| GPU work measured | 1× median / p95 | 2× median / p95 |
|---|---:|---:|
| WebGPU render pass | 0.33 / 0.46 ms | 0.85 / 2.10 ms |
| WebGL2 commands issued during paint | 0.77 / 0.82 ms | 1.38 / 5.90 ms |

The WebGPU query brackets the single Vello render pass and excludes uploads. The WebGL2 query covers the frame’s GL command stream. GPU work can overlap main-thread work, so adding these times to the earlier paint timings would overstate frame time. Both probes end before screen presentation.

**CPU rendering.** The CPU path rasterizes the full scene into a new RGBA output buffer for each paint. The 2× test canvas produces 11.4 MiB of pixel data per redraw. In the five-shape test, the browser's synchronous `putImageData` call took only 0.1–0.2 ms at the median. Replacing the sticky note with an equally sized rectangle containing the same text reduced CPU paint time from about 34.1 ms to 19.7 ms. The GPU implementation already caches local shadow images across frames. [CPU rendering](https://github.com/eliheuer/rsdraw/blob/c36ad5d18b5270672959845b6da8eac9e2774a7e/crates/rsdraw_web/src/lib.rs#L115) · [Note shadows](https://github.com/eliheuer/rsdraw/blob/c36ad5d18b5270672959845b6da8eac9e2774a7e/crates/rsdraw_core/src/render.rs#L398)

A release-WASM probe replayed exactly the same board and toolbar, selectively skipping only the blur commands. Each cell is the median of 15 interleaved runs and includes the CPU pixel buffer work through RGBA conversion. [Toolbar shadows](https://github.com/eliheuer/rsdraw/blob/c36ad5d18b5270672959845b6da8eac9e2774a7e/crates/rsdraw/src/app.rs#L904) · [Existing GPU shadow cache](https://github.com/eliheuer/rsdraw/blob/c36ad5d18b5270672959845b6da8eac9e2774a7e/crates/rsdraw_web/src/renderer.rs#L181)

| Five-shape board | 1× CPU raster | 2× CPU raster |
|---|---:|---:|
| All shadows rendered | 10.09 ms | 34.55 ms |
| Skip two sticky-note shadows | 6.25 ms | 19.64 ms |
| Also skip four toolbar shadows | 1.06 ms | 2.93 ms |

At 2×, the note shadows accounted for 14.91 ms and the toolbar shadows for another 16.71 ms. Together that was about 92% of CPU raster time on this board. A cached implementation would still pay to composite the shadows.

**Startup size.** The released module contains 1,025,064 bytes in the optional WebAssembly name section, including its section header. Removing only this section in a local copy preserved WASM validation. At the same gzip level, the module shrank from 3,774,700 to 3,509,464 bytes, a 265,236-byte or 7.0% reduction. The Pages compression settings produce a slightly different total. This is a measured byte saving. The startup benefit would need a deployment comparison, and retaining a symbolized build would preserve useful debugging information.

## Priorities for the next pass

1. **Cache CPU toolbar and sticky-note shadows.** Start with the fixed toolbar shadows, which cost CPU frames even on a board without notes. Reuse a rasterized shadow until its shape, style or render scale changes. Compare screenshots across pan, zoom and pixel-ratio changes. Aim for a p95 paint below 16.7 ms on the five-shape 2× board, then recheck continuous drawing and dense panning. Keep the automatic WebGPU → WebGL2 → CPU order.
2. **Trim the first download for every renderer.** Produce a symbolized debug artifact alongside a public module with the optional name section removed. Repeat the live first-paint test on a throttled connection and verify device-loss recovery with the release artifact.
3. **Reuse finished ink during GPU pans.** Prototype reusing prepared geometry or a rendered layer when only the camera translation changes. Rebenchmark all 409,600 points through both GPU paths, including at 2×. Check zoom, drawing edits and renderer recovery to catch stale content. Cutting path preparation would give both GPU backends more room for a 120 Hz frame budget of 8.3 ms.

## Measurement notes and reproduction

The machine was an Apple M4 Pro with 48 GB RAM on macOS 26.6.2. Sustained Chrome tests used headless Chrome 158 and Metal. The pan benchmark rotated renderer order across three trials, warming each before recording 45 dense-board paints or 16 small-board paints per trial. Startup used the public deployment. Sustained measurements used a local copy with the same WASM SHA-256, `f254f59e93d874a59ce975d55bdf454a126ad2859b7619a36556413b9575158b`. Lower-powered phones, Windows GPUs, and on-screen stylus latency remain open measurements.

## Fourth-pass measurements

The candidate caches toolbar and sticky-note shadows in shape-local coordinates. Notes can share a shadow while they move, rotate or change opacity. The CPU samples broad shadows at lower resolution and reuses the same images across nearby zoom levels. The CPU cache holds up to 16 MiB of RGBA pixels across 32 entries, and limits the shadow images submitted per paint to 32 MiB. If a very tall menu would lose visible blur detail, or a crowded page reaches the per-paint limit, the CPU can draw the remaining blur directly.

Both builds ran on the same M4 Pro in Chrome 158 at a 1,024 × 768 CSS viewport. The harness alternated build order across three trials and timed the synchronous Rust paint call. The baseline was a byte-identical copy of the deployed release. The candidate WASM SHA-256 was `fcf6a6de6ff7e15b952fd7250f20ea90cd9dc0b61524028a526cf51e29741f0a`.

### CPU paint time and cadence

Each timing cell gives the median / p95 in milliseconds. The final column gives the number of application paint callbacks per second at 2×.

| Workload | 1× release | 1× candidate | 2× release | 2× candidate | 2× release → candidate paints/s |
|---|---:|---:|---:|---:|---:|
| Pan five shapes with one sticky note | 10.10 / 10.30 | 2.65 / 3.30 | 34.45 / 35.30 | 5.70 / 6.50 | 28.8 → 60.0 |
| Continuous pen stroke on that board | 10.00 / 10.30 | 2.50 / 3.50 | 34.30 / 34.60 | 5.75 / 6.30 | 28.8 → 60.0 |
| Continuous zoom on that board | 12.70 / 15.80 | 3.60 / 4.30 | 41.50 / 50.20 | 6.30 / 7.00 | 24.3 → 60.0 |
| Replace note with labeled rectangle, then pan | 6.40 / 7.10 | 2.80 / 3.40 | 19.80 / 20.20 | 4.70 / 5.70 | 50.5 → 60.0 |
| Pan 400 strokes with 409,600 points | 10.80 / 11.00 | 6.20 / 6.90 | 25.70 / 26.00 | 9.90 / 10.40 | 38.4 → 60.0 |
| Pan 24 overlapping sticky notes | 75.55 / 76.60 | 9.20 / 9.50 | 157.95 / 160.20 | 16.40 / 16.80 | 6.5 → 60.0 |

The 24-note board paints took 89.6% less main-thread time at the median on Retina. Its 16.8 ms p95 is close to the 16.7 ms budget for a 60 Hz display. The control with rectangles and the dense ink board both benefit from caching the toolbar alone. Each saved pen trial preserved all 211 input points in its new stroke.

Across nine repetitions per build and density, the median first CPU paint of an empty editor at 2× fell from 33.1 to 26.7 ms. Opening the first five-shape board with the toolbar already warm fell from 36.3 to 9.1 ms. Opening the 24-note board next took 155.5 ms on the release and 17.6 ms on the candidate. These timings cover the paint call, excluding navigation, WASM loading and file parsing.

WebGPU and WebGL2 controls stayed at 60 paint callbacks/s on both boards at both densities. At 2× the five-shape median stayed at 1.5 ms on WebGPU and 1.7 ms on WebGL2. For dense ink, the WebGPU median went from 7.1 to 7.0 ms and WebGL2 from 6.8 to 6.5 ms.

### Visual and functional checks

Across 16 CPU screenshots totaling 15.6 million pixels, 99.962% of pixels matched the baseline within two levels per RGBA channel. The largest difference was 4/255. The comparisons covered rotated and translucent overlapping notes, eraser previews, fractional panning and pixel ratios, zoom through 8×, both themes, and menus for 58-page and 200-page documents. Saved drawings matched the baseline after erase, undo and redo. Chrome preserved an unsaved drawing and its history when device loss forced WebGPU → WebGL2 → CPU. Firefox and WebKit passed CPU editing, file roundtrip, PNG export and narrow-viewport checks.

### Repeating the comparison

Serve each release build over HTTP and pass their editor URLs to `web/bench-shadows.cjs`. The script creates its own five-shape and 24-note fixtures, forces CPU rendering, and measures three warmed trials at 1× and 2×. It uses the same Playwright dependency as the browser tests. For example, with both local builds served from the same directory, run

```sh
node web/bench-shadows.cjs http://127.0.0.1:8798/baseline/ http://127.0.0.1:8798/candidate/
```

## Fifth-pass startup

The default browser build now asks wasm-bindgen to omit the optional WASM `name` section. The baseline was the published fourth-pass build from [e3a8094](https://github.com/eliheuer/rsdraw/commit/e3a8094062dd083ae5b0984e103c0de95f60943d).

| WASM payload | Fourth pass | Fifth pass | Reduction |
|---|---:|---:|---:|
| Decoded | 10,275,556 bytes | 9,250,497 bytes | 1,025,059 bytes (9.98%) |
| Gzip level 6 | 3,772,546 bytes | 3,506,816 bytes | 265,730 bytes (7.04%) |

All 12 retained WASM sections, including executable code and embedded data, matched byte for byte. The 582 imports, 48 exports, generated JavaScript and other assets also matched. Building with `--keep-names` reproduced the entire fourth-pass site, including its asset fingerprint. Chrome passed editing and loss of both GPU backends with unsaved drawing and undo history intact. Firefox and WebKit passed file roundtrip and PNG export checks.

### Time to first editor paint

Headless Chrome 158 on an M4 Pro loaded both builds from a loopback server with identical gzip level 6 compression and cache headers. One profile ran at loopback speed and another simulated a 10 Mbps download with 40 ms latency. Each renderer and network profile ran eight pairs of fresh browser contexts, alternating which build ran first. Each fresh visit was followed by an immediate reload in the same context. The browser process and graphics driver were warm before timing.

The timer ran from navigation until the editor hid its loader, immediately after the first Rust paint returned. It includes loading, WASM instantiation, renderer setup and the first paint submission. Physical display presentation is outside this measurement.

The table gives median navigation-to-first-paint times for the fourth and fifth passes, respectively.

| Connection | Renderer | Fresh visit (ms) | Cached reload (ms) |
|---|---|---:|---:|
| 10 Mbps / 40 ms | WebGPU | 3,379.6 → 3,171.1 | 104.4 → 104.8 |
| 10 Mbps / 40 ms | WebGL2 | 3,432.7 → 3,208.6 | 115.7 → 113.1 |
| 10 Mbps / 40 ms | CPU | 3,373.6 → 3,157.4 | 86.5 → 85.3 |
| Unthrottled loopback | WebGPU | 77.8 → 76.0 | 54.4 → 52.7 |
| Unthrottled loopback | WebGL2 | 128.4 → 126.0 | 69.8 → 66.9 |
| Unthrottled loopback | CPU | 69.6 → 67.1 | 39.0 → 36.0 |

All 24 fresh-visit pairs on the simulated connection improved. The median paired saving was **213.9 ms**, with individual savings from 180.3 to 238.6 ms. At 10 Mbps, removing 265,730 transfer bytes accounts for about 213 ms. On unthrottled loopback the median paired saving was 2.9 ms. Every cached reload transferred zero WASM bytes, and the median paired change on the simulated connection was 0.6 ms.

### Reproducing the startup benchmark

Build both variants into separate directories and run the benchmark with the same Playwright setup as the editor tests.

```sh
python3 web/build.py --keep-names --out-dir target/web-with-names
python3 web/build.py --out-dir target/web-stripped
RSDRAW_CHROMIUM_CHANNEL=chrome node web/bench-startup.cjs target/web-with-names target/web-stripped
```

## Sixth-pass GPU panning

The baseline is the published [fifth-pass build](https://github.com/eliheuer/rsdraw/commit/42cb1e5). Both builds loaded the same 400 completed pressure strokes, totaling 409,600 input points. Timings cover the main-thread renderer call through submission. Headless Chrome ran on an M4 Pro at a 1,024 × 768 CSS viewport.

When panning a page with at least 8,192 visible finished ink points, the GPU presenter can retain a document layer with a 64-device-pixel margin. A whole-pixel pan within the margin reuses the rendered pixels. For fractional movement on eligible scenes, it replays the recorded vector geometry at the exact offset to keep edges sharp. Selection handles, eraser feedback and toolbars stay responsive. Zoom, edits, theme changes and renderer loss invalidate the cached content.

The two GPU textures together are capped at 48 MiB. The presenter retains vectors for flat solid-paint scenes with at most 8,192 commands and 200,000 path elements. More complex scenes can still use the whole-pixel layer and render normally at fractional offsets. The initial pan and pans that cross the margin pay the cost of filling the layer.

Across three alternating trials per renderer and pixel density, both builds sustained about 60 paint callbacks per second. The table gives main-thread paint time in milliseconds. The 2× tests used a 2,048 × 1,457 backing canvas.

| Dense page workload | WebGPU, fifth → sixth | WebGL2, fifth → sixth |
|---|---:|---:|
| Whole-pixel pan, 1× median | 5.4 → 1.0 | 5.3 → 0.9 |
| Whole-pixel pan, 2× median | 6.9 → 1.2 | 6.5 → 1.0 |
| Fractional wheel pan, 2× median | 7.2 → 6.8 | 6.9 → 6.4 |
| First pan, 2× median | 7.0 → 8.7 | 6.8 → 10.1 |
| Long pan crossing the margin, 2× median | 7.1 → 1.6 | 6.8 → 1.3 |
| Long pan crossing the margin, 2× p95 | 7.3 → 8.1 | 7.0 → 7.6 |
| Continuous zoom, 2× median | 8.1 → 8.1 | 7.5 → 7.5 |

Hardware timestamps over 32 warmed paints per backend showed a smaller decrease on the GPU itself. At 2×, median WebGPU render-pass time fell from 0.92 to 0.59 ms, and the WebGL2 frame command stream fell from 2.63 to 2.29 ms. The WebGPU timer excludes uploads and presentation.

Across 40 Retina captures covering both GPU backends, all 108,426,816 pixels matched the fifth pass within two levels per channel. The comparisons included fractional translation, pan refills, zoom, edits, undo and resize.

To repeat the pan comparison, serve both release builds and pass their URLs to the browser benchmark.

```sh
RSDRAW_CHROMIUM_CHANNEL=chrome node web/bench-shadows.cjs http://127.0.0.1:8806/baseline/ http://127.0.0.1:8806/candidate/ --ink
```
