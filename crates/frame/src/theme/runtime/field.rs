//! A text field's editing, as a value the host keeps: the text, the caret
//! and selection, an IME composition, undo (FastTrackStudios/frame#64).
//!
//! Nothing here touches the platform. The host turns its key, text and
//! pointer events into calls, and each call returns an [`Edit`] saying what
//! happened: the text changed, the caret moved, the field is committed or
//! cancelled, text to put on the clipboard. Pasting is [`TextField::insert`]
//! with the clipboard's text.
//!
//! The look is the page's. A field page binds its parts to fields the host
//! fills from [`TextField::view`]: the text (`field.text`), the caret's x
//! (`field.caret_x`), the selection's x and width (`field.sel_x`,
//! `field.sel_w`), whether it is empty (for a placeholder), focused,
//! composing. Positions are from the theme's font at the text's size and
//! weight, measured from where the text's pen starts, so the caret lands
//! between the glyphs the page draws.
//!
//! Positions in the text are byte offsets on grapheme boundaries: the caret
//! never splits a character an eye sees as one.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::theme::runtime::compile::Theme;

/// A key the field answers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKey {
    Left,
    Right,
    /// To the start of the word (ctrl/alt + left).
    WordLeft,
    WordRight,
    Home,
    End,
    Backspace,
    Delete,
    /// The word before the caret (ctrl/alt + backspace).
    DeleteWordBack,
    /// Commits a single-line field; a new line in a multi-line one.
    Enter,
    Escape,
    SelectAll,
    Undo,
    Redo,
    Copy,
    Cut,
}

/// What a call did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// Nothing changed.
    None,
    /// The caret or selection moved.
    Moved,
    /// The text changed.
    Changed,
    /// Enter in a single-line field: the text as it stands.
    Commit(String),
    /// Escape: the host restores what it had.
    Cancel,
    /// Text for the host to put on the clipboard (copy, or cut: then the
    /// text has changed too).
    Copy(String),
}

/// What a field page needs to draw this field's state.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldView {
    /// The text shown: with the composition in it while composing.
    pub text: String,
    /// The caret's x from the pen start.
    pub caret_x: f64,
    /// The selection's left and width; width 0 when nothing is selected.
    pub sel_x: f64,
    pub sel_w: f64,
    /// The composition's underline: left and width (0 when not composing).
    pub compose_x: f64,
    pub compose_w: f64,
    pub empty: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Other,
    Typing,
    Deleting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Snapshot {
    text: String,
    caret: usize,
    anchor: usize,
}

/// One text field's editing state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextField {
    text: String,
    caret: usize,
    anchor: usize,
    multiline: bool,
    /// The IME's text being composed at the caret, and the caret inside it.
    composing: Option<(String, usize)>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// What the last change was: typing runs and deleting runs undo as one.
    last: Kind,
}

/// How many steps undo keeps.
const UNDO: usize = 100;

