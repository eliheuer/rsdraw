// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Masonry widget that hosts the application, and its Xilem view.
//!
//! The widget translates Masonry events into application input and paints the
//! application. All behavior lives in [`App`] and in the engine.

use std::path::PathBuf;

use masonry::accesskit::{Node, Role};
use masonry::core::keyboard::{Key as MasonryKey, KeyState, NamedKey};
use masonry::core::{
    AccessCtx, ChildrenIds, CursorIcon, EventCtx, Ime, LayoutCtx, MeasureCtx, PaintCtx,
    PointerButton as MasonryButton, PointerButtonEvent, PointerEvent, PointerGesture,
    PointerGestureEvent, PointerScrollEvent, PointerUpdate, PropertiesMut, PropertiesRef, QueryCtx,
    RegisterCtx, ScrollDelta, TextEvent, UpdateCtx, Widget,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Axis, Point, Size, Vec2};
use masonry::layout::{LenReq, Length};
use rsdraw_core::editor::{Cursor, Key, Modifiers, PointerButton};
use xilem::core::{MessageCtx, MessageResult, Mut, View, ViewMarker};
use xilem::{Pod, ViewCtx};

use crate::app::App;

/// What the widget reports to the view.
#[derive(Debug)]
pub(crate) enum CanvasEvent {
    /// The window title changed.
    Title(String),
}

pub(crate) struct CanvasWidget {
    app: App,
    title: String,
    cursor: Cursor,
    animating: bool,
}

fn modifiers(state: masonry::core::Modifiers) -> Modifiers {
    Modifiers {
        shift: state.shift(),
        alt: state.alt(),
        command: if cfg!(target_os = "macos") {
            state.meta()
        } else {
            state.ctrl()
        },
    }
}

fn button(button: Option<MasonryButton>) -> PointerButton {
    match button {
        Some(MasonryButton::Secondary) => PointerButton::Secondary,
        Some(MasonryButton::Auxiliary) => PointerButton::Middle,
        _ => PointerButton::Primary,
    }
}

fn key(key: &MasonryKey) -> Option<Key> {
    Some(match key {
        MasonryKey::Character(text) if text == " " => Key::Space,
        MasonryKey::Character(text) => Key::Char(text.chars().next()?),
        MasonryKey::Named(named) => match named {
            NamedKey::Escape => Key::Escape,
            NamedKey::Enter => Key::Enter,
            NamedKey::Backspace => Key::Backspace,
            NamedKey::Delete => Key::Delete,
            NamedKey::Tab => Key::Tab,
            NamedKey::ArrowLeft => Key::Left,
            NamedKey::ArrowRight => Key::Right,
            NamedKey::ArrowUp => Key::Up,
            NamedKey::ArrowDown => Key::Down,
            NamedKey::Home => Key::Home,
            NamedKey::End => Key::End,
            _ => return None,
        },
    })
}

impl CanvasWidget {
    fn new(path: Option<PathBuf>) -> Self {
        let mut app = App::new(false);
        if let Some(path) = path {
            app.open_path(path);
        }
        let title = app.title();
        Self {
            app,
            title,
            cursor: Cursor::Default,
            animating: false,
        }
    }

    /// Bring the window up to date after input.
    fn after_input(&mut self, ctx: &mut EventCtx<'_>, repaint: bool) {
        let cursor = self.app.cursor();
        if cursor != self.cursor {
            self.cursor = cursor;
            ctx.request_cursor_icon_change();
        }
        if !repaint {
            return;
        }
        ctx.request_paint_only();
        let title = self.app.title();
        if title != self.title {
            self.title.clone_from(&title);
            ctx.submit_action::<CanvasEvent>(CanvasEvent::Title(title));
        }
        if !self.animating && self.app.editor.tick(0.0) {
            self.animating = true;
            ctx.request_anim_frame();
        }
    }
}

impl Widget for CanvasWidget {
    type Action = CanvasEvent;

    fn accepts_focus(&self) -> bool {
        true
    }

    fn accepts_text_input(&self) -> bool {
        true
    }

