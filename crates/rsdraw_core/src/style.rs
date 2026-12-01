// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shared shape styles: color, fill, dash, size, font and alignment.
//!
//! A style is a small closed set of named values, not a free color or number.
//! The theme maps each name to the values that the renderer uses.

use peniko::Color;
use serde::{Deserialize, Serialize};

/// The twelve named shape colors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ColorName {
    /// Black in the light theme, near white in the dark theme.
    #[default]
    Black,
    /// Grey.
    Grey,
    /// Light violet.
    LightViolet,
    /// Violet.
    Violet,
    /// Blue.
    Blue,
    /// Light blue.
    LightBlue,
    /// Yellow.
    Yellow,
    /// Orange.
    Orange,
    /// Green.
    Green,
    /// Light green.
    LightGreen,
    /// Light red.
    LightRed,
    /// Red.
    Red,
}

impl ColorName {
    /// Every color, in the order of the style panel.
    pub const ALL: [Self; 12] = [
        Self::Black,
        Self::Grey,
        Self::LightViolet,
        Self::Violet,
        Self::Blue,
        Self::LightBlue,
        Self::Yellow,
        Self::Orange,
        Self::Green,
        Self::LightGreen,
        Self::LightRed,
        Self::Red,
    ];
}

/// How the inside of a closed shape is painted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FillStyle {
    /// No fill.
    #[default]
    None,
    /// A pale tint of the shape color.
    Semi,
    /// The canvas background color under an outline.
    Solid,
    /// Diagonal hatching in the shape color.
    Pattern,
    /// The shape color itself.
    Fill,
}

impl FillStyle {
    /// Every fill, in the order of the style panel.
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::Semi,
        Self::Solid,
        Self::Pattern,
        Self::Fill,
    ];
}

/// How an outline is stroked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DashStyle {
    /// A line with the irregularity of a hand drawing.
    #[default]
    Draw,
    /// Dashes.
    Dashed,
    /// Dots.
    Dotted,
    /// A plain line.
    Solid,
}

impl DashStyle {
    /// Every dash style, in the order of the style panel.
    pub const ALL: [Self; 4] = [Self::Draw, Self::Dashed, Self::Dotted, Self::Solid];
}

/// The four sizes, which set stroke width and text size together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SizeStyle {
    /// Small.
    S,
    /// Medium.
    #[default]
    M,
    /// Large.
    L,
    /// Extra large.
    Xl,
}

impl SizeStyle {
    /// Every size, in the order of the style panel.
    pub const ALL: [Self; 4] = [Self::S, Self::M, Self::L, Self::Xl];

    /// The stroke width in page units.
    pub fn stroke_width(self) -> f64 {
        match self {
            Self::S => 2.0,
            Self::M => 3.5,
            Self::L => 5.0,
            Self::Xl => 10.0,
        }
    }

    /// The font size of a text shape.
    pub fn font_size(self) -> f64 {
        match self {
            Self::S => 18.0,
            Self::M => 24.0,
            Self::L => 36.0,
            Self::Xl => 44.0,
        }
    }

    /// The font size of a label inside a shape.
    pub fn label_font_size(self) -> f64 {
        match self {
            Self::S => 18.0,
            Self::M => 22.0,
            Self::L => 26.0,
            Self::Xl => 32.0,
        }
    }

    /// The font size of a label on an arrow.
    pub fn arrow_label_font_size(self) -> f64 {
        match self {
            Self::S => 18.0,
            Self::M => 20.0,
            Self::L => 24.0,
            Self::Xl => 28.0,
        }
    }

    /// The width of a highlighter stroke.
    pub fn highlight_width(self) -> f64 {
        match self {
            Self::S => 14.0,
            Self::M => 22.0,
            Self::L => 32.0,
            Self::Xl => 48.0,
        }
    }
}

/// The four text faces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FontStyle {
    /// A handwriting face.
    #[default]
    Draw,
    /// A sans serif face.
    Sans,
    /// A serif face.
    Serif,
    /// A monospaced face.
    Mono,
}

