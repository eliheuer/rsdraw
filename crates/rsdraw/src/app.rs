// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The application: the editor and the interface around the canvas.
//!
//! The interface is laid out again for every event and every frame, from the editor
//! state alone. A layout is a list of panels and a list of items; an item is a rectangle,
//! what it looks like, and the command that it runs. Painting and hit testing read the
//! same list, so they cannot disagree.
//!
//! Nothing here depends on a window toolkit. The host passes input in window
//! coordinates and paints through an `imaging` painter.

use std::path::PathBuf;

use rsdraw_core::Editor;
use rsdraw_core::document::Document;
use rsdraw_core::editor::{Cursor, Key, Modifiers, PointerButton, Shared, StyleChange, Tool};
use rsdraw_core::geo::GeoKind;
use rsdraw_core::imaging::{BlurredRoundedRect, Composite, PaintSink, Painter};
use rsdraw_core::kurbo::{Affine, Circle, Line, Point, Rect, Shape as _, Size, Stroke, Vec2};
use rsdraw_core::peniko::Color;
use rsdraw_core::style::{
    Align, ArrowHead, ColorName, DashStyle, FillStyle, FontStyle, OPACITY_STEPS, SizeStyle,
};
use rsdraw_core::text::{Face, TextSpec};

use crate::icons::{self, Icon};

/// A command that an interface item or a shortcut runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Action {
    Tool(Tool),
    Style(StyleChange),
    Undo,
    Redo,
    Delete,
    Duplicate,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Reorder {
        forward: bool,
        to_end: bool,
    },
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ZoomFit,
    ZoomSelection,
    OpenMenu(Menu),
    New,
    Open,
    Save,
    SaveAs,
    ExportPng,
    ToggleDark,
    ToggleGrid,
    Page(usize),
    AddPage,
    DeletePage,
    /// The opacity slider: a press or a drag sets the nearest step.
    OpacitySlider,
}

/// A popup menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Menu {
    Main,
    Pages,
    Zoom,
    MoreTools,
}

#[derive(Clone, Debug)]
enum Visual {
    /// An icon button. `strong` marks the active tool with the accent color.
    Icon {
        icon: Icon,
        active: bool,
        strong: bool,
    },
    Swatch {
        color: ColorName,
        active: bool,
    },
    /// A button with centered text.
    Label {
        text: String,
        active: bool,
        face: Face,
    },
    /// A menu row.
    Row {
        label: String,
        shortcut: &'static str,
        checked: bool,
    },
    Opacity {
        value: Option<f64>,
    },
}

#[derive(Clone, Debug)]
struct Item {
    rect: Rect,
    action: Action,
    visual: Visual,
    enabled: bool,
}

/// A menu row: label, shortcut, command, enabled, checked. `None` is a rule.
type MenuRow = Option<(String, &'static str, Action, bool, bool)>;

/// How a panel is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PanelStyle {
    /// A white card with a shadow.
    Raised,
    /// A flat grey area with no shadow.
    Muted,
    /// Nothing is drawn. The area still keeps the pointer away from the canvas.
    Clear,
}

#[derive(Default)]
struct Layout {
    panels: Vec<(Rect, PanelStyle)>,
    items: Vec<Item>,
    rules: Vec<Line>,
    popup: Option<Rect>,
    popup_items: Vec<Item>,
    popup_rules: Vec<Line>,
}

impl Layout {
    fn item_at(&self, at: Point) -> Option<&Item> {
        if self.popup.is_some() {
            return self.popup_items.iter().find(|item| item.rect.contains(at));
        }
        self.items.iter().find(|item| item.rect.contains(at))
    }

    fn hover_changed(&self, from: Point, to: Point) -> bool {
        self.item_at(from).map(|item| item.rect) != self.item_at(to).map(|item| item.rect)
    }

    fn covers(&self, at: Point) -> bool {
        self.popup.is_some_and(|popup| popup.contains(at))
            || self.panels.iter().any(|(panel, _)| panel.contains(at))
    }
}

/// The interface colors.
struct Chrome {
    panel: Color,
    border: Color,
    text: Color,
    muted: Color,
    hover: Color,
    accent: Color,
    on_accent: Color,
    rule: Color,
    selected: Color,
    muted_panel: Color,
}

impl Chrome {
    fn new(dark: bool) -> Self {
        if dark {
            Self {
                panel: Color::from_rgb8(0x2a, 0x2c, 0x30),
                border: Color::from_rgb8(0x3c, 0x3f, 0x45),
                text: Color::from_rgb8(0xf2, 0xf2, 0xf2),
                muted: Color::from_rgb8(0x8d, 0x92, 0x9a),
                hover: Color::from_rgba8(255, 255, 255, 20),
                accent: Color::from_rgb8(0x42, 0x85, 0xf4),
                on_accent: Color::WHITE,
                rule: Color::from_rgb8(0x3c, 0x3f, 0x45),
                selected: Color::from_rgb8(0x3d, 0x40, 0x47),
                muted_panel: Color::from_rgb8(0x1f, 0x21, 0x25),
            }
        } else {
            Self {
                panel: Color::from_rgb8(0xff, 0xff, 0xff),
                border: Color::from_rgb8(0xea, 0xec, 0xee),
                text: Color::from_rgb8(0x1d, 0x1d, 0x1d),
                muted: Color::from_rgb8(0x8a, 0x8f, 0x97),
                hover: Color::from_rgba8(0, 0, 0, 13),
                accent: Color::from_rgb8(0x2f, 0x80, 0xed),
                on_accent: Color::WHITE,
                rule: Color::from_rgb8(0xe8, 0xea, 0xed),
                selected: Color::from_rgb8(0xee, 0xef, 0xf1),
                muted_panel: Color::from_rgb8(0xec, 0xee, 0xf1),
            }
        }
    }
}

const MARGIN: f64 = 8.0;
const PAD: f64 = 3.0;
const TOOL: f64 = 44.0;
const CELL: f64 = 36.0;
const STYLE_WIDTH: f64 = 144.0;
/// The height of the quick action strip and of the zoom tab.
const STRIP: f64 = 40.0;
const ROW: f64 = 32.0;
const MENU_WIDTH: f64 = 236.0;

/// The application state.
pub(crate) struct App {
    pub(crate) editor: Editor,
    pub(crate) size: Size,
    pub(crate) path: Option<PathBuf>,
    menu: Option<Menu>,
    pointer: Point,
    /// The item on which the button went down.
    pressed: Option<Action>,
    /// The canvas has the pointer until the button goes up.
    canvas_drag: bool,
    /// The geometric shape of the toolbar button.
    last_geo: GeoKind,
    clipboard: Option<copypasta::ClipboardContext>,
    /// Clipboard text for a session without a system clipboard.
    local_clipboard: String,
    /// A message for the user, shown at the top of the canvas.
    pub(crate) notice: Option<String>,
    /// True when no window exists; file dialogs and the system clipboard are not used.
    pub(crate) headless: bool,
}

impl App {
    pub(crate) fn new(headless: bool) -> Self {
        Self {
            editor: Editor::new(),
            size: Size::new(1280.0, 800.0),
            path: None,
            menu: None,
            pointer: Point::new(-1.0, -1.0),
            pressed: None,
            canvas_drag: false,
            last_geo: GeoKind::Rectangle,
            clipboard: None,
            local_clipboard: String::new(),
            notice: None,
            headless,
        }
    }