    fn register_children(&mut self, _ctx: &mut RegisterCtx<'_>) {}

    fn measure(
        &mut self,
        _ctx: &mut MeasureCtx<'_>,
        _props: &PropertiesRef<'_>,
        _axis: Axis,
        len_req: LenReq,
        _cross_length: Option<Length>,
    ) -> Length {
        match len_req {
            LenReq::FitContent(space) => space,
            _ => Length::px(400.0),
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx<'_>, _props: &PropertiesRef<'_>, size: Size) {
        self.app.resize(size);
        ctx.set_clip_path(size.to_rect());
    }

    fn paint(
        &mut self,
        _ctx: &mut PaintCtx<'_>,
        _props: &PropertiesRef<'_>,
        painter: &mut Painter<'_>,
    ) {
        self.app.paint(painter);
    }

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _props: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        let mut repaint = true;
        match event {
            PointerEvent::Down(PointerButtonEvent {
                button: pressed,
                state,
                ..
            }) => {
                ctx.request_focus();
                ctx.capture_pointer();
                let at = ctx.local_position(state.position);
                self.app.pointer_down(
                    at,
                    button(*pressed),
                    modifiers(state.modifiers),
                    state.count,
                );
            }
            PointerEvent::Move(PointerUpdate { current, .. }) => {
                let at = ctx.local_position(current.position);
                repaint = self.app.pointer_move(at, modifiers(current.modifiers));
            }
            PointerEvent::Up(PointerButtonEvent {
                button: released,
                state,
                ..
            }) => {
                let at = ctx.local_position(state.position);
                self.app
                    .pointer_up(at, button(*released), modifiers(state.modifiers));
            }
            PointerEvent::Cancel(_) => {
                self.app.editor.cancel_interaction();
            }
            PointerEvent::Leave(_) => self.app.pointer_left(),
            PointerEvent::Scroll(PointerScrollEvent { delta, state, .. }) => {
                let at = ctx.local_position(state.position);
                let delta = match delta {
                    ScrollDelta::PixelDelta(p) => Vec2::new(p.x, p.y) / ctx.scale_factor(),
                    ScrollDelta::LineDelta(x, y) => Vec2::new(f64::from(*x), f64::from(*y)) * 40.0,
                    _ => Vec2::ZERO,
                };
                self.app.wheel(at, delta, modifiers(state.modifiers));
            }
            PointerEvent::Gesture(PointerGestureEvent {
                gesture: PointerGesture::Pinch(delta),
                state,
                ..
            }) => {
                let at = ctx.local_position(state.position);
                self.app.pinch(at, 1.0 + f64::from(*delta));
            }
            _ => return,
        }
        self.after_input(ctx, repaint);
    }

    fn on_text_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _props: &mut PropertiesMut<'_>,
        event: &TextEvent,
    ) {
        match event {
            TextEvent::Keyboard(event) => {
                let Some(key) = key(&event.key) else {
                    return;
                };
                let mods = modifiers(event.modifiers);
                if event.state == KeyState::Down {
                    if self.app.key_down(key, mods) {
                        ctx.set_handled();
                    }
                } else {
                    self.app.key_up(key, mods);
                }
            }
            TextEvent::Ime(Ime::Commit(text)) => {
                for c in text.chars() {
                    let key = if c == ' ' { Key::Space } else { Key::Char(c) };
                    self.app.key_down(key, Modifiers::default());
                }
            }
            _ => return,
        }
        self.after_input(ctx, true);
    }

    fn on_anim_frame(
        &mut self,
        ctx: &mut UpdateCtx<'_>,
        _props: &mut PropertiesMut<'_>,
        interval: u64,
    ) {
        let editor = &mut self.app.editor;
        let had_laser = !editor.laser.is_empty();
        let caret_was_visible = editor
            .editing
            .as_ref()
            .is_some_and(|edit| edit.caret_visible());
        self.animating = editor.tick(interval as f64 / 1e9);
        if had_laser
            || editor
                .editing
                .as_ref()
                .is_some_and(|edit| edit.caret_visible())
                != caret_was_visible
        {
            ctx.request_paint_only();
        }
        if self.animating {
            ctx.request_anim_frame();
        }
    }

    fn get_cursor(&self, _ctx: &QueryCtx<'_>, _pos: Point) -> CursorIcon {
        match self.cursor {
            Cursor::Default => CursorIcon::Default,
            Cursor::Cross => CursorIcon::Crosshair,
            Cursor::Grab => CursorIcon::Grab,
            Cursor::Grabbing => CursorIcon::Grabbing,
            Cursor::Text => CursorIcon::Text,
            Cursor::Move => CursorIcon::Move,
            Cursor::ResizeEw => CursorIcon::EwResize,
            Cursor::ResizeNs => CursorIcon::NsResize,
            Cursor::ResizeNwse => CursorIcon::NwseResize,
            Cursor::ResizeNesw => CursorIcon::NeswResize,
            Cursor::Rotate => CursorIcon::Alias,
        }
    }

    fn accessibility_role(&self) -> Role {
        Role::Canvas
    }

    fn accessibility(
        &mut self,
        _ctx: &mut AccessCtx<'_>,
        _props: &PropertiesRef<'_>,
        node: &mut Node,
    ) {
        node.set_description("Drawing canvas".to_owned());
    }

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::new()
    }
}

/// The state of the Xilem application: what the window needs to know.
pub(crate) struct WindowState {
    pub(crate) title: String,
    pub(crate) running: bool,
}

/// The view of the canvas widget.
pub(crate) struct CanvasView {
    path: Option<PathBuf>,
}

pub(crate) fn canvas(path: Option<PathBuf>) -> CanvasView {
    CanvasView { path }
}

impl ViewMarker for CanvasView {}
impl View<WindowState, (), ViewCtx> for CanvasView {
    type Element = Pod<CanvasWidget>;
    type ViewState = ();

    fn build(&self, ctx: &mut ViewCtx, _: &mut WindowState) -> (Self::Element, Self::ViewState) {
        let widget = CanvasWidget::new(self.path.clone());
        (ctx.with_action_widget(|ctx| ctx.create_pod(widget)), ())
    }

    fn rebuild(
        &self,
        _: &Self,
        (): &mut Self::ViewState,
        _: &mut ViewCtx,
        _: Mut<'_, Self::Element>,
        _: &mut WindowState,
    ) {
        // The widget owns the document. The view has nothing to push into it.
    }

    fn teardown(&self, (): &mut Self::ViewState, _: &mut ViewCtx, _: Mut<'_, Self::Element>) {}

    fn message(
        &self,
        (): &mut Self::ViewState,
        message: &mut MessageCtx,
        _: Mut<'_, Self::Element>,
        state: &mut WindowState,
    ) -> MessageResult<()> {
        match message.take_message::<CanvasEvent>() {
            Some(event) => {
                let CanvasEvent::Title(title) = *event;
                state.title = title;
                MessageResult::Action(())
            }
            None => MessageResult::Stale,
        }
    }
}
