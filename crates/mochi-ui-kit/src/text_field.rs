//! TextField and TextArea: what QML's `TextInput` and `TextEdit` did.
//!
//! One entity, [`TextField`], single-line from [`TextField::new`] and
//! multi-line, wrapping, from [`TextField::area`] ([`TextArea`] is the same
//! type). It has a cursor, a selection by mouse and keyboard, the clipboard
//! (and the primary selection: a middle click pastes it), and input methods
//! through gpui's [`EntityInputHandler`], after `vendor/gpui/examples/input.rs`.
//!
//! It draws only the text, the selection and the cursor, like `TextInput`:
//! the owner draws the box around it. The owner listens for [`TextEvent`]s
//! with `cx.subscribe`, and reads [`TextField::text`].
//!
//! Keys work once [`init`] has bound them, once per app.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    GlobalElementId, Hsla, InteractiveElement, IntoElement, KeyBinding, LayoutId, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    Render, SharedString, Style, Styled, TextRun, UTF16Selection, UnderlineStyle, Window,
    WrappedLine, actions, div, fill, point, px, relative, size,
};

use crate::small::look::{LINE_HEIGHT, Look};

actions!(
    mochi_text,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteWordRight,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        SelectAll,
        Home,
        End,
        SelectHome,
        SelectEnd,
        Paste,
        Cut,
        Copy,
        Enter,
        Submit,
        Escape,
        InsertTab,
    ]
);

/// The key context every text field sets.
pub const CONTEXT: &str = "MochiText";

/// Binds the text keys. Call once when the app starts.
pub fn init(cx: &mut App) {
    let context = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("shift-backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("ctrl-backspace", DeleteWordLeft, context),
        KeyBinding::new("ctrl-delete", DeleteWordRight, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("up", Up, context),
        KeyBinding::new("down", Down, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("shift-up", SelectUp, context),
        KeyBinding::new("shift-down", SelectDown, context),
        KeyBinding::new("ctrl-left", WordLeft, context),
        KeyBinding::new("ctrl-right", WordRight, context),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, context),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, context),
        KeyBinding::new("ctrl-a", SelectAll, context),
        KeyBinding::new("home", Home, context),
        KeyBinding::new("end", End, context),
        KeyBinding::new("shift-home", SelectHome, context),
        KeyBinding::new("shift-end", SelectEnd, context),
        KeyBinding::new("ctrl-v", Paste, context),
        KeyBinding::new("shift-insert", Paste, context),
        KeyBinding::new("ctrl-c", Copy, context),
        KeyBinding::new("ctrl-insert", Copy, context),
        KeyBinding::new("ctrl-x", Cut, context),
        KeyBinding::new("enter", Enter, context),
        // Shift and Alt with Enter act as Enter; the owner reads which with
        // `TextField::submit_modifiers`, as QML's `Keys.onReturnPressed`
        // read `event.modifiers`.
        KeyBinding::new("shift-enter", Enter, context),
        KeyBinding::new("alt-enter", Enter, context),
        KeyBinding::new("ctrl-enter", Submit, context),
        KeyBinding::new("ctrl-shift-enter", Submit, context),
        KeyBinding::new("escape", Escape, context),
        KeyBinding::new("tab", InsertTab, context),
    ]);
}

/// What a text field tells its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextEvent {
    /// The text changed, by typing or by [`TextField::set_text`].
    Changed,
    /// Enter in a field, Ctrl+Enter in an area. The keys held with it are
    /// in [`TextField::submit_modifiers`].
    Submit,
    /// Escape.
    Escape,
    /// Up in a single-line field, for the owner's list (`Keys.onUpPressed`).
    Up,
    /// Down in a single-line field.
    Down,
}

/// Where a single line sits in a field wider than it: QML's
/// `horizontalAlignment`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

impl TextAlign {
    /// How much of the room left over goes before the text.
    fn share(self) -> f32 {
        match self {
            Self::Left => 0.,
            Self::Center => 0.5,
            Self::Right => 1.,
        }
    }
}

/// The text, the selection and how it was last drawn.
pub struct TextField {
    focus: FocusHandle,
    content: String,
    placeholder: SharedString,
    multiline: bool,
    masked: bool,
    text_size: Option<f32>,
    color: Option<Hsla>,
    font_family: Option<SharedString>,
    align: TextAlign,
    placeholder_size: Option<f32>,
    placeholder_hides_on_focus: bool,
    read_only: bool,
    disabled: bool,
    submit_modifiers: Modifiers,
    selects_on_click: bool,
    selected: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    selecting: bool,
    /// The x the cursor keeps while moving up and down through short lines.
    goal_x: Option<Pixels>,
    scroll_x: Pixels,
    shaped: Option<Shaped>,
    bounds: Option<Bounds<Pixels>>,
}