    /// The window title.
    pub(crate) fn title(&self) -> String {
        let name = self
            .path
            .as_ref()
            .and_then(|path| path.file_name())
            .map_or_else(
                || "Untitled".to_owned(),
                |name| name.to_string_lossy().into_owned(),
            );
        let mark = if self.editor.unsaved { " (edited)" } else { "" };
        format!("{name}{mark} - rsdraw")
    }

    pub(crate) fn resize(&mut self, size: Size) {
        self.size = size;
        self.editor.viewport = size;
    }

    pub(crate) fn open_path(&mut self, path: PathBuf) {
        let result = std::fs::read_to_string(&path)
            .map_err(|error| error.to_string())
            .and_then(|json| Document::from_json(&json));
        match result {
            Ok(document) => {
                self.editor.load(document);
                self.path = Some(path);
                self.notice = None;
            }
            Err(error) => {
                self.notice = Some(format!("Could not open {}: {error}", path.display()));
            }
        }
    }

    fn save_to(&mut self, path: PathBuf) {
        match std::fs::write(&path, self.editor.document.to_json()) {
            Ok(()) => {
                self.editor.unsaved = false;
                self.path = Some(path);
                self.notice = None;
            }
            Err(error) => {
                self.notice = Some(format!("Could not save {}: {error}", path.display()));
            }
        }
    }

    // --- Layout ---

    fn layout(&self) -> Layout {
        let mut layout = Layout::default();
        let editor = &self.editor;
        let (width, height) = (self.size.width, self.size.height);
        let icon = |icon: Icon, active: bool| Visual::Icon {
            icon,
            active,
            strong: false,
        };

        // Top left: the menu and the page, drawn directly on the canvas.
        let page_name = editor.current_page().name.clone();
        let page_width = 84.0;
        let top = Rect::new(MARGIN, MARGIN, MARGIN + STRIP + page_width, MARGIN + STRIP);
        layout.panels.push((top, PanelStyle::Clear));
        layout.items.push(Item {
            rect: Rect::new(top.x0, top.y0, top.x0 + STRIP, top.y1),
            action: Action::OpenMenu(Menu::Main),
            visual: icon(Icon::Menu, self.menu == Some(Menu::Main)),
            enabled: true,
        });
        layout.items.push(Item {
            rect: Rect::new(top.x0 + STRIP, top.y0, top.x1, top.y1),
            action: Action::OpenMenu(Menu::Pages),
            visual: Visual::Label {
                text: page_name,
                active: self.menu == Some(Menu::Pages),
                face: Face::Ui,
            },
            enabled: true,
        });

        // Bottom center: the tools, and above them the quick actions.
        let tools: [(Tool, Icon); 8] = [
            (Tool::Select, Icon::Select),
            (Tool::Hand, Icon::Hand),
            (Tool::Draw, Icon::Draw),
            (Tool::Eraser, Icon::Eraser),
            (Tool::Arrow, Icon::Arrow),
            (Tool::Text, Icon::Text),
            (Tool::Note, Icon::Note),
            (Tool::Geo(self.last_geo), Icon::Geo(self.last_geo)),
        ];
        let bar_width = TOOL * 9.0 + PAD * 2.0;
        let bar = Rect::new(
            (width - bar_width) / 2.0,
            height - MARGIN - TOOL - PAD * 2.0,
            (width + bar_width) / 2.0,
            height - MARGIN,
        );
        let has_selection = !editor.selection.is_empty();
        let quick = [
            (Action::Undo, Icon::Undo, editor.history.can_undo()),
            (Action::Redo, Icon::Redo, editor.history.can_redo()),
            (Action::Delete, Icon::Trash, has_selection),
            (Action::Duplicate, Icon::Duplicate, has_selection),
        ];
        // The strip runs down behind the toolbar, so the two read as one piece.
        let strip_x = bar.x0 + 10.0;
        layout.panels.push((
            Rect::new(
                strip_x,
                bar.y0 - STRIP,
                strip_x + STRIP * quick.len() as f64 + 8.0,
                bar.y0 + 12.0,
            ),
            PanelStyle::Muted,
        ));
        for (index, (action, quick_icon, enabled)) in quick.into_iter().enumerate() {
            let x = strip_x + 4.0 + STRIP * index as f64;
            layout.items.push(Item {
                rect: Rect::new(x, bar.y0 - STRIP + 2.0, x + STRIP, bar.y0 - 2.0),
                action,
                visual: icon(quick_icon, false),
                enabled,
            });
        }
        layout.panels.push((bar, PanelStyle::Raised));
        let in_more = matches!(
            editor.tool,
            Tool::Line | Tool::Highlight | Tool::Laser | Tool::Frame
        ) || matches!(editor.tool, Tool::Geo(kind) if kind != self.last_geo);
        for (index, (tool, tool_icon)) in tools.into_iter().enumerate() {
            let x = bar.x0 + PAD + TOOL * index as f64;
            layout.items.push(Item {
                rect: Rect::new(x, bar.y0 + PAD, x + TOOL, bar.y0 + PAD + TOOL),
                action: Action::Tool(tool),
                visual: Visual::Icon {
                    icon: tool_icon,
                    active: editor.tool == tool,
                    strong: true,
                },
                enabled: true,
            });
        }
        let more_x = bar.x0 + PAD + TOOL * 8.0;
        layout.items.push(Item {
            rect: Rect::new(more_x, bar.y0 + PAD, more_x + TOOL, bar.y0 + PAD + TOOL),
            action: Action::OpenMenu(Menu::MoreTools),
            visual: Visual::Icon {
                icon: Icon::ChevronUp,
                active: in_more || self.menu == Some(Menu::MoreTools),
                strong: in_more,
            },
            enabled: true,
        });

        // Bottom left: zoom, as a tab in the corner of the window.
        let zoom_label = 52.0;
        let zoom = Rect::new(
            -12.0,
            height - STRIP,
            4.0 + 32.0 * 2.0 + zoom_label + 4.0,
            height + 12.0,
        );
        layout.panels.push((zoom, PanelStyle::Muted));
        let (zx, zy) = (4.0, zoom.y0 + 2.0);
        let zh = STRIP - 4.0;
        layout.items.push(Item {
            rect: Rect::new(zx, zy, zx + 32.0, zy + zh),
            action: Action::ZoomOut,
            visual: icon(Icon::Minus, false),
            enabled: true,
        });
        layout.items.push(Item {
            rect: Rect::new(zx + 32.0, zy, zx + 32.0 + zoom_label, zy + zh),
            action: Action::OpenMenu(Menu::Zoom),
            visual: Visual::Label {
                text: format!("{}%", (editor.camera().zoom * 100.0).round()),
                active: self.menu == Some(Menu::Zoom),
                face: Face::Ui,
            },
            enabled: true,
        });
        layout.items.push(Item {
            rect: Rect::new(zx + 32.0 + zoom_label, zy, zx + 64.0 + zoom_label, zy + zh),
            action: Action::ZoomIn,
            visual: icon(Icon::Plus, false),
            enabled: true,
        });

        self.layout_style_panel(&mut layout);
        self.layout_popup(&mut layout, top, bar, zoom);
        layout
    }

