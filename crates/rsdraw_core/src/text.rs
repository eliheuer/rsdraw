// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Text layout and drawing with Parley.
//!
//! The fonts are compiled into the library, so a drawing looks the same on every machine.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use imaging::record::Glyph;
use imaging::{PaintSink, Painter};
use kurbo::{Affine, Size};
use parley::{
    Alignment, AlignmentOptions, FontContext, FontFamily, FontVariations, Layout, LayoutContext,
    LineHeight, PositionedLayoutItem, StyleProperty,
};
use peniko::{Blob, Color, Fill};

use crate::style::{Align, FontStyle};

/// The Parley brush of every run. Color is chosen when the layout is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ink;

/// A font of the canvas or of the interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    /// One of the four shape fonts.
    Shape(FontStyle),
    /// The interface font.
    Ui,
    /// The interface font in a heavier weight.
    UiBold,
}

/// Everything that decides the layout of a piece of text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSpec {
    /// The font.
    pub face: Face,
    /// The font size.
    pub size: f64,
    /// The width at which lines wrap, or `None` for no wrapping.
    pub max_width: Option<f64>,
    /// The alignment of each line.
    pub align: Align,
}

impl TextSpec {
    /// A single unwrapped line of interface text.
    pub fn ui(size: f64) -> Self {
        Self {
            face: Face::Ui,
            size,
            max_width: None,
            align: Align::Start,
        }
    }
}

type LayoutKey = (String, Face, u64, Option<u64>, Align);

/// The font collection and a cache of laid-out text.
pub struct TextEngine {
    /// The Parley font context, shared with the text editor.
    pub font_cx: FontContext,
    /// The Parley layout context, shared with the text editor.
    pub layout_cx: LayoutContext<Ink>,
    families: HashMap<&'static str, &'static str>,
    cache: HashMap<LayoutKey, Rc<Layout<Ink>>>,
}

const DRAW_FONT: &[u8] = include_bytes!("../../../assets/fonts/ShantellSans-Variable.ttf");
const SANS_FONT: &[u8] = include_bytes!("../../../assets/fonts/IBMPlexSans-Medium.ttf");
const SERIF_FONT: &[u8] = include_bytes!("../../../assets/fonts/IBMPlexSerif-Medium.ttf");
const MONO_FONT: &[u8] = include_bytes!("../../../assets/fonts/IBMPlexMono-Medium.ttf");
const UI_FONT: &[u8] = include_bytes!("../../../assets/fonts/InterVariable.ttf");

/// The line height as a multiple of the font size.
pub const LINE_HEIGHT: f64 = 1.35;

impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEngine {
    /// Load the built-in fonts.
    pub fn new() -> Self {
        let mut font_cx = FontContext::new();
        let mut families = HashMap::new();
        for (key, bytes) in [
            ("draw", DRAW_FONT),
            ("sans", SANS_FONT),
            ("serif", SERIF_FONT),
            ("mono", MONO_FONT),
            ("ui", UI_FONT),
        ] {
            let registered = font_cx
                .collection
                .register_fonts(Blob::new(Arc::new(bytes)), None);
            let name = registered
                .first()
                .and_then(|(id, _)| font_cx.collection.family_name(*id))
                .unwrap_or("sans-serif")
                .to_owned();
            // Style properties hold the family name for the life of the program. An engine
            // is made once, so these five short strings are leaked once.
            let name: &'static str = Box::leak(name.into_boxed_str());
            families.insert(key, name);
        }
        Self {
            font_cx,
            layout_cx: LayoutContext::new(),
            families,
            cache: HashMap::new(),
        }
    }

    /// The Parley style properties of `spec`.
    pub fn styles(&self, spec: &TextSpec) -> Vec<StyleProperty<'static, Ink>> {
        let (key, variations) = match spec.face {
            Face::Shape(FontStyle::Draw) => ("draw", Some("\"INFM\" 100, \"wght\" 500")),
            Face::Shape(FontStyle::Sans) => ("sans", None),
            Face::Shape(FontStyle::Serif) => ("serif", None),
            Face::Shape(FontStyle::Mono) => ("mono", None),
            Face::Ui => ("ui", Some("\"wght\" 450, \"opsz\" 14")),
            Face::UiBold => ("ui", Some("\"wght\" 650, \"opsz\" 14")),
        };
        let family = self.families[key];
        let mut styles: Vec<StyleProperty<'static, Ink>> = vec![
            FontFamily::named(family).into(),
            StyleProperty::FontSize(spec.size as f32),
            StyleProperty::LineHeight(LineHeight::FontSizeRelative(
                if matches!(spec.face, Face::Shape(_)) {
                    LINE_HEIGHT as f32
                } else {
                    1.25
                },
            )),
        ];
        if let Some(source) = variations {
            styles.push(StyleProperty::FontVariations(FontVariations::Source(
                source.into(),
            )));
        }
        styles
    }

    /// Lay out `text`, or return the cached layout.
    pub fn layout(&mut self, text: &str, spec: &TextSpec) -> Rc<Layout<Ink>> {
        let key: LayoutKey = (
            text.to_owned(),
            spec.face,
            spec.size.to_bits(),
            spec.max_width.map(f64::to_bits),
            spec.align,
        );
        if let Some(found) = self.cache.get(&key) {
            return found.clone();
        }
        let styles = self.styles(spec);
        let mut builder = self
            .layout_cx
            .ranged_builder(&mut self.font_cx, text, 1.0, false);
        for style in styles {
            builder.push_default(style);
        }
        let mut layout: Layout<Ink> = builder.build(text);
        layout.break_all_lines(spec.max_width.map(|w| w as f32));
        layout.align(
            spec.max_width.map(|w| w as f32),
            parley_alignment(spec.align),
            AlignmentOptions::default(),
        );
        let layout = Rc::new(layout);
        if self.cache.len() > 4096 {
            self.cache.clear();
        }
        self.cache.insert(key, layout.clone());
        layout
    }

    /// The size of `text` when laid out with `spec`.
    pub fn measure(&mut self, text: &str, spec: &TextSpec) -> Size {
        let layout = self.layout(text, spec);
        Size::new(f64::from(layout.full_width()), f64::from(layout.height()))
    }

    /// Lay out and draw `text` with its top left corner at the origin of `transform`.
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_, impl PaintSink + ?Sized>,
        text: &str,
        spec: &TextSpec,
        transform: Affine,
        color: Color,
    ) {
        let layout = self.layout(text, spec);
        draw_layout(painter, &layout, transform, color);
    }
}

/// The Parley alignment for `align`.
pub fn parley_alignment(align: Align) -> Alignment {
    match align {
        Align::Start => Alignment::Start,
        Align::Middle => Alignment::Center,
        Align::End => Alignment::End,
    }
}

/// Draw the glyphs of `layout` in `color`.
pub fn draw_layout(
    painter: &mut Painter<'_, impl PaintSink + ?Sized>,
    layout: &Layout<Ink>,
    transform: Affine,
    color: Color,
) {
    for line in layout.lines() {
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                continue;
            };
            let mut x = glyph_run.offset();
            let y = glyph_run.baseline();
            let run = glyph_run.run();
            let glyph_transform = run
                .synthesis()
                .skew()
                .map(|angle| Affine::skew(f64::from(angle.to_radians().tan()), 0.0));
            let glyphs: Vec<Glyph> = glyph_run
                .glyphs()
                .map(|glyph| {
                    let positioned = Glyph {
                        id: glyph.id,
                        x: x + glyph.x,
                        y: y + glyph.y,
                    };
                    x += glyph.advance;
                    positioned
                })
                .collect();
            painter
                .glyphs(run.font(), color)
                .transform(transform)
                .glyph_transform(glyph_transform)
                .font_size(run.font_size())
                .normalized_coords(run.normalized_coords())
                .draw(&peniko::Style::Fill(Fill::NonZero), glyphs.iter().copied());
        }
    }
}