/// A multi-line [`TextField`], from [`TextField::area`].
pub type TextArea = TextField;

impl EventEmitter<TextEvent> for TextField {}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl std::fmt::Debug for TextField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextField")
            .field("multiline", &self.multiline)
            .field("masked", &self.masked)
            .field("read_only", &self.read_only)
            .field("disabled", &self.disabled)
            .field("len", &self.content.len())
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl TextField {
    /// A single-line field, like `TextInput`.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            content: String::new(),
            placeholder: SharedString::default(),
            multiline: false,
            masked: false,
            text_size: None,
            color: None,
            font_family: None,
            align: TextAlign::Left,
            placeholder_size: None,
            placeholder_hides_on_focus: false,
            read_only: false,
            disabled: false,
            submit_modifiers: Modifiers::default(),
            selects_on_click: false,
            selected: 0..0,
            reversed: false,
            marked: None,
            selecting: false,
            goal_x: None,
            scroll_x: Pixels::ZERO,
            shaped: None,
            bounds: None,
        }
    }

    /// A multi-line area that wraps and grows with its text, like
    /// `TextEdit`.
    pub fn area(cx: &mut Context<Self>) -> Self {
        Self {
            multiline: true,
            ..Self::new(cx)
        }
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    /// Replaces the text and puts the cursor at its end. Says
    /// [`TextEvent::Changed`] when it differs, as `TextInput.text = ...`
    /// fires `onTextChanged`.
    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        let mut text = text.into();
        if !self.multiline {
            text = text.replace('\n', " ");
        }
        if text == self.content {
            return;
        }
        self.content = text;
        self.selected = self.content.len()..self.content.len();
        self.reversed = false;
        self.marked = None;
        self.goal_x = None;
        cx.emit(TextEvent::Changed);
        cx.notify();
    }

    /// The click that gives it the keyboard selects everything in it, for
    /// values one replaces, like a number.
    pub fn set_selects_on_click(&mut self, on: bool) {
        self.selects_on_click = on;
    }

    /// The grey text shown while it's empty.
    pub fn set_placeholder(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.placeholder = text.into();
        cx.notify();
    }

    /// Shows a dot for each character, for passwords. Copy and Cut do
    /// nothing while masked.
    pub fn set_masked(&mut self, masked: bool, cx: &mut Context<Self>) {
        self.masked = masked;
        cx.notify();
    }

    /// The text size, `text_body` by default.
    pub fn set_text_size(&mut self, size: f32, cx: &mut Context<Self>) {
        self.text_size = Some(size);
        cx.notify();
    }

    /// The text color, `foreground` by default.
    pub fn set_color(&mut self, color: Hsla, cx: &mut Context<Self>) {
        self.color = Some(color);
        cx.notify();
    }

    /// Where a single line sits when it is narrower than the field, like
    /// `horizontalAlignment`: a number right-aligned beside a slider, or
    /// centered in a stepper. Left by default; areas always start left.
    pub fn set_align(&mut self, align: TextAlign, cx: &mut Context<Self>) {
        self.align = align;
        cx.notify();
    }

    /// The family to draw in, like `font.family`: the theme's by default.
    /// For code and commands, `t.mono_family`.
    pub fn set_font_family(&mut self, family: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.font_family = Some(family.into());
        cx.notify();
    }

    /// The placeholder's text size; the field's own size when not set. QML
    /// views often drew their placeholder as a smaller `Text` of its own.
    pub fn set_placeholder_size(&mut self, size: f32, cx: &mut Context<Self>) {
        self.placeholder_size = Some(size);
        cx.notify();
    }

    /// Hides the placeholder while the field has the keyboard, as a QML
    /// placeholder bound to `!activeFocus` did. Off by default: then it
    /// shows whenever the field is empty.
    pub fn set_placeholder_hides_on_focus(&mut self, hide: bool, cx: &mut Context<Self>) {
        self.placeholder_hides_on_focus = hide;
        cx.notify();
    }

    /// Like `readOnly`: the text can be selected and copied, but typing,
    /// pasting and cutting do nothing, and no cursor shows. Enter in a
    /// single-line field still says [`TextEvent::Submit`]. [`Self::set_text`]
    /// still works.
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        self.read_only = read_only;
        self.marked = None;
        cx.notify();
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Like `enabled: false`: the field takes no clicks, keys or input
    /// method text, and shows no cursor or selection. It draws as before:
    /// the owner dims it, as QML views dimmed their `TextInput`.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.disabled = disabled;
        self.selecting = false;
        self.marked = None;
        cx.notify();
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// The keys held with the Enter that last said [`TextEvent::Submit`]:
    /// Shift+Enter has `shift` set.
    pub fn submit_modifiers(&self) -> Modifiers {
        self.submit_modifiers
    }

    /// Whether typing, pasting and cutting may change the text.
    fn editable(&self) -> bool {
        !self.read_only && !self.disabled
    }

    /// Takes the keyboard, like `forceActiveFocus()`.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// The selection, in bytes of [`TextField::text`].
    pub fn selection(&self) -> Range<usize> {
        self.selected.clone()
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selected = 0..self.content.len();
        self.reversed = false;
        cx.notify();
    }

    fn cursor(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = offset.min(self.content.len());
        self.selected = offset..offset;
        self.reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = offset.min(self.content.len());
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        self.share_selection(cx);
        cx.notify();
    }

    /// Puts a selection in the primary selection, for a middle click
    /// elsewhere to paste, as on any Linux desktop.
    fn share_selection(&self, cx: &mut Context<Self>) {
        if !self.selected.is_empty() && !self.masked {
            cx.write_to_primary(ClipboardItem::new_string(
                self.content[self.selected.clone()].to_owned(),
            ));
        }
    }

    /// Replaces the selection (or `range`) with `text`, cursor after it.
    fn insert(&mut self, range: Option<Range<usize>>, text: &str, cx: &mut Context<Self>) {
        let range = range
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        let text = if self.multiline {
            text.to_owned()
        } else {
            text.replace('\n', " ")
        };
        self.content.replace_range(range.clone(), &text);
        let at = range.start + text.len();
        self.selected = at..at;
        self.reversed = false;
        self.marked = None;
        self.goal_x = None;
        cx.emit(TextEvent::Changed);
        cx.notify();
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        if self.selected.is_empty() {
            self.move_to(previous_char(&self.content, self.cursor()), cx);
        } else {
            self.move_to(self.selected.start, cx);
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        if self.selected.is_empty() {
            self.move_to(next_char(&self.content, self.cursor()), cx);
        } else {
            self.move_to(self.selected.end, cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(previous_char(&self.content, self.cursor()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(next_char(&self.content, self.cursor()), cx);
    }

    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(previous_word(&self.content, self.cursor()), cx);
    }

    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(next_word(&self.content, self.cursor()), cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(previous_word(&self.content, self.cursor()), cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(next_word(&self.content, self.cursor()), cx);
    }

    /// The offset a row up (`rows` = -1) or down from the cursor, keeping
    /// its x; `None` past the first or last row.
    fn vertical(&mut self, rows: f32) -> Option<usize> {
        let shaped = self.shaped.as_ref()?;
        let at = shaped.point_for(self.cursor(), &self.content, self.masked);
        let x = *self.goal_x.get_or_insert(at.x);
        let y = at.y + shaped.line_height * (rows + 0.5);
        if y < Pixels::ZERO || y >= shaped.height() {
            return None;
        }
        Some(shaped.index_for(point(x, y), &self.content, self.masked))
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            cx.emit(TextEvent::Up);
            return;
        }
        let to = self.vertical(-1.).unwrap_or(0);
        let keep = self.goal_x;
        self.move_to(to, cx);
        self.goal_x = keep;
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            cx.emit(TextEvent::Down);
            return;
        }
        let to = self.vertical(1.).unwrap_or(self.content.len());
        let keep = self.goal_x;
        self.move_to(to, cx);
        self.goal_x = keep;
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        let to = if self.multiline {
            self.vertical(-1.).unwrap_or(0)
        } else {
            0
        };
        let keep = self.goal_x;
        self.select_to(to, cx);
        self.goal_x = keep;
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        let to = if self.multiline {
            self.vertical(1.).unwrap_or(self.content.len())
        } else {
            self.content.len()
        };
        let keep = self.goal_x;
        self.select_to(to, cx);
        self.goal_x = keep;
    }

    fn select_all_action(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all(cx);
        self.share_selection(cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(line_start(&self.content, self.cursor()), cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(line_end(&self.content, self.cursor()), cx);
    }

    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(line_start(&self.content, self.cursor()), cx);
    }

    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(line_end(&self.content, self.cursor()), cx);
    }

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        if self.selected.is_empty() {
            let from = previous_char(&self.content, self.cursor());
            if from == self.cursor() {
                return;
            }
            self.select_to(from, cx);
        }
        self.insert(None, "", cx);
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        if self.selected.is_empty() {
            let to = next_char(&self.content, self.cursor());
            if to == self.cursor() {
                return;
            }
            self.select_to(to, cx);
        }
        self.insert(None, "", cx);
    }

    fn delete_word_left(&mut self, _: &DeleteWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        if self.selected.is_empty() {
            let from = previous_word(&self.content, self.cursor());
            self.select_to(from, cx);
        }
        self.insert(None, "", cx);
    }

    fn delete_word_right(&mut self, _: &DeleteWordRight, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        if self.selected.is_empty() {
            let to = next_word(&self.content, self.cursor());
            self.select_to(to, cx);
        }
        self.insert(None, "", cx);
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.insert(None, &text, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() && !self.masked && !self.disabled {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected.clone()].to_owned(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() && !self.masked && self.editable() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected.clone()].to_owned(),
            ));
            self.insert(None, "", cx);
        }
    }

    fn enter(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if !self.multiline {
            self.submit_modifiers = window.modifiers();
            cx.emit(TextEvent::Submit);
        } else if !self.read_only {
            self.insert(None, "\n", cx);
        }
    }

    fn submit(&mut self, _: &Submit, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        self.submit_modifiers = window.modifiers();
        cx.emit(TextEvent::Submit);
    }

    /// Tab types a tab in an editable area, as a QML `TextEdit` with
    /// `tabStopDistance` did. A single-line field lets it go on, so it
    /// still moves the focus.
    fn insert_tab(&mut self, _: &InsertTab, _: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline || !self.editable() {
            cx.propagate();
            return;
        }
        self.insert(None, "\t", cx);
    }

    fn escape(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TextEvent::Escape);
    }

    fn index_for_mouse(&self, position: Point<Pixels>) -> usize {
        let (Some(bounds), Some(shaped)) = (self.bounds, self.shaped.as_ref()) else {
            return 0;
        };
        let local = position - bounds.origin + point(self.scroll_x, Pixels::ZERO);
        shaped.index_for(local, &self.content, self.masked)
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let arrives = !self.focus.is_focused(window);
        window.focus(&self.focus, cx);
        self.goal_x = None;
        let at = self.index_for_mouse(event.position);
        match event.click_count {
            1 if arrives && self.selects_on_click => self.select_all(cx),
            2 => {
                let word = word_around(&self.content, at);
                self.selected = word;
                self.reversed = false;
                self.share_selection(cx);
                cx.notify();
            }
            n if n >= 3 => {
                let line = line_start(&self.content, at)..line_end(&self.content, at);
                self.selected = line;
                self.reversed = false;
                self.share_selection(cx);
                cx.notify();
            }
            _ => {
                self.selecting = true;
                if event.modifiers.shift {
                    self.select_to(at, cx);
                } else {
                    self.move_to(at, cx);
                }
            }
        }
    }

    fn middle_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        window.focus(&self.focus, cx);
        let at = self.index_for_mouse(event.position);
        if let Some(text) = cx.read_from_primary().and_then(|item| item.text()) {
            self.move_to(at, cx);
            self.insert(None, &text, cx);
        }
    }

    fn drag_to(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.selecting {
            let at = self.index_for_mouse(position);
            self.select_to(at, cx);
        }
    }

    fn line_height(&self, t: &Look) -> Pixels {
        px((self.size(t) * LINE_HEIGHT).round())
    }

    fn size(&self, t: &Look) -> f32 {
        self.text_size.unwrap_or(t.text_body)
    }

    /// What is drawn for the text: itself, or a dot per character.
    fn display(&self) -> String {
        if self.masked {
            MASK.to_string().repeat(self.content.chars().count())
        } else {
            self.content.clone()
        }
    }
}