    fn layout_style_panel(&self, layout: &mut Layout) {
        let summary = self.editor.style_summary();
        let x0 = self.size.width - MARGIN - PAD * 2.0 - STYLE_WIDTH + PAD;
        let top = MARGIN + PAD;
        let mut y = top;
        let mut items: Vec<Item> = Vec::new();
        let mut rules: Vec<f64> = Vec::new();

        if let Some(color) = summary.color {
            for (index, name) in ColorName::ALL.into_iter().enumerate() {
                let (col, row) = ((index % 4) as f64, (index / 4) as f64);
                items.push(Item {
                    rect: Rect::from_origin_size((x0 + col * CELL, y + row * CELL), (CELL, CELL)),
                    action: Action::Style(StyleChange::Color(name)),
                    visual: Visual::Swatch {
                        color: name,
                        active: color.is(name),
                    },
                    enabled: true,
                });
            }
            y += CELL * 3.0;
        }
        if let Some(opacity) = summary.opacity {
            items.push(Item {
                rect: Rect::new(x0, y, x0 + STYLE_WIDTH, y + CELL),
                action: Action::OpacitySlider,
                visual: Visual::Opacity {
                    value: match opacity {
                        Shared::Value(v) => Some(v),
                        Shared::Mixed => None,
                    },
                },
                enabled: true,
            });
            y += CELL;
        }

        // One row of equal cells for each property.
        let row = |items: &mut Vec<Item>, y: &mut f64, cells: Vec<(Action, Visual)>| {
            let count = cells.len() as f64;
            let per_row = if count > 6.0 { 4.0 } else { count };
            let cell_width = STYLE_WIDTH / per_row;
            for (index, (action, visual)) in cells.into_iter().enumerate() {
                let (col, line) = (
                    (index % per_row as usize) as f64,
                    (index / per_row as usize) as f64,
                );
                items.push(Item {
                    rect: Rect::from_origin_size(
                        (x0 + col * cell_width, *y + line * CELL),
                        (cell_width, CELL),
                    ),
                    action,
                    visual,
                    enabled: true,
                });
            }
            *y += CELL * (count / per_row).ceil();
        };
        let icon = |icon: Icon, active: bool| Visual::Icon {
            icon,
            active,
            strong: false,
        };

        let first_group = y;
        if let Some(fill) = summary.fill {
            row(
                &mut items,
                &mut y,
                FillStyle::ALL
                    .into_iter()
                    .map(|v| {
                        (
                            Action::Style(StyleChange::Fill(v)),
                            icon(Icon::Fill(v), fill.is(v)),
                        )
                    })
                    .collect(),
            );
        }
        if let Some(dash) = summary.dash {
            row(
                &mut items,
                &mut y,
                DashStyle::ALL
                    .into_iter()
                    .map(|v| {
                        (
                            Action::Style(StyleChange::Dash(v)),
                            icon(Icon::Dash(v), dash.is(v)),
                        )
                    })
                    .collect(),
            );
        }
        if let Some(size) = summary.size {
            row(
                &mut items,
                &mut y,
                SizeStyle::ALL
                    .into_iter()
                    .map(|v| {
                        let text = match v {
                            SizeStyle::S => "S",
                            SizeStyle::M => "M",
                            SizeStyle::L => "L",
                            SizeStyle::Xl => "XL",
                        };
                        (
                            Action::Style(StyleChange::Size(v)),
                            Visual::Label {
                                text: text.into(),
                                active: size.is(v),
                                face: Face::UiBold,
                            },
                        )
                    })
                    .collect(),
            );
        }
        if y > first_group && first_group > top {
            rules.push(first_group);
        }
        let text_group = y;
        if let Some(font) = summary.font {
            row(
                &mut items,
                &mut y,
                FontStyle::ALL
                    .into_iter()
                    .map(|v| {
                        (
                            Action::Style(StyleChange::Font(v)),
                            Visual::Label {
                                text: "Aa".into(),
                                active: font.is(v),
                                face: Face::Shape(v),
                            },
                        )
                    })
                    .collect(),
            );
        }
        if let Some(align) = summary.align {
            row(
                &mut items,
                &mut y,
                Align::ALL
                    .into_iter()
                    .map(|v| {
                        (
                            Action::Style(StyleChange::Align(v)),
                            icon(Icon::Align(v), align.is(v)),
                        )
                    })
                    .collect(),
            );
        }
        if y > text_group && text_group > top {
            rules.push(text_group);
        }
        let last_group = y;
        if let Some(geo) = summary.geo {
            row(
                &mut items,
                &mut y,
                GeoKind::ALL
                    .into_iter()
                    .map(|v| {
                        (
                            Action::Style(StyleChange::Geo(v)),
                            icon(Icon::Geo(v), geo.is(v)),
                        )
                    })
                    .collect(),
            );
        }
        if let (Some(start), Some(end)) = (summary.head_start, summary.head_end) {
            row(
                &mut items,
                &mut y,
                ArrowHead::ALL
                    .into_iter()
                    .map(|v| {
                        (
                            Action::Style(StyleChange::HeadStart(v)),
                            icon(Icon::Head(v, true), start.is(v)),
                        )
                    })
                    .collect(),
            );
            row(
                &mut items,
                &mut y,
                ArrowHead::ALL
                    .into_iter()
                    .map(|v| {
                        (
                            Action::Style(StyleChange::HeadEnd(v)),
                            icon(Icon::Head(v, false), end.is(v)),
                        )
                    })
                    .collect(),
            );
        }
        if y > last_group && last_group > top {
            rules.push(last_group);
        }
        if items.is_empty() {
            return;
        }
        layout.panels.push((
            Rect::new(x0 - PAD, MARGIN, x0 + STYLE_WIDTH + PAD, y + PAD),
            PanelStyle::Raised,
        ));
        layout.items.extend(items);
        layout.rules.extend(
            rules
                .into_iter()
                .map(|y| Line::new((x0 - PAD, y), (x0 + STYLE_WIDTH + PAD, y))),
        );
    }

