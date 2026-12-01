# rsdraw

rsdraw is an infinite canvas whiteboard written in Rust.
It uses the [Linebender](https://linebender.org) stack: Xilem and Masonry for the window, Vello for rendering, Kurbo and Peniko for geometry and paint, and Parley for text.

![The rsdraw window with shapes, an arrow, a note, the toolbar and the style panel](docs/screenshot.png)

Version 0.1 copies the tools and the behavior of [tldraw](https://www.tldraw.com).
The code is new.
This repository contains no tldraw source code, icons or other assets.

## Status

Version 0.1 has these features:

- Tools: select, hand, draw, eraser, arrow, text, note, 20 geometric shapes, line, highlight, frame and laser.
- Selection: move, resize, rotate, brush selection, duplicate, drawing order, copy and paste.
- Styles: 12 colors, opacity, 5 fills, 4 dash styles, 4 sizes, 4 fonts, text alignment and 6 arrowheads.
- Pages, undo and redo, zoom, a dot grid, a light theme and a dark theme.
- Files: open and save `.rsdraw` files (JSON), and export a PNG image.

Version 0.1 does not have these tldraw features:

- Arrows that stay attached to shapes.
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

## Structure

The workspace has two crates.

- `crates/rsdraw_core` is the engine: the document, the shapes, the tools, text layout and the renderer. It has no window and no widget toolkit. A host sends it pointer and keyboard input and gives it an `imaging` painter.
- `crates/rsdraw` is the application: the toolbar, the style panel, the menus, the Masonry widget and the Xilem window.

## License

rsdraw is licensed under the GNU General Public License, version 3 or later.
See [LICENSE](LICENSE).

The fonts in `assets/fonts` are licensed under the SIL Open Font License.
Each font has its license file in that directory.

The freehand stroke algorithm in `crates/rsdraw_core/src/freehand.rs` uses the method of [perfect-freehand](https://github.com/steveruizok/perfect-freehand), which is licensed under the MIT License.