const MASK: char = '\u{2022}';

impl Render for TextField {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Look::get(cx);
        let line_height = self.line_height(&t);
        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .cursor(if self.disabled {
                CursorStyle::Arrow
            } else {
                CursorStyle::IBeam
            })
            .w_full()
            .min_h(line_height)
            .font_family(
                self.font_family
                    .clone()
                    .unwrap_or_else(|| t.font_family.clone()),
            )
            .text_size(px(self.size(&t)))
            .line_height(line_height)
            .text_color(self.color.unwrap_or(t.foreground))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_word_right))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_all_action))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::escape))
            .on_action(cx.listener(Self::insert_tab))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::middle_down))
            .child(TextElement { input: cx.entity() })
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = range_from_utf16(&self.content, &range_utf16);
        actual_range.replace(range_to_utf16(&self.content, &range));
        Some(self.content[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: range_to_utf16(&self.content, &self.selected),
            reversed: self.reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = range_from_utf16(&self.content, &range_utf16);
        self.reversed = false;
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|range| range_to_utf16(&self.content, range))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() {
            return;
        }
        let range = range_utf16.map(|r| range_from_utf16(&self.content, &r));
        self.insert(range, text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        new_selected_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() {
            return;
        }
        let range = range_utf16
            .map(|r| range_from_utf16(&self.content, &r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        self.content.replace_range(range.clone(), text);
        self.marked = (!text.is_empty()).then(|| range.start..range.start + text.len());
        let start16 = offset_to_utf16(&self.content, range.start);
        let len16 = text.encode_utf16().count();
        self.selected = new_selected_utf16
            .map(|s| {
                range_from_utf16(
                    &self.content,
                    &(start16 + s.start.min(len16)..start16 + s.end.min(len16)),
                )
            })
            .unwrap_or_else(|| range.start + text.len()..range.start + text.len());
        self.reversed = false;
        cx.emit(TextEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let shaped = self.shaped.as_ref()?;
        let range = range_from_utf16(&self.content, &range_utf16);
        let start = shaped.point_for(range.start, &self.content, self.masked);
        let end = shaped.point_for(range.end, &self.content, self.masked);
        let shift = point(-self.scroll_x, Pixels::ZERO);
        Some(Bounds::from_corners(
            bounds.origin + start + shift,
            bounds.origin + point(end.x, end.y + shaped.line_height) + shift,
        ))
    }

    fn character_index_for_point(
        &mut self,
        at: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let bounds = self.bounds?;
        let shaped = self.shaped.as_ref()?;
        let local = at - bounds.origin + point(self.scroll_x, Pixels::ZERO);
        let index = shaped.index_for(local, &self.content, self.masked);
        Some(offset_to_utf16(&self.content, index))
    }
}

/// The shaped text: each line between newlines, wrapped, with its offset
/// in the displayed text and its top.
struct Shaped {
    lines: Vec<(usize, WrappedLine, Pixels)>,
    line_height: Pixels,
}

impl Shaped {
    fn height(&self) -> Pixels {
        self.lines.last().map_or(self.line_height, |(_, line, y)| {
            *y + self.line_height * rows(line).len() as f32
        })
    }

    /// The top-left of `offset` (in the content), relative to the text's
    /// origin.
    fn point_for(&self, offset: usize, content: &str, masked: bool) -> Point<Pixels> {
        let at = to_display(content, offset, masked);
        for (start, line, y) in &self.lines {
            if at >= *start && at <= start + line.len() {
                let local = at - start;
                let (row, row_start) = rows(line)
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(_, r)| r.start <= local)
                    .map_or((0, 0), |(i, r)| (i, r.start));
                let layout = &line.unwrapped_layout;
                let x = layout.x_for_index(local) - layout.x_for_index(row_start);
                return point(x, *y + self.line_height * row as f32);
            }
        }
        point(Pixels::ZERO, Pixels::ZERO)
    }

    /// The content offset closest to `at`, relative to the text's origin.
    fn index_for(&self, at: Point<Pixels>, content: &str, masked: bool) -> usize {
        let Some((start, line, y)) = self
            .lines
            .iter()
            .rev()
            .find(|(_, _, y)| *y <= at.y)
            .or(self.lines.first())
        else {
            return 0;
        };
        let rows = rows(line);
        let row = (((at.y - *y) / self.line_height).floor().max(0.) as usize).min(rows.len() - 1);
        let span = rows[row].clone();
        let layout = &line.unwrapped_layout;
        let x = at.x.max(Pixels::ZERO) + layout.x_for_index(span.start);
        let local = layout.closest_index_for_x(x).clamp(span.start, span.end);
        from_display(content, start + local, masked)
    }
}

/// The byte spans of a wrapped line's visual rows.
fn rows(line: &WrappedLine) -> Vec<Range<usize>> {
    let runs = &line.unwrapped_layout.runs;
    let mut starts = vec![0];
    for boundary in &line.wrap_boundaries {
        if let Some(glyph) = runs
            .get(boundary.run_ix)
            .and_then(|run| run.glyphs.get(boundary.glyph_ix))
        {
            starts.push(glyph.index);
        }
    }
    let mut spans = Vec::with_capacity(starts.len());
    for (i, start) in starts.iter().enumerate() {
        let end = starts.get(i + 1).copied().unwrap_or(line.len());
        spans.push(*start..end);
    }
    spans
}

/// Draws a [`TextField`] and gives the platform its input handler.
struct TextElement {
    input: Entity<TextField>,
}

struct Prepaint {
    shaped: Shaped,
    placeholder: Option<WrappedLine>,
    selection: Vec<Bounds<Pixels>>,
    cursor: Option<Bounds<Pixels>>,
    scroll_x: Pixels,
}

/// Shapes `text` the way a field draws it, for layout and paint.
fn shape(
    text: &str,
    runs: &[TextRun],
    size: Pixels,
    line_height: Pixels,
    wrap: Option<Pixels>,
    window: &Window,
) -> Shaped {
    let lines = window
        .text_system()
        .shape_text(SharedString::from(text.to_owned()), size, runs, wrap, None)
        .unwrap_or_default();
    let mut out = Vec::with_capacity(lines.len());
    let mut offset = 0;
    let mut y = Pixels::ZERO;
    for line in lines {
        let len = line.len();
        let height = line_height * rows(&line).len() as f32;
        out.push((offset, line, y));
        offset += len + 1;
        y += height;
    }
    Shaped {
        lines: out,
        line_height,
    }
}

/// The runs for `text`: the selection in `on_accent`, the input method's
/// marked text underlined.
fn runs(
    len: usize,
    font: gpui::Font,
    color: Hsla,
    selected: Option<(Range<usize>, Hsla)>,
    marked: Option<Range<usize>>,
) -> Vec<TextRun> {
    let mut cuts = vec![0, len];
    if let Some((range, _)) = &selected {
        cuts.extend([range.start, range.end]);
    }
    if let Some(range) = &marked {
        cuts.extend([range.start, range.end]);
    }
    cuts.retain(|c| *c <= len);
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .map(|w| {
            let mid = w[0];
            let inside = |r: &Range<usize>| mid >= r.start && mid < r.end;
            let run_color = match &selected {
                Some((range, ink)) if inside(range) => *ink,
                _ => color,
            };
            let underline = marked
                .as_ref()
                .filter(|r| inside(r))
                .map(|_| UnderlineStyle {
                    color: Some(run_color),
                    thickness: px(1.),
                    wavy: false,
                });
            TextRun {
                len: w[1] - w[0],
                font: font.clone(),
                color: run_color,
                background_color: None,
                underline,
                strikethrough: None,
            }
        })
        .collect()
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let input = self.input.read(cx);
        let line_height = window.line_height();
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        if !input.multiline {
            style.size.height = line_height.into();
            return (window.request_layout(style, [], cx), ());
        }
        // An area is as tall as its wrapped text.
        let text = input.display();
        let text_style = window.text_style();
        let font = text_style.font();
        let size = text_style.font_size.to_pixels(window.rem_size());
        let color = text_style.color;
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let wrap = known.width.or(match available.width {
                gpui::AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            let runs = runs(text.len(), font.clone(), color, None, None);
            let shaped = shape(&text, &runs, size, line_height, wrap, window);
            size_of(wrap.unwrap_or(Pixels::ZERO), shaped.height())
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let t = Look::get(cx);
        let input = self.input.read(cx);
        let focused = input.focus.is_focused(window) && !input.disabled;
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let text = input.display();
        let masked = input.masked;
        let shown = |r: &Range<usize>| {
            to_display(&input.content, r.start, masked)..to_display(&input.content, r.end, masked)
        };
        // Like TextInput without persistentSelection, the selection shows only
        // while the field has the keyboard.
        let selected =
            (focused && !input.selected.is_empty()).then(|| (shown(&input.selected), t.on_accent));
        let marked = input.marked.as_ref().map(shown);
        let runs = runs(text.len(), style.font(), style.color, selected, marked);
        let wrap = input.multiline.then_some(bounds.size.width);
        let shaped = shape(&text, &runs, size, line_height, wrap, window);

        let placeholder_shown = input.content.is_empty()
            && !input.placeholder.is_empty()
            && !(input.placeholder_hides_on_focus && focused);
        let placeholder_size = input.placeholder_size.map_or(size, px);
        let placeholder = placeholder_shown.then(|| {
            let run = TextRun {
                len: input.placeholder.len(),
                font: style.font(),
                // Fields are as light as `raised`.
                color: crate::contrast::readable(t.muted, t.raised, t.foreground),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .shape_text(
                    input.placeholder.clone(),
                    placeholder_size,
                    &[run],
                    wrap,
                    Some(1),
                )
                .ok()
                .and_then(|mut lines| (!lines.is_empty()).then(|| lines.remove(0)))
        });
        let placeholder = placeholder.flatten();

        // A single line scrolls sideways to keep the cursor in view.
        let cursor = shaped.point_for(input.cursor(), &input.content, masked);
        let mut scroll_x = input.scroll_x;
        if !input.multiline {
            let width = bounds.size.width - px(2.);
            if cursor.x - scroll_x > width {
                scroll_x = cursor.x - width;
            }
            if cursor.x < scroll_x {
                scroll_x = cursor.x;
            }
            let full = shaped
                .lines
                .first()
                .map_or(Pixels::ZERO, |(_, l, _)| l.unwrapped_layout.width);
            scroll_x = scroll_x
                .min((full - width).max(Pixels::ZERO))
                .max(Pixels::ZERO);
            // A line that fits sits where its alignment puts it: a negative
            // scroll, so clicks, the cursor and the input method follow.
            if full < width && input.align != TextAlign::Left {
                scroll_x = -(width - full) * input.align.share();
            }
        }
        let shift = point(-scroll_x, Pixels::ZERO);

        let selection = if !focused || input.selected.is_empty() {
            Vec::new()
        } else {
            let range = &input.selected;
            let (from, to) = (shown(range).start, shown(range).end);
            let mut quads = Vec::new();
            for (start, line, y) in &shaped.lines {
                let layout = &line.unwrapped_layout;
                for (row, span) in rows(line).iter().enumerate() {
                    let (a, b) = (start + span.start, start + span.end);
                    let lo = from.max(a);
                    let hi = to.min(b);
                    // A selection through the line's end shows its newline.
                    let through = to > b && from <= b;
                    if lo > hi || (lo == hi && !through) {
                        continue;
                    }
                    let x0 = layout.x_for_index(lo - start) - layout.x_for_index(span.start);
                    let mut x1 = layout.x_for_index(hi - start) - layout.x_for_index(span.start);
                    if through {
                        x1 += size / 3.;
                    }
                    let top = *y + line_height * row as f32;
                    quads.push(Bounds::from_corners(
                        bounds.origin + point(x0, top) + shift,
                        bounds.origin + point(x1, top + line_height) + shift,
                    ));
                }
            }
            quads
        };
        let cursor = (focused && !input.read_only && input.selected.is_empty()).then(|| {
            Bounds::new(
                bounds.origin + cursor + shift,
                size_of(px(1.5), line_height), // design: QML's cursor is a thin bar
            )
        });
        Prepaint {
            shaped,
            placeholder,
            selection,
            cursor,
            scroll_x,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let t = Look::get(cx);
        let focus = self.input.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let line_height = prepaint.shaped.line_height;
        let shift = point(-prepaint.scroll_x, Pixels::ZERO);
        // The single line is clipped to the field; an area is as big as its
        // text.
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for quad in prepaint.selection.drain(..) {
                window.paint_quad(fill(quad, t.accent));
            }
            if let Some(placeholder) = &prepaint.placeholder {
                let _ = placeholder.paint(
                    bounds.origin,
                    line_height,
                    gpui::TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
            for (_, line, y) in &prepaint.shaped.lines {
                let _ = line.paint(
                    bounds.origin + point(Pixels::ZERO, *y) + shift,
                    line_height,
                    gpui::TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
            if let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(fill(cursor, t.foreground));
            }
        });

        // Selecting by drag follows the pointer out of the field.
        let input = self.input.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if phase.bubble() && event.pressed_button == Some(MouseButton::Left) {
                input.update(cx, |input, cx| input.drag_to(event.position, cx));
            }
        });
        let input = self.input.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase.bubble() && event.button == MouseButton::Left {
                input.update(cx, |input, cx| {
                    if input.selecting {
                        input.selecting = false;
                        input.share_selection(cx);
                    }
                });
            }
        });

        let shaped = std::mem::replace(
            &mut prepaint.shaped,
            Shaped {
                lines: Vec::new(),
                line_height,
            },
        );
        let scroll_x = prepaint.scroll_x;
        self.input.update(cx, |input, _| {
            input.shaped = Some(shaped);
            input.bounds = Some(bounds);
            input.scroll_x = scroll_x;
        });
    }
}

fn size_of(width: Pixels, height: Pixels) -> gpui::Size<Pixels> {
    size(width, height)
}

/// The char boundary before `offset`, or 0.
pub fn previous_char(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())]
        .char_indices()
        .next_back()
        .map_or(0, |(i, _)| i)
}