    fn layout_popup(&self, layout: &mut Layout, top: Rect, bar: Rect, zoom: Rect) {
        let Some(menu) = self.menu else {
            return;
        };
        let editor = &self.editor;
        if menu == Menu::MoreTools {
            let mut tools: Vec<(Tool, Icon)> = GeoKind::ALL
                .into_iter()
                .map(|kind| (Tool::Geo(kind), Icon::Geo(kind)))
                .collect();
            tools.extend([
                (Tool::Line, Icon::Line),
                (Tool::Highlight, Icon::Highlight),
                (Tool::Laser, Icon::Laser),
                (Tool::Frame, Icon::Frame),
            ]);
            let columns = 4;
            let rows = tools.len().div_ceil(columns);
            let size = Size::new(
                TOOL * columns as f64 + PAD * 2.0,
                TOOL * rows as f64 + PAD * 2.0,
            );
            let origin = Point::new(bar.x1 - size.width, bar.y0 - MARGIN - size.height);
            layout.popup = Some(Rect::from_origin_size(origin, size));
            for (index, (tool, icon)) in tools.into_iter().enumerate() {
                let (col, row) = ((index % columns) as f64, (index / columns) as f64);
                layout.popup_items.push(Item {
                    rect: Rect::from_origin_size(
                        (origin.x + PAD + col * TOOL, origin.y + PAD + row * TOOL),
                        (TOOL, TOOL),
                    ),
                    action: Action::Tool(tool),
                    visual: Visual::Icon {
                        icon,
                        active: editor.tool == tool,
                        strong: true,
                    },
                    enabled: true,
                });
            }
            return;
        }

        // The other menus are lists of rows. `None` is a rule between groups.
        let has_selection = !editor.selection.is_empty();
        let row = |label: &str, shortcut: &'static str, action: Action, enabled: bool| {
            Some((label.to_owned(), shortcut, action, enabled, false))
        };
        let rows: Vec<MenuRow> = match menu {
            Menu::Main => vec![
                row("New", "Cmd N", Action::New, true),
                row("Open...", "Cmd O", Action::Open, true),
                row("Save", "Cmd S", Action::Save, true),
                row("Save As...", "Shift Cmd S", Action::SaveAs, true),
                row("Export PNG...", "Shift Cmd E", Action::ExportPng, true),
                None,
                row("Undo", "Cmd Z", Action::Undo, editor.history.can_undo()),
                row(
                    "Redo",
                    "Shift Cmd Z",
                    Action::Redo,
                    editor.history.can_redo(),
                ),
                None,
                row("Cut", "Cmd X", Action::Cut, has_selection),
                row("Copy", "Cmd C", Action::Copy, has_selection),
                row("Paste", "Cmd V", Action::Paste, true),
                row("Duplicate", "Cmd D", Action::Duplicate, has_selection),
                row("Delete", "Del", Action::Delete, has_selection),
                row("Select All", "Cmd A", Action::SelectAll, true),
                None,
                row(
                    "Bring to Front",
                    "Shift ]",
                    Action::Reorder {
                        forward: true,
                        to_end: true,
                    },
                    has_selection,
                ),
                row(
                    "Bring Forward",
                    "]",
                    Action::Reorder {
                        forward: true,
                        to_end: false,
                    },
                    has_selection,
                ),
                row(
                    "Send Backward",
                    "[",
                    Action::Reorder {
                        forward: false,
                        to_end: false,
                    },
                    has_selection,
                ),
                row(
                    "Send to Back",
                    "Shift [",
                    Action::Reorder {
                        forward: false,
                        to_end: true,
                    },
                    has_selection,
                ),
                None,
                Some((
                    "Dark Mode".into(),
                    "Cmd /",
                    Action::ToggleDark,
                    true,
                    editor.theme.dark,
                )),
                Some((
                    "Show Grid".into(),
                    "Cmd '",
                    Action::ToggleGrid,
                    true,
                    editor.show_grid,
                )),
            ],
            Menu::Pages => {
                let mut rows: Vec<_> = editor
                    .document
                    .pages
                    .iter()
                    .enumerate()
                    .map(|(index, page)| {
                        Some((
                            page.name.clone(),
                            "",
                            Action::Page(index),
                            true,
                            index == editor.page,
                        ))
                    })
                    .collect();
                rows.push(None);
                rows.push(row("Add Page", "", Action::AddPage, true));
                rows.push(row(
                    "Delete Page",
                    "",
                    Action::DeletePage,
                    editor.document.pages.len() > 1,
                ));
                rows
            }
            Menu::Zoom => vec![
                row("Zoom In", "Cmd =", Action::ZoomIn, true),
                row("Zoom Out", "Cmd -", Action::ZoomOut, true),
                row("Zoom to 100%", "Shift 0", Action::ZoomReset, true),
                row("Zoom to Fit", "Shift 1", Action::ZoomFit, true),
                row(
                    "Zoom to Selection",
                    "Shift 2",
                    Action::ZoomSelection,
                    has_selection,
                ),
            ],
            Menu::MoreTools => Vec::new(),
        };
        let content: f64 = rows
            .iter()
            .map(|row| if row.is_some() { ROW } else { 9.0 })
            .sum();
        let size = Size::new(MENU_WIDTH, content + PAD * 2.0);
        let origin = match menu {
            Menu::Zoom => Point::new(MARGIN, zoom.y0 - MARGIN - size.height),
            Menu::Pages => Point::new(top.x0 + STRIP, top.y1 + 4.0),
            _ => Point::new(top.x0, top.y1 + 4.0),
        };
        layout.popup = Some(Rect::from_origin_size(origin, size));
        let mut y = origin.y + PAD;
        for row in rows {
            match row {
                Some((label, shortcut, action, enabled, checked)) => {
                    layout.popup_items.push(Item {
                        rect: Rect::new(origin.x + PAD, y, origin.x + size.width - PAD, y + ROW),
                        action,
                        visual: Visual::Row {
                            label,
                            shortcut,
                            checked,
                        },
                        enabled,
                    });
                    y += ROW;
                }
                None => {
                    layout.popup_rules.push(Line::new(
                        (origin.x + PAD, y + 4.5),
                        (origin.x + size.width - PAD, y + 4.5),
                    ));
                    y += 9.0;
                }
            }
        }
    }

    // --- Paint ---

    /// Paint the canvas and the interface.
    pub(crate) fn paint<S: PaintSink + ?Sized>(&mut self, painter: &mut Painter<'_, S>) {
        self.editor.viewport = self.size;
        self.editor.paint(painter);
        let chrome = Chrome::new(self.editor.theme.dark);
        let layout = self.layout();
        for (panel, style) in &layout.panels {
            Self::paint_panel(painter, *panel, *style, &chrome);
        }
        for rule in &layout.rules {
            painter
                .stroke(rule.to_path(0.1), &Stroke::new(1.0), chrome.rule)
                .draw();
        }
        let hovered = layout.item_at(self.pointer).map(|item| item.rect);
        let popup_open = layout.popup.is_some();
        for item in &layout.items {
            let hover = !popup_open && hovered == Some(item.rect);
            self.paint_item(painter, item, hover, &chrome);
        }
        if let Some(popup) = layout.popup {
            Self::paint_panel(painter, popup, PanelStyle::Raised, &chrome);
            for rule in &layout.popup_rules {
                painter
                    .stroke(rule.to_path(0.1), &Stroke::new(1.0), chrome.rule)
                    .draw();
            }
            for item in &layout.popup_items {
                self.paint_item(painter, item, hovered == Some(item.rect), &chrome);
            }
        }
        if let Some(notice) = self.notice.clone() {
            let spec = TextSpec::ui(13.0);
            let size = self.editor.text.measure(&notice, &spec);
            let rect = Rect::from_center_size(
                (self.size.width / 2.0, MARGIN + 24.0),
                (size.width + 28.0, 36.0),
            );
            Self::paint_panel(painter, rect, PanelStyle::Raised, &chrome);
            self.editor.text.draw(
                painter,
                &notice,
                &spec,
                Affine::translate((rect.x0 + 14.0, rect.center().y - size.height / 2.0)),
                chrome.text,
            );
        }
    }

    fn paint_panel<S: PaintSink + ?Sized>(
        painter: &mut Painter<'_, S>,
        rect: Rect,
        style: PanelStyle,
        chrome: &Chrome,
    ) {
        match style {
            PanelStyle::Clear => {}
            PanelStyle::Muted => {
                painter
                    .fill(rect.to_rounded_rect(11.0), chrome.muted_panel)
                    .draw();
            }
            PanelStyle::Raised => {
                for (offset, blur, alpha) in [(1.0, 1.5, 34_u8), (3.0, 7.0, 30)] {
                    painter.blurred_rounded_rect(BlurredRoundedRect {
                        transform: Affine::translate((0.0, offset)),
                        rect,
                        color: Color::from_rgba8(0, 0, 0, alpha),
                        radius: 11.0,
                        std_dev: blur,
                        composite: Composite::default(),
                    });
                }
                let shape = rect.to_rounded_rect(11.0);
                painter.fill(shape, chrome.panel).draw();
                painter
                    .stroke(shape, &Stroke::new(1.0), chrome.border)
                    .draw();
            }
        }
    }

    fn paint_item<S: PaintSink + ?Sized>(
        &mut self,
        painter: &mut Painter<'_, S>,
        item: &Item,
        hover: bool,
        chrome: &Chrome,
    ) {
        let rect = item.rect;
        let well = rect.inset(-2.0).to_rounded_rect(8.0);
        let ink = if item.enabled {
            chrome.text
        } else {
            chrome.muted.multiply_alpha(0.6)
        };
        if hover && item.enabled && !matches!(item.visual, Visual::Opacity { .. }) {
            painter.fill(well, chrome.hover).draw();
        }
        match &item.visual {
            Visual::Icon {
                icon,
                active,
                strong,
            } => {
                let mut color = ink;
                if *active && *strong {
                    painter.fill(well, chrome.accent).draw();
                    color = chrome.on_accent;
                } else if *active {
                    painter.fill(well, chrome.selected).draw();
                }
                let behind = if *active && *strong {
                    chrome.accent
                } else {
                    chrome.panel
                };
                // The large buttons of the toolbar carry larger icons.
                let scale = if rect.width() >= TOOL { 1.2 } else { 1.0 };
                icons::paint(painter, *icon, rect, color, behind, scale);
            }
            Visual::Swatch { color, active } => {
                if *active {
                    painter.fill(well, chrome.selected).draw();
                }
                let dot = Circle::new(rect.center(), 7.5).to_path(0.05);
                painter
                    .fill(&dot, self.editor.theme.color(*color).solid)
                    .draw();
            }
            Visual::Label { text, active, face } => {
                if *active {
                    painter.fill(well, chrome.selected).draw();
                }
                let spec = TextSpec {
                    face: *face,
                    size: match face {
                        Face::Shape(_) => 16.0,
                        Face::UiBold => 14.0,
                        Face::Ui => 12.5,
                    },
                    max_width: None,
                    align: Align::Start,
                };
                let size = self.editor.text.measure(text, &spec);
                self.editor.text.draw(
                    painter,
                    text,
                    &spec,
                    Affine::translate((rect.center() - size.to_vec2() / 2.0).to_vec2()),
                    ink,
                );
            }
            Visual::Row {
                label,
                shortcut,
                checked,
            } => {
                let spec = TextSpec::ui(13.0);
                let size = self.editor.text.measure(label, &spec);
                let baseline = rect.center().y - size.height / 2.0;
                self.editor.text.draw(
                    painter,
                    label,
                    &spec,
                    Affine::translate((rect.x0 + 10.0, baseline)),
                    ink,
                );
                let right = if *checked { "On" } else { shortcut };
                if !right.is_empty() {
                    let small = TextSpec::ui(11.5);
                    let size = self.editor.text.measure(right, &small);
                    self.editor.text.draw(
                        painter,
                        right,
                        &small,
                        Affine::translate((
                            rect.x1 - 10.0 - size.width,
                            rect.center().y - size.height / 2.0,
                        )),
                        if *checked {
                            chrome.accent
                        } else {
                            chrome.muted
                        },
                    );
                }
            }
            Visual::Opacity { value } => {
                let (x0, x1, y) = (rect.x0 + 12.0, rect.x1 - 12.0, rect.center().y);
                let track = Line::new((x0 - 4.0, y), (x1, y));
                let cap = Stroke::new(2.5).with_caps(rsdraw_core::kurbo::Cap::Round);
                painter
                    .stroke(track.to_path(0.1), &cap, chrome.accent)
                    .draw();
                let last = (OPACITY_STEPS.len() - 1) as f64;
                if let Some(value) = value {
                    let index = OPACITY_STEPS
                        .iter()
                        .position(|step| (step - value).abs() < 1e-6)
                        .unwrap_or(OPACITY_STEPS.len() - 1);
                    let x = x0 + (x1 - x0) * index as f64 / last;
                    let thumb = Circle::new((x, y), 8.0).to_path(0.05);
                    painter.fill(&thumb, chrome.panel).draw();
                    painter
                        .stroke(&thumb, &Stroke::new(2.0), chrome.text)
                        .draw();
                }
            }
        }
    }

    // --- Commands ---

    fn clipboard_write(&mut self, text: String) {
        use copypasta::ClipboardProvider as _;
        if !self.headless {
            if self.clipboard.is_none() {
                self.clipboard = copypasta::ClipboardContext::new().ok();
            }
            if let Some(clipboard) = &mut self.clipboard
                && clipboard.set_contents(text.clone()).is_ok()
            {
                return;
            }
        }
        self.local_clipboard = text;
    }

    fn clipboard_read(&mut self) -> String {
        use copypasta::ClipboardProvider as _;
        if !self.headless {
            if self.clipboard.is_none() {
                self.clipboard = copypasta::ClipboardContext::new().ok();
            }
            if let Some(clipboard) = &mut self.clipboard
                && let Ok(text) = clipboard.get_contents()
            {
                return text;
            }
        }
        self.local_clipboard.clone()
    }

    fn set_opacity_from_pointer(&mut self, rect: Rect) {
        let (x0, x1) = (rect.x0 + 12.0, rect.x1 - 12.0);
        let t = ((self.pointer.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
        let index = (t * (OPACITY_STEPS.len() - 1) as f64).round() as usize;
        let value = OPACITY_STEPS[index];
        let current = self.editor.style_summary().opacity;
        if !current.is_some_and(|shared| shared.is(value)) {
            self.editor.apply_style(StyleChange::Opacity(value));
        }
    }

    /// Run a command.
    pub(crate) fn perform(&mut self, action: Action) {
        let keep_menu = matches!(action, Action::OpenMenu(_));
        if !keep_menu {
            self.menu = None;
        }
        self.notice = None;
        match action {
            Action::Tool(tool) => {
                if let Tool::Geo(kind) = tool {
                    self.last_geo = kind;
                }
                self.editor.set_tool(tool);
            }
            Action::Style(change) => {
                self.editor.apply_style(change);
                if let (StyleChange::Geo(kind), Tool::Geo(_)) = (change, self.editor.tool) {
                    self.last_geo = kind;
                }
            }
            Action::Undo => self.editor.undo(),
            Action::Redo => self.editor.redo(),
            Action::Delete => self.editor.delete_selection(),
            Action::Duplicate => self.editor.duplicate_selection(),
            Action::Cut => {
                if let Some(text) = self.editor.cut() {
                    self.clipboard_write(text);
                }
            }
            Action::Copy => {
                if let Some(text) = self.editor.copy() {
                    self.clipboard_write(text);
                }
            }
            Action::Paste => {
                let text = self.clipboard_read();
                self.editor.paste(&text);
            }
            Action::SelectAll => self.editor.select_all(),
            Action::Reorder { forward, to_end } => self.editor.reorder(forward, to_end),
            Action::ZoomIn => self.editor.zoom_in(),
            Action::ZoomOut => self.editor.zoom_out(),
            Action::ZoomReset => self.editor.zoom_reset(),
            Action::ZoomFit => self.editor.zoom_to_fit(),
            Action::ZoomSelection => self.editor.zoom_to_selection(),
            Action::OpenMenu(menu) => {
                self.editor.end_editing();
                self.menu = if self.menu == Some(menu) {
                    None
                } else {
                    Some(menu)
                };
            }
            Action::ToggleDark => self.editor.toggle_dark(),
            Action::ToggleGrid => self.editor.show_grid = !self.editor.show_grid,
            Action::Page(index) => self.editor.switch_page(index),
            Action::AddPage => self.editor.add_page(),
            Action::DeletePage => self.editor.delete_page(),
            Action::OpacitySlider => {}
            Action::New => {
                self.editor.load(Document::default());
                self.path = None;
            }
            Action::Open => {
                if self.headless {
                    return;
                }
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("rsdraw drawing", &["rsdraw", "json"])
                    .pick_file()
                {
                    self.open_path(path);
                }
            }
            Action::Save | Action::SaveAs => {
                self.editor.end_editing();
                let known = if action == Action::Save {
                    self.path.clone()
                } else {
                    None
                };
                let path = known.or_else(|| {
                    if self.headless {
                        return None;
                    }
                    rfd::FileDialog::new()
                        .add_filter("rsdraw drawing", &["rsdraw"])
                        .set_file_name("Untitled.rsdraw")
                        .save_file()
                });
                if let Some(path) = path {
                    self.save_to(path);
                }
            }
            Action::ExportPng => {
                self.editor.end_editing();
                let Some(image) = self.editor.export_image(2.0) else {
                    self.notice = Some("There is nothing to export.".into());
                    return;
                };
                if self.headless {
                    return;
                }
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("PNG image", &["png"])
                    .set_file_name("drawing.png")
                    .save_file()
                    && let Err(error) = image.save(&path)
                {
                    self.notice = Some(format!("Could not export {}: {error}", path.display()));
                }
            }
        }
    }

    // --- Input ---

    pub(crate) fn pointer_down(
        &mut self,
        at: Point,
        button: PointerButton,
        mods: Modifiers,
        clicks: u8,
    ) {
        self.pointer = at;
        let layout = self.layout();
        if layout.popup.is_some() && layout.item_at(at).is_none() {
            // A press outside an open menu closes it and does nothing else.
            self.menu = None;
            return;
        }
        if button == PointerButton::Primary
            && let Some(item) = layout.item_at(at)
        {
            if item.enabled {
                self.pressed = Some(item.action);
                if item.action == Action::OpacitySlider {
                    self.set_opacity_from_pointer(item.rect);
                }
            }
            return;
        }
        if layout.covers(at) {
            return;
        }
        self.canvas_drag = true;
        self.editor.pointer_down(at, button, mods, clicks);
    }

    /// Move the pointer and report whether the canvas or interface needs repainting.
    pub(crate) fn pointer_move(&mut self, at: Point, mods: Modifiers) -> bool {
        let previous = std::mem::replace(&mut self.pointer, at);
        if self.canvas_drag {
            let marked = self.editor.erasing.len();
            self.editor.pointer_move(at, mods);
            return !self.editor.is_erasing()
                || self.editor.erasing.len() != marked
                || (at != previous && self.layout().hover_changed(previous, at));
        }
        let layout = self.layout();
        if self.pressed == Some(Action::OpacitySlider) {
            if let Some(item) = layout
                .items
                .iter()
                .find(|item| item.action == Action::OpacitySlider)
            {
                self.set_opacity_from_pointer(item.rect);
            }
            return true;
        }
        let old_hover = self.editor.hover;
        if self.pressed.is_some() || layout.covers(at) {
            self.editor.hover = None;
        } else {
            self.editor.pointer_move(at, mods);
        }
        old_hover != self.editor.hover || layout.hover_changed(previous, at)
    }

    pub(crate) fn pointer_up(&mut self, at: Point, button: PointerButton, mods: Modifiers) {
        self.pointer = at;
        if self.canvas_drag {
            self.canvas_drag = false;
            self.editor.pointer_up(at, button, mods);
            return;
        }
        if let Some(action) = self.pressed.take() {
            let layout = self.layout();
            if layout
                .item_at(at)
                .is_some_and(|item| item.action == action && item.enabled)
            {
                self.perform(action);
            }
        }
    }

    pub(crate) fn pointer_left(&mut self) {
        self.pointer = Point::new(-1.0, -1.0);
        self.editor.hover = None;
    }

    pub(crate) fn wheel(&mut self, at: Point, delta: Vec2, mods: Modifiers) {
        if !self.layout().covers(at) {
            self.editor.wheel(at, delta, mods);
        }
    }

    pub(crate) fn pinch(&mut self, at: Point, factor: f64) {
        self.editor.pinch(at, factor);
    }

    /// A key went down. Returns true when it was used.
    pub(crate) fn key_down(&mut self, key: Key, mods: Modifiers) -> bool {
        if self.menu.is_some() && key == Key::Escape {
            self.menu = None;
            return true;
        }
        if mods.command {
            let action = match key {
                Key::Char('c') => Some(Action::Copy),
                Key::Char('x') => Some(Action::Cut),
                Key::Char('v') => Some(Action::Paste),
                Key::Char('s') if mods.shift => Some(Action::SaveAs),
                Key::Char('s') => Some(Action::Save),
                Key::Char('o') => Some(Action::Open),
                Key::Char('n') => Some(Action::New),
                Key::Char('e') if mods.shift => Some(Action::ExportPng),
                _ => None,
            };
            if let Some(action) = action {
                self.perform(action);
                return true;
            }
        }
        let before = self.editor.tool;
        let used = self.editor.key_down(key, mods);
        if let (Tool::Geo(kind), true) = (self.editor.tool, self.editor.tool != before) {
            self.last_geo = kind;
        }
        used
    }

    pub(crate) fn key_up(&mut self, key: Key, mods: Modifiers) {
        self.editor.key_up(key, mods);
    }

    /// The pointer shape to show.
    pub(crate) fn cursor(&mut self) -> Cursor {
        if !self.canvas_drag && self.layout().covers(self.pointer) {
            return Cursor::Default;
        }
        self.editor.cursor()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers {
        shift: false,
        alt: false,
        command: false,
    };

    fn click(app: &mut App, at: (f64, f64)) {
        let at = Point::from(at);
        app.pointer_move(at, NONE);
        app.pointer_down(at, PointerButton::Primary, NONE, 1);
        app.pointer_up(at, PointerButton::Primary, NONE);
    }

    fn drag(app: &mut App, from: (f64, f64), to: (f64, f64)) {
        let (from, to) = (Point::from(from), Point::from(to));
        app.pointer_move(from, NONE);
        app.pointer_down(from, PointerButton::Primary, NONE, 1);
        for step in 1..=8 {
            app.pointer_move(from.lerp(to, f64::from(step) / 8.0), NONE);
        }
        app.pointer_up(to, PointerButton::Primary, NONE);
    }

    fn center_of(app: &App, action: Action) -> (f64, f64) {
        let layout = app.layout();
        let item = layout
            .popup_items
            .iter()
            .chain(&layout.items)
            .find(|item| item.action == action)
            .unwrap_or_else(|| panic!("no item runs {action:?}"));
        (item.rect.center().x, item.rect.center().y)
    }

    fn save_proof(app: &mut App, name: &str) {
        if let Ok(dir) = std::env::var("RSDRAW_PROOF_DIR") {
            crate::render(app, 2.0)
                .save(format!("{dir}/{name}.png"))
                .expect("the proof image is written");
        }
    }

    #[test]
    fn the_toolbar_picks_a_tool_and_the_canvas_uses_it() {
        let mut app = App::new(true);
        let at = center_of(&app, Action::Tool(Tool::Geo(GeoKind::Rectangle)));
        click(&mut app, at);
        assert_eq!(app.editor.tool, Tool::Geo(GeoKind::Rectangle));
        drag(&mut app, (300.0, 200.0), (500.0, 320.0));
        assert_eq!(app.editor.current_page().shapes.len(), 1);
        assert_eq!(app.editor.tool, Tool::Select);
    }

    #[test]
    fn idle_motion_repaints_when_the_hover_target_changes() {
        let mut app = App::new(true);
        let canvas = Point::new(300.0, 300.0);
        assert!(!app.pointer_move(canvas, NONE));
        let button = Point::from(center_of(&app, Action::OpenMenu(Menu::Main)));
        assert!(app.pointer_move(button, NONE));
        assert!(!app.pointer_move(button + Vec2::new(1.0, 0.0), NONE));
        assert!(app.pointer_move(canvas, NONE));

        app.perform(Action::Tool(Tool::Geo(GeoKind::Rectangle)));
        drag(&mut app, (100.0, 100.0), (200.0, 200.0));
        click(&mut app, (300.0, 300.0));
        assert!(app.pointer_move(Point::new(100.0, 150.0), NONE));
        assert!(!app.pointer_move(Point::new(100.0, 152.0), NONE));
        assert!(app.pointer_move(canvas, NONE));
    }

    #[test]
    fn eraser_drag_repaints_new_marks_and_toolbar_hover() {
        let mut app = App::new(true);
        for x in [300.0, 520.0] {
            app.perform(Action::Tool(Tool::Geo(GeoKind::Rectangle)));
            drag(&mut app, (x, 180.0), (x + 45.0, 240.0));
        }
        app.perform(Action::Tool(Tool::Eraser));
        let start = Point::new(150.0, 210.0);
        app.pointer_down(start, PointerButton::Primary, NONE, 1);
        let mut repaints = 0;
        for i in 1..=90 {
            let at = start + Vec2::new(f64::from(i) * 6.0, 0.0);
            let marked = app.editor.erasing.len();
            let repaint = app.pointer_move(at, NONE);
            assert_eq!(repaint, app.editor.erasing.len() != marked);
            repaints += usize::from(repaint);
            assert_eq!(app.editor.pointer, at);
        }
        assert_eq!(app.editor.erasing.len(), 2);
        assert_eq!(repaints, 2);

        let menu = Point::from(center_of(&app, Action::OpenMenu(Menu::Main)));
        assert!(app.pointer_move(menu, NONE));
        assert!(!app.pointer_move(menu + Vec2::new(1.0, 0.0), NONE));
        assert!(app.pointer_move(start, NONE));
        app.pointer_up(start, PointerButton::Primary, NONE);
        assert!(app.editor.current_page().shapes.is_empty());
    }

    #[test]
    fn panning_with_the_eraser_tool_repaints() {
        let mut app = App::new(true);
        app.perform(Action::Tool(Tool::Eraser));
        let start = Point::new(250.0, 200.0);
        let end = start + Vec2::new(50.0, 20.0);
        for button in [PointerButton::Middle, PointerButton::Primary] {
            if button == PointerButton::Primary {
                app.key_down(Key::Space, NONE);
            }
            let camera = app.editor.camera();
            app.pointer_down(start, button, NONE, 1);
            assert!(app.pointer_move(end, NONE));
            assert_ne!(app.editor.camera().origin, camera.origin);
            app.pointer_up(end, button, NONE);
        }
    }

    #[test]
    fn a_press_on_a_panel_does_not_reach_the_canvas() {
        let mut app = App::new(true);
        app.perform(Action::Tool(Tool::Draw));
        // The gap between two toolbar buttons is panel, not canvas.
        drag(&mut app, (640.0, 770.0), (660.0, 772.0));
        assert!(app.editor.current_page().shapes.is_empty());
    }

    #[test]
    fn the_style_panel_changes_the_selected_shape() {
        let mut app = App::new(true);
        app.perform(Action::Tool(Tool::Geo(GeoKind::Ellipse)));
        drag(&mut app, (300.0, 200.0), (500.0, 320.0));
        let red = center_of(&app, Action::Style(StyleChange::Color(ColorName::Red)));
        click(&mut app, red);
        let fill = center_of(&app, Action::Style(StyleChange::Fill(FillStyle::Semi)));
        click(&mut app, fill);
        let shape = &app.editor.current_page().shapes[0];
        assert_eq!(shape.style.color, ColorName::Red);
        assert_eq!(shape.style.fill, FillStyle::Semi);
    }

    #[test]
    fn a_menu_opens_runs_a_row_and_closes() {
        let mut app = App::new(true);
        let menu = center_of(&app, Action::OpenMenu(Menu::Main));
        click(&mut app, menu);
        assert_eq!(app.menu, Some(Menu::Main));
        let dark = center_of(&app, Action::ToggleDark);
        click(&mut app, dark);
        assert!(app.editor.theme.dark);
        assert_eq!(app.menu, None);
        click(&mut app, menu);
        click(&mut app, (700.0, 400.0));
        assert_eq!(app.menu, None);
        assert!(app.editor.current_page().shapes.is_empty());
    }

    #[test]
    fn copy_and_paste_use_the_local_clipboard_without_a_window() {
        let mut app = App::new(true);
        app.perform(Action::Tool(Tool::Geo(GeoKind::Diamond)));
        drag(&mut app, (300.0, 200.0), (500.0, 320.0));
        let command = Modifiers {
            command: true,
            ..NONE
        };
        assert!(app.key_down(Key::Char('c'), command));
        assert!(app.key_down(Key::Char('v'), command));
        assert_eq!(app.editor.current_page().shapes.len(), 2);
    }

    fn write(app: &mut App, text: &str) {
        for c in text.chars() {
            app.key_down(if c == ' ' { Key::Space } else { Key::Char(c) }, NONE);
        }
        app.key_down(Key::Escape, NONE);
    }

    fn styled(app: &mut App, tool: Tool, changes: &[StyleChange]) {
        app.perform(Action::Tool(tool));
        for change in changes {
            app.perform(Action::Style(*change));
        }
    }

    /// Draws the scene of the README screenshot and writes it to `RSDRAW_PROOF_DIR`.
    #[test]
    fn the_showcase_renders() {
        use StyleChange as S;
        let mut app = App::new(true);

        styled(
            &mut app,
            Tool::Text,
            &[S::Size(SizeStyle::Xl), S::Color(ColorName::Black)],
        );
        click(&mut app, (150.0, 120.0));
        write(&mut app, "rsdraw");
        styled(
            &mut app,
            Tool::Draw,
            &[S::Color(ColorName::Red), S::Size(SizeStyle::M)],
        );
        let wave = |x: f64| Point::new(150.0 + x, 162.0 + (x / 14.0).sin() * 5.0);
        app.pointer_down(wave(0.0), PointerButton::Primary, NONE, 1);
        for step in 1..=60 {
            app.pointer_move(wave(f64::from(step) * 3.0), NONE);
        }
        app.pointer_up(wave(180.0), PointerButton::Primary, NONE);

        let boxes = [
            (
                GeoKind::Rectangle,
                ColorName::Blue,
                FillStyle::Semi,
                140.0,
                "Sketch",
            ),
            (
                GeoKind::Diamond,
                ColorName::Violet,
                FillStyle::Semi,
                430.0,
                "Good?",
            ),
            (
                GeoKind::Cloud,
                ColorName::Orange,
                FillStyle::Pattern,
                730.0,
                "Share",
            ),
        ];
        for (kind, color, fill, x, text) in boxes {
            styled(&mut app, Tool::Geo(kind), &[S::Color(color), S::Fill(fill)]);
            let (top, bottom) = if kind == GeoKind::Diamond {
                (232.0, 368.0)
            } else {
                (250.0, 350.0)
            };
            drag(&mut app, (x, top), (x + 190.0, bottom));
            app.key_down(Key::Enter, NONE);
            write(&mut app, text);
        }
        styled(&mut app, Tool::Arrow, &[S::Color(ColorName::Black)]);
        drag(&mut app, (340.0, 300.0), (422.0, 300.0));
        app.perform(Action::Tool(Tool::Arrow));
        drag(&mut app, (630.0, 300.0), (722.0, 300.0));
        styled(
            &mut app,
            Tool::Arrow,
            &[S::Dash(DashStyle::Dashed), S::Color(ColorName::Grey)],
        );
        drag(&mut app, (525.0, 378.0), (235.0, 362.0));
        // Bend the arrow by its middle handle, then label it.
        drag(&mut app, (380.0, 370.0), (380.0, 440.0));
        app.key_down(Key::Enter, NONE);
        write(&mut app, "not yet");

        styled(
            &mut app,
            Tool::Highlight,
            &[
                S::Color(ColorName::Yellow),
                S::Dash(DashStyle::Draw),
                S::Size(SizeStyle::L),
            ],
        );
        drag(&mut app, (156.0, 560.0), (372.0, 558.0));
        styled(
            &mut app,
            Tool::Text,
            &[
                S::Color(ColorName::Black),
                S::Size(SizeStyle::M),
                S::Font(FontStyle::Sans),
            ],
        );
        click(&mut app, (150.0, 558.0));
        write(&mut app, "An infinite canvas");
        styled(
            &mut app,
            Tool::Text,
            &[S::Font(FontStyle::Serif), S::Size(SizeStyle::S)],
        );
        click(&mut app, (150.0, 606.0));
        write(&mut app, "in Rust, on the Linebender stack");

        styled(
            &mut app,
            Tool::Geo(GeoKind::Star),
            &[
                S::Color(ColorName::Yellow),
                S::Fill(FillStyle::Fill),
                S::Font(FontStyle::Draw),
            ],
        );
        drag(&mut app, (560.0, 480.0), (670.0, 585.0));
        styled(
            &mut app,
            Tool::Geo(GeoKind::Ellipse),
            &[
                S::Color(ColorName::Green),
                S::Fill(FillStyle::None),
                S::Dash(DashStyle::Dotted),
            ],
        );
        drag(&mut app, (700.0, 500.0), (810.0, 590.0));

        styled(
            &mut app,
            Tool::Note,
            &[
                S::Color(ColorName::LightBlue),
                S::Dash(DashStyle::Draw),
                S::Size(SizeStyle::M),
            ],
        );
        click(&mut app, (980.0, 520.0));
        write(&mut app, "Notes, arrows, text and 20 shapes");
        // Turn the note a little from the zone outside its corner.
        drag(&mut app, (1090.0, 630.0), (1076.0, 646.0));

        click(&mut app, (600.0, 700.0));
        click(&mut app, (140.0, 300.0));
        app.pointer_move(Point::new(600.0, 660.0), NONE);
        assert_eq!(app.editor.selection.len(), 1);
        save_proof(&mut app, "showcase");
    }

    /// Writes proof images of the whole interface to `RSDRAW_PROOF_DIR`.
    #[test]
    fn the_interface_renders() {
        let mut app = App::new(true);
        let kinds = [
            GeoKind::Rectangle,
            GeoKind::Ellipse,
            GeoKind::Cloud,
            GeoKind::Star,
        ];
        for (index, kind) in kinds.into_iter().enumerate() {
            app.perform(Action::Tool(Tool::Geo(kind)));
            app.perform(Action::Style(StyleChange::Color(
                ColorName::ALL[index * 3 + 1],
            )));
            app.perform(Action::Style(StyleChange::Fill(FillStyle::ALL[index + 1])));
            let x = 220.0 + index as f64 * 190.0;
            drag(&mut app, (x, 160.0), (x + 150.0, 290.0));
        }
        app.perform(Action::Tool(Tool::Arrow));
        app.perform(Action::Style(StyleChange::Color(ColorName::Black)));
        drag(&mut app, (300.0, 330.0), (480.0, 480.0));
        app.perform(Action::Tool(Tool::Note));
        click(&mut app, (640.0, 480.0));
        for c in "Ship it".chars() {
            app.key_down(if c == ' ' { Key::Space } else { Key::Char(c) }, NONE);
        }
        app.key_down(Key::Escape, NONE);
        save_proof(&mut app, "ui-select-note");

        app.perform(Action::Tool(Tool::Geo(GeoKind::Hexagon)));
        app.perform(Action::OpenMenu(Menu::MoreTools));
        app.pointer_move(Point::new(700.0, 600.0), NONE);
        save_proof(&mut app, "ui-geo-more");

        app.perform(Action::Tool(Tool::Arrow));
        app.perform(Action::OpenMenu(Menu::Main));
        save_proof(&mut app, "ui-arrow-menu");

        app.perform(Action::ToggleDark);
        app.perform(Action::ToggleGrid);
        app.perform(Action::Tool(Tool::Select));
        click(&mut app, (290.0, 165.0));
        app.perform(Action::OpenMenu(Menu::Zoom));
        save_proof(&mut app, "ui-dark-zoom");
    }
}
