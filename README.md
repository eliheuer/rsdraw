# rsdraw

rsdraw is an infinite canvas whiteboard written in Rust.
It uses the [Linebender](https://linebender.org) stack: Xilem and Masonry for the window, Vello for rendering, Kurbo and Peniko for geometry and paint, and Parley for text.

[Open the whiteboard](https://elih.net/rsdraw/)

![The rsdraw window with shapes, an arrow, a note, the toolbar and the style panel](docs/screenshot.png)

rsdraw is an independent project. Version 0.1 implements a subset of the interactions
in [tldraw](https://www.tldraw.com). The original development session used the public app
as a visual reference. rsdraw defines its toolbar icons in Rust and uses its own renderer.
The [provenance notes](docs/provenance.md) trace the bundled fonts and freehand drawing method.

## Status

Version 0.1 has these features:

- Tools: select, hand, draw, eraser, arrow, text, note, 20 geometric shapes, line, highlight, frame and laser.
- Selection: move, resize, rotate, brush selection, duplicate, drawing order, copy and paste.
- Styles: 12 colors, opacity, 5 fills, 4 dash styles, 4 sizes, 4 fonts, text alignment and 6 arrowheads.
- Arrow endpoints attach to geometric shapes, notes, text and frame edges, and follow edits to their targets.
- Pages, undo and redo, zoom, a dot grid, a light theme and a dark theme.
- Files: open and save `.rsdraw` files (JSON), and export a PNG image.

Version 0.1 does not have these tldraw features:

- Groups, and frames that contain shapes.
- Images and other media.
- Snapping and alignment commands.
- Lines with more than two points.
- Text input that needs composition (IME).
- Collaboration.

## Build and run

Install Rust with [rustup](https://rustup.rs).
The file `rust-toolchain.toml` selects the compiler version.

```sh
cargo run --release
```

To open a drawing, give its path:

```sh
cargo run --release -- drawing.rsdraw
```

To render one frame of the application to a PNG file without a window:

```sh
cargo run --release -- --screenshot output.png
```

To run the tests:

```sh
cargo test --workspace
```

Run `cargo bench -p rsdraw_core --bench canvas` to measure hit testing, selection, bulk edits,
undo and redo, stroke rendering, and text editing. The benchmark reports median elapsed time per
operation in a release build.

## Browser version

The browser runs the same Rust editor, toolbar and menus through WebAssembly. It tries
WebGPU, WebGL2 and then a CPU renderer that writes to Canvas 2D. A lost graphics device
can switch renderers during a drawing. The document and its undo history stay in memory.
Save downloads an editable `.rsdraw` file. Open or drop that file to continue working.

With Python 3.11 or later and the workspace Rust toolchain installed, run:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.127 --locked
python3 web/build.py
python3 -m http.server 8794 --bind 127.0.0.1 --directory target/web
```

Open `http://127.0.0.1:8794/`. The header shows the active renderer. For testing,
`?renderer=webgl2` starts with WebGL2 and `?renderer=cpu` starts with the software renderer.
Deploy the generated index and its referenced assets directory together on an HTTPS static
host. Their relative URLs also work under a subdirectory such as `/rsdraw/`.

The default build omits the WASM symbol names to reduce the first download. For named
stack traces and profiling, run `python3 web/build.py --keep-names --out-dir target/web-debug`.

For browser tests, run `npm ci --prefix web`, install Chromium with Playwright, and run
`npm --prefix web run test:editor` and `npm --prefix web run test:renderers` with the
local server running. The renderer test needs a browser with working WebGPU and WebGL2.

Use `node web/bench-shadows.cjs <baseline-url> <candidate-url>` to compare CPU panning
on a five-shape board and a page of 24 overlapping sticky notes. It reports median and
95th-percentile paint time at 1× and 2× pixel density.
Add `--ink` to compare WebGPU and WebGL2 pans on a page of 400 finished strokes.

## Structure

The workspace has three crates.

- `crates/rsdraw_core` is the engine: the document, the shapes, the tools, text layout and the renderer. It has no window and no widget toolkit. A host sends it pointer and keyboard input and gives it an `imaging` painter.
- `crates/rsdraw` is the application: the toolbar, the style panel, the menus, the Masonry widget and the Xilem window.
- `crates/rsdraw_web` exposes the shared application to the browser. The host in `web/` forwards DOM events, handles local files and selects a graphics surface.

## License

rsdraw is licensed under the GNU General Public License, version 3 or later.
See [LICENSE](LICENSE).

The fonts in `assets/fonts` are licensed under the SIL Open Font License.
Each font has its license file in that directory.

The freehand stroke algorithm in `crates/rsdraw_core/src/freehand.rs` uses the method of [perfect-freehand](https://github.com/steveruizok/perfect-freehand), which is licensed under the MIT License.