/// The char boundary after `offset`, or the end.
pub fn next_char(text: &str, offset: usize) -> usize {
    let offset = offset.min(text.len());
    text[offset..]
        .chars()
        .next()
        .map_or(text.len(), |c| offset + c.len_utf8())
}

/// The start of the word before `offset`, skipping spaces first, like
/// Ctrl+Left.
pub fn previous_word(text: &str, offset: usize) -> usize {
    let mut at = offset.min(text.len());
    let before = |at: usize| text[..at].chars().next_back();
    while before(at).is_some_and(char::is_whitespace) {
        at = previous_char(text, at);
    }
    while before(at).is_some_and(|c| !c.is_whitespace()) {
        at = previous_char(text, at);
    }
    at
}

/// The end of the word after `offset`, skipping spaces first, like
/// Ctrl+Right.
pub fn next_word(text: &str, offset: usize) -> usize {
    let mut at = offset.min(text.len());
    let after = |at: usize| text[at..].chars().next();
    while after(at).is_some_and(char::is_whitespace) {
        at = next_char(text, at);
    }
    while after(at).is_some_and(|c| !c.is_whitespace()) {
        at = next_char(text, at);
    }
    at
}

/// The word (or run of spaces) around `offset`, for a double click.
pub fn word_around(text: &str, offset: usize) -> Range<usize> {
    let offset = offset.min(text.len());
    let Some(here) = text[offset..]
        .chars()
        .next()
        .or_else(|| text[..offset].chars().next_back())
    else {
        return offset..offset;
    };
    let same = |c: char| c.is_whitespace() == here.is_whitespace();
    let mut start = offset;
    while text[..start].chars().next_back().is_some_and(same) {
        start = previous_char(text, start);
    }
    let mut end = offset;
    while text[end..].chars().next().is_some_and(same) {
        end = next_char(text, end);
    }
    start..end
}