impl FontStyle {
    /// Every font, in the order of the style panel.
    pub const ALL: [Self; 4] = [Self::Draw, Self::Sans, Self::Serif, Self::Mono];
}

/// Horizontal text alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Align {
    /// Aligned to the start edge.
    Start,
    /// Centered.
    #[default]
    Middle,
    /// Aligned to the end edge.
    End,
}

impl Align {
    /// Every alignment, in the order of the style panel.
    pub const ALL: [Self; 3] = [Self::Start, Self::Middle, Self::End];
}

/// The end of an arrow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArrowHead {
    /// No head.
    #[default]
    None,
    /// Two open strokes.
    Arrow,
    /// A filled triangle.
    Triangle,
    /// A filled dot.
    Dot,
    /// A filled diamond.
    Diamond,
    /// A bar across the line.
    Bar,
}

impl ArrowHead {
    /// Every arrowhead, in the order of the style panel.
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Arrow,
        Self::Triangle,
        Self::Dot,
        Self::Diamond,
        Self::Bar,
    ];
}

/// The style values of one shape, and the values that the next shape receives.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    /// The stroke, text and fill color.
    pub color: ColorName,
    /// The fill of a closed shape.
    pub fill: FillStyle,
    /// The stroke style.
    pub dash: DashStyle,
    /// The stroke and text size.
    pub size: SizeStyle,
    /// The text face.
    pub font: FontStyle,
    /// The horizontal text alignment.
    pub align: Align,
    /// The opacity of the whole shape, from 0 to 1.
    pub opacity: f64,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            color: ColorName::Black,
            fill: FillStyle::None,
            dash: DashStyle::Draw,
            size: SizeStyle::M,
            font: FontStyle::Draw,
            align: Align::Middle,
            opacity: 1.0,
        }
    }
}

/// The opacity steps of the style panel slider.
pub const OPACITY_STEPS: [f64; 5] = [0.1, 0.25, 0.5, 0.75, 1.0];

/// The color values of one named color in one theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorSet {
    /// The stroke and text color, and the color of a full fill.
    pub solid: Color,
    /// The pale tint of a semi fill.
    pub semi: Color,
    /// The hatching color of a pattern fill.
    pub pattern: Color,
    /// The paper color of a note.
    pub note: Color,
    /// The ink color of a highlighter stroke.
    pub highlight: Color,
}

/// The canvas colors of a theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// True for the dark theme.
    pub dark: bool,
    /// The canvas background.
    pub background: Color,
    /// The background of a solid fill.
    pub solid: Color,
    /// The grid dots.
    pub grid: Color,
    /// Default text color.
    pub text: Color,
    /// The selection outline and handles.
    pub selection: Color,
    /// The fill of the selection brush.
    pub brush_fill: Color,
    /// The outline of the selection brush.
    pub brush_stroke: Color,
    /// The laser pointer.
    pub laser: Color,
    /// The outline and heading of a frame.
    pub frame_stroke: Color,
    /// The inside of a frame.
    pub frame_fill: Color,
    /// The text of a frame heading.
    pub frame_heading: Color,
    colors: [ColorSet; 12],
}