impl TextField {
    /// A single-line field holding `text`, everything selected (as a field
    /// opened to rename something is).
    #[must_use]
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            caret: text.len(),
            anchor: 0,
            multiline: false,
            composing: None,
            undo: Vec::new(),
            redo: Vec::new(),
            last: Kind::Other,
        }
    }

    /// The same, multi-line: Enter is a new line.
    #[must_use]
    pub fn multiline(mut self) -> Self {
        self.multiline = true;
        self
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The caret, a byte offset.
    #[must_use]
    pub const fn caret(&self) -> usize {
        self.caret
    }

    /// The selection, ascending (empty when nothing is selected).
    #[must_use]
    pub fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    #[must_use]
    pub fn selected(&self) -> &str {
        &self.text[self.selection()]
    }

    #[must_use]
    pub const fn is_composing(&self) -> bool {
        self.composing.is_some()
    }

    /// Replace the whole text (the host's value changed under the field);
    /// the caret goes to the end, undo is cleared.
    pub fn set_text(&mut self, text: &str) {
        self.text = text.to_owned();
        self.caret = text.len();
        self.anchor = self.caret;
        self.composing = None;
        self.undo.clear();
        self.redo.clear();
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: self.text.clone(),
            caret: self.caret,
            anchor: self.anchor,
        }
    }

    /// Keep the state before a change of `kind`; a run of the same kind
    /// keeps only its first.
    fn remember(&mut self, kind: Kind) {
        if kind == Kind::Other || kind != self.last {
            self.undo.push(self.snapshot());
            if self.undo.len() > UNDO {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last = kind;
    }

    fn prev(&self, at: usize) -> usize {
        self.text[..at]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(i, _)| i)
    }

    fn next(&self, at: usize) -> usize {
        self.text[at..]
            .graphemes(true)
            .next()
            .map_or(at, |g| at + g.len())
    }

    fn word_prev(&self, at: usize) -> usize {
        self.text[..at]
            .split_word_bound_indices()
            .rev()
            .find(|(_, w)| w.chars().any(char::is_alphanumeric))
            .map_or(0, |(i, _)| i)
    }

    fn word_next(&self, at: usize) -> usize {
        self.text[at..]
            .split_word_bound_indices()
            .find(|(_, w)| w.chars().any(char::is_alphanumeric))
            .map_or(self.text.len(), |(i, w)| at + i + w.len())
    }

    fn line_start(&self, at: usize) -> usize {
        self.text[..at].rfind('\n').map_or(0, |i| i + 1)
    }

    fn line_end(&self, at: usize) -> usize {
        self.text[at..]
            .find('\n')
            .map_or(self.text.len(), |i| at + i)
    }

    fn go(&mut self, to: usize, extend: bool) -> Edit {
        let before = (self.caret, self.anchor);
        self.caret = to;
        if !extend {
            self.anchor = to;
        }
        self.last = Kind::Other;
        if before == (self.caret, self.anchor) {
            Edit::None
        } else {
            Edit::Moved
        }
    }

    /// Replace the selection with `with`.
    fn replace(&mut self, with: &str, kind: Kind) -> Edit {
        let sel = self.selection();
        if sel.is_empty() && with.is_empty() {
            return Edit::None;
        }
        self.remember(kind);
        self.text.replace_range(sel.clone(), with);
        self.caret = sel.start + with.len();
        self.anchor = self.caret;
        Edit::Changed
    }

    /// Typed or pasted text, over the selection. In a single-line field
    /// line breaks become spaces.
    pub fn insert(&mut self, text: &str) -> Edit {
        self.composing = None;
        if self.multiline {
            self.replace(text, Kind::Typing)
        } else {
            let flat: String = text
                .chars()
                .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
                .collect();
            self.replace(&flat, Kind::Typing)
        }
    }

    /// A key, with shift held or not.
    pub fn key(&mut self, key: FieldKey, shift: bool) -> Edit {
        if self.composing.is_some() {
            // The IME has the keys while it composes.
            return Edit::None;
        }
        let sel = self.selection();
        match key {
            FieldKey::Left if !shift && !sel.is_empty() => self.go(sel.start, false),
            FieldKey::Right if !shift && !sel.is_empty() => self.go(sel.end, false),
            FieldKey::Left => self.go(self.prev(self.caret), shift),
            FieldKey::Right => self.go(self.next(self.caret), shift),
            FieldKey::WordLeft => self.go(self.word_prev(self.caret), shift),
            FieldKey::WordRight => self.go(self.word_next(self.caret), shift),
            FieldKey::Home => self.go(self.line_start(self.caret), shift),
            FieldKey::End => self.go(self.line_end(self.caret), shift),
            FieldKey::SelectAll => {
                self.anchor = 0;
                self.go(self.text.len(), true)
            }
            FieldKey::Backspace | FieldKey::Delete | FieldKey::DeleteWordBack
                if !sel.is_empty() =>
            {
                self.replace("", Kind::Other)
            }
            FieldKey::Backspace => {
                self.anchor = self.prev(self.caret);
                self.replace("", Kind::Deleting)
            }
            FieldKey::DeleteWordBack => {
                self.anchor = self.word_prev(self.caret);
                self.replace("", Kind::Other)
            }
            FieldKey::Delete => {
                self.anchor = self.next(self.caret);
                self.replace("", Kind::Deleting)
            }
            FieldKey::Enter if self.multiline => self.replace("\n", Kind::Other),
            FieldKey::Enter => Edit::Commit(self.text.clone()),
            FieldKey::Escape => Edit::Cancel,
            FieldKey::Copy if sel.is_empty() => Edit::None,
            FieldKey::Copy => Edit::Copy(self.selected().to_owned()),
            FieldKey::Cut if sel.is_empty() => Edit::None,
            FieldKey::Cut => {
                let cut = self.selected().to_owned();
                self.replace("", Kind::Other);
                Edit::Copy(cut)
            }
            FieldKey::Undo => self.step(true),
            FieldKey::Redo => self.step(false),
        }
    }

    fn step(&mut self, back: bool) -> Edit {
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        let Some(s) = from.pop() else {
            return Edit::None;
        };
        to.push(Snapshot {
            text: std::mem::replace(&mut self.text, s.text),
            caret: self.caret,
            anchor: self.anchor,
        });
        self.caret = s.caret;
        self.anchor = s.anchor;
        self.last = Kind::Other;
        Edit::Changed
    }

    /// The IME's composition: `text` shown at the caret (over the
    /// selection), its own caret `cursor` bytes into it; empty ends it with
    /// nothing. [`TextField::insert`] commits what the IME settles on.
    pub fn compose(&mut self, text: &str, cursor: usize) -> Edit {
        if text.is_empty() {
            return if self.composing.take().is_some() {
                Edit::Changed
            } else {
                Edit::None
            };
        }
        if self.composing.is_none() && !self.selection().is_empty() {
            self.replace("", Kind::Other);
        }
        self.composing = Some((text.to_owned(), cursor.min(text.len())));
        Edit::Changed
    }

    /// A press at byte `at` (from [`TextField::index_at`]): the caret
    /// there, or the selection extended to it with `shift`.
    pub fn click(&mut self, at: usize, shift: bool) -> Edit {
        let at = self.snap(at);
        self.go(at, shift)
    }

    /// A drag to byte `at`: the selection from the press to it.
    pub fn drag(&mut self, at: usize) -> Edit {
        let at = self.snap(at);
        self.go(at, true)
    }

    /// A double press at `at`: the word there selected.
    pub fn select_word(&mut self, at: usize) -> Edit {
        let at = self.snap(at);
        let Some((i, w)) = self
            .text
            .split_word_bound_indices()
            .find(|(i, w)| *i <= at && at <= i + w.len())
        else {
            return Edit::None;
        };
        self.anchor = i;
        self.go(i + w.len(), true)
    }

    /// `at` on the nearest grapheme boundary at or before it.
    fn snap(&self, at: usize) -> usize {
        let at = at.min(self.text.len());
        self.text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .take_while(|i| *i <= at)
            .last()
            .map_or(0, |i| if at == self.text.len() { at } else { i })
    }

    /// The text shown, the composition at the caret.
    #[must_use]
    pub fn shown(&self) -> std::borrow::Cow<'_, str> {
        match &self.composing {
            None => std::borrow::Cow::Borrowed(&self.text),
            Some((c, _)) => {
                let mut s = self.text.clone();
                s.insert_str(self.caret, c);
                std::borrow::Cow::Owned(s)
            }
        }
    }

    /// Where everything is for a page to draw, set in `theme`'s font at
    /// `size` px and `weight`. One line: the last line's for a multi-line
    /// field (lines are a later step).
    #[must_use]
    pub fn view(&self, theme: &Theme, size: f64, weight: Option<f64>) -> FieldView {
        let shown = self.shown();
        let x = |end: usize| theme.text_width(&shown[..end], size, weight);
        let (caret, compose) = match &self.composing {
            None => (self.caret, self.caret..self.caret),
            Some((c, at)) => (self.caret + at, self.caret..self.caret + c.len()),
        };
        let sel = if self.composing.is_some() {
            caret..caret
        } else {
            self.selection()
        };
        let (sx0, sx1) = (x(sel.start), x(sel.end));
        let (cx0, cx1) = (x(compose.start), x(compose.end));
        FieldView {
            caret_x: x(caret),
            sel_x: sx0,
            sel_w: sx1 - sx0,
            compose_x: cx0,
            compose_w: cx1 - cx0,
            empty: shown.is_empty(),
            text: shown.into_owned(),
        }
    }

    /// The byte offset nearest `x` (from the pen start) in the text set in
    /// `theme`'s font at `size` and `weight`: where a press puts the caret.
    #[must_use]
    pub fn index_at(&self, theme: &Theme, size: f64, weight: Option<f64>, x: f64) -> usize {
        let mut best = (0, x.abs());
        for (i, g) in self.text.grapheme_indices(true) {
            let end = i + g.len();
            let d = (theme.text_width(&self.text[..end], size, weight) - x).abs();
            if d < best.1 {
                best = (end, d);
            }
        }
        best.0
    }
}