/// Where the line holding `offset` starts.
pub fn line_start(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())]
        .rfind('\n')
        .map_or(0, |i| i + 1)
}

/// Where the line holding `offset` ends, before its newline.
pub fn line_end(text: &str, offset: usize) -> usize {
    let offset = offset.min(text.len());
    text[offset..].find('\n').map_or(text.len(), |i| offset + i)
}

/// A content offset in the displayed text: the same, or a dot's width per
/// character while masked.
fn to_display(content: &str, offset: usize, masked: bool) -> usize {
    if masked {
        content[..offset.min(content.len())].chars().count() * MASK.len_utf8()
    } else {
        offset
    }
}

/// A displayed offset back in the content.
fn from_display(content: &str, offset: usize, masked: bool) -> usize {
    if !masked {
        return offset.min(content.len());
    }
    let chars = offset / MASK.len_utf8();
    content
        .char_indices()
        .nth(chars)
        .map_or(content.len(), |(i, _)| i)
}

fn offset_from_utf16(text: &str, offset: usize) -> usize {
    let mut utf8 = 0;
    let mut utf16 = 0;
    for c in text.chars() {
        if utf16 >= offset {
            break;
        }
        utf16 += c.len_utf16();
        utf8 += c.len_utf8();
    }
    utf8
}