const fn rgb(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const fn set(solid: u32, semi: u32, pattern: u32, note: u32, highlight: u32) -> ColorSet {
    ColorSet {
        solid: rgb(solid),
        semi: rgb(semi),
        pattern: rgb(pattern),
        note: rgb(note),
        highlight: rgb(highlight),
    }
}

impl Theme {
    /// The light theme.
    pub fn light() -> Self {
        Self {
            dark: false,
            background: rgb(0xf9fafb),
            solid: rgb(0xfcfffe),
            grid: rgb(0xd3d6da),
            text: rgb(0x000000),
            selection: rgb(0xc44622),
            brush_fill: Color::from_rgba8(144, 144, 144, 51),
            brush_stroke: Color::from_rgba8(144, 144, 144, 64),
            laser: rgb(0xff0000),
            frame_stroke: rgb(0x161616),
            frame_fill: rgb(0xffffff),
            frame_heading: rgb(0x3a3a3a),
            colors: [
                set(0x1d1d1d, 0xe8e8e8, 0x494949, 0xfce19c, 0xfddd00),
                set(0x9fa8b2, 0xeceef0, 0xbcc3c9, 0xc3ccd5, 0xcbe7f1),
                set(0xe085f4, 0xf5eafa, 0xe9acf8, 0xff88ff, 0xff88ff),
                set(0xae3ec9, 0xecdcf2, 0xbd63d3, 0xdb91fd, 0xc77cff),
                set(0x4465e9, 0xdce1f8, 0x6681ee, 0x8aa3ff, 0x10acff),
                set(0x4ba1f1, 0xddedfa, 0x6fbbf8, 0x6fc4ff, 0x00f4ff),
                set(0xf1ac4b, 0xf9f0e6, 0xfecb92, 0xfed49a, 0xfddd00),
                set(0xe16919, 0xf8e2d4, 0xf1a374, 0xfab778, 0xffa500),
                set(0x099268, 0xd3e9e3, 0x39a785, 0x65e2a8, 0x00ffc8),
                set(0x4cb05e, 0xdbf0e0, 0x65cb78, 0x98d08a, 0x65f641),
                set(0xf87777, 0xf4dadb, 0xfe9e9e, 0xff9e99, 0xff7fa3),
                set(0xe03131, 0xf4dadb, 0xe55959, 0xfc8282, 0xff636e),
            ],
        }
    }

    /// The dark theme.
    pub fn dark() -> Self {
        Self {
            dark: true,
            background: rgb(0x101011),
            solid: rgb(0x1c1c1e),
            grid: rgb(0x34373c),
            text: rgb(0xf2f2f2),
            selection: rgb(0xff7850),
            brush_fill: Color::from_rgba8(180, 180, 180, 26),
            brush_stroke: Color::from_rgba8(180, 180, 180, 64),
            laser: rgb(0xff0000),
            frame_stroke: rgb(0x48484a),
            frame_fill: rgb(0x000000),
            frame_heading: rgb(0xc8c8c8),
            colors: [
                set(0xf2f2f2, 0x2c3036, 0x989898, 0x2c2c2c, 0xd2b700),
                set(0x9398b0, 0x33373c, 0x8388a0, 0x484a52, 0x9cb4cb),
                set(0xe599f7, 0x383442, 0xb583c9, 0x9d409d, 0xc400c7),
                set(0xae3ec9, 0x30293c, 0x873fa3, 0x6f239c, 0x9e00ee),
                set(0x4f72fc, 0x262d40, 0x3c5cdd, 0x2a3f98, 0x0079d2),
                set(0x4dabf7, 0x2a3642, 0x4290e0, 0x2f5e97, 0x00bdc8),
                set(0xffc034, 0x3b352b, 0xcba371, 0x6b5a2c, 0xd2b700),
                set(0xf76707, 0x3b2e27, 0xbc5d1a, 0x7f3b12, 0xd07a00),
                set(0x099268, 0x253231, 0x366a53, 0x1c5b47, 0x009774),
                set(0x40c057, 0x2a3830, 0x4e874e, 0x30602e, 0x00a000),
                set(0xff8787, 0x3c2b2b, 0xc77a7a, 0x7c3232, 0xdb005b),
                set(0xe03131, 0x382726, 0xb33434, 0x6a1b1b, 0xde002c),
            ],
        }
    }

    /// The color values of `name`.
    pub fn color(&self, name: ColorName) -> &ColorSet {
        &self.colors[name as usize]
    }
}

/// `color` with its alpha multiplied by `opacity`.
pub fn with_opacity(color: Color, opacity: f64) -> Color {
    color.multiply_alpha(opacity as f32)
}