fn offset_to_utf16(text: &str, offset: usize) -> usize {
    let mut utf16 = 0;
    let mut utf8 = 0;
    for c in text.chars() {
        if utf8 >= offset {
            break;
        }
        utf8 += c.len_utf8();
        utf16 += c.len_utf16();
    }
    utf16
}

fn range_to_utf16(text: &str, range: &Range<usize>) -> Range<usize> {
    offset_to_utf16(text, range.start)..offset_to_utf16(text, range.end)
}

fn range_from_utf16(text: &str, range: &Range<usize>) -> Range<usize> {
    offset_from_utf16(text, range.start)..offset_from_utf16(text, range.end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chars_step_over_multibyte_characters() {
        let text = "aé🙂b";
        assert_eq!(next_char(text, 0), 1);
        assert_eq!(next_char(text, 1), 3);
        assert_eq!(next_char(text, 3), 7);
        assert_eq!(previous_char(text, 7), 3);
        assert_eq!(previous_char(text, 0), 0);
        assert_eq!(next_char(text, text.len()), text.len());
    }

    #[test]
    fn words_skip_spaces_then_the_word() {
        let text = "hello  big world";
        assert_eq!(previous_word(text, text.len()), 11);
        assert_eq!(previous_word(text, 11), 7);
        assert_eq!(previous_word(text, 7), 0);
        assert_eq!(next_word(text, 0), 5);
        assert_eq!(next_word(text, 5), 10);
        assert_eq!(word_around(text, 8), 7..10);
        assert_eq!(word_around(text, 5), 5..7);
        assert_eq!(word_around(text, text.len()), 11..16);
        assert_eq!(word_around("", 0), 0..0);
    }

    #[test]
    fn lines_end_at_newlines() {
        let text = "one\ntwo\n\nfour";
        assert_eq!(line_start(text, 5), 4);
        assert_eq!(line_end(text, 5), 7);
        assert_eq!(line_start(text, 8), 8);
        assert_eq!(line_end(text, 8), 8);
        assert_eq!(line_end(text, 10), text.len());
        assert_eq!(line_start(text, 2), 0);
    }

    #[test]
    fn masked_offsets_count_characters() {
        let text = "pé🙂";
        // Three characters shown as three dots of three bytes each.
        assert_eq!(to_display(text, 3, true), 6);
        assert_eq!(from_display(text, 6, true), 3);
        assert_eq!(from_display(text, 9, true), text.len());
        assert_eq!(to_display(text, 3, false), 3);
    }

    #[test]
    fn utf16_ranges_round_trip() {
        let text = "e🙂漢";
        assert_eq!(range_to_utf16(text, &(1..5)), 1..3);
        assert_eq!(range_from_utf16(text, &(1..3)), 1..5);
        assert_eq!(range_from_utf16(text, &(3..99)), 5..8);
    }

    #[test]
    fn runs_split_at_the_selection_and_the_marked_text() {
        let font = gpui::font("Inter");
        let fg = gpui::white();
        let ink = gpui::black();
        let runs = runs(10, font.clone(), fg, Some((2..5, ink)), Some(4..8));
        let lens: Vec<_> = runs.iter().map(|r| r.len).collect();
        assert_eq!(lens, vec![2, 2, 1, 3, 2]);
        assert_eq!(runs[1].color, ink);
        assert!(runs[2].underline.is_some() && runs[2].color == ink);
        assert!(runs[3].underline.is_some() && runs[3].color == fg);
        assert!(runs[4].underline.is_none());
        assert_eq!(super::runs(0, font, fg, None, None).len(), 0);
    }
}
