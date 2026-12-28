//! `VirtualKeyboard` floating soft-keyboard logic (full QWERTY with case/symbols + numeric keypad, dual touch/encoder support).

use crate::color::Color;
use crate::geometry::{Point, Rect, Size};
use crate::render::Renderer;
use crate::style::FontId;
use crate::theme::ColorToken;
use crate::layout::RenderCtx;

/// Input field keyboard mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InputMode {
    /// Full keyboard (letters, case toggle, digits, and common symbols).
    #[default]
    Text,
    /// Numeric 3x4 keypad (`0-9`, clear, backspace, done).
    Numeric,
}

/// Sub-page of the full text keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextKbPage {
    /// Lowercase letters.
    #[default]
    Lower,
    /// Uppercase letters.
    Upper,
    /// Digits and common symbols.
    Symbols,
}

/// Semantic action triggered by a virtual key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    /// Inserts a character.
    Char(char),
    /// Deletes one character backward.
    Backspace,
    /// Clears all text.
    Clear,
    /// Toggles letter case.
    ToggleShift,
    /// Toggles between letter and digit/symbol pages.
    ToggleSymbols,
    /// Confirms input and dismisses the keyboard.
    Done,
}

/// Customizable labels for special action keys on [`VirtualKeyboard`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyboardLabels {
    /// Space bar label (default `"Space"`).
    pub space: &'static str,
    /// Clear-all button label (default `"Clr"`).
    pub clear: &'static str,
    /// Confirm/submit button label (default `"Done"`).
    pub done: &'static str,
    /// Switch-to-symbols button label (default `"123"`).
    pub symbols: &'static str,
    /// Switch-to-letters button label (default `"ABC"`).
    pub letters: &'static str,
}

impl KeyboardLabels {
    /// Compact ASCII-safe default labels (renders cleanly on BuiltinFont and all EUF fonts).
    pub const ASCII: Self = Self {
        space: "Space",
        clear: "Clr",
        done: "Done",
        symbols: "123",
        letters: "ABC",
    };

    /// Simplified Chinese labels (for projects shipping a Chinese `.euf` / `.ttf` font).
    pub const ZH: Self = Self {
        space: "空格",
        clear: "清空",
        done: "完成",
        symbols: "123",
        letters: "ABC",
    };
}

impl Default for KeyboardLabels {
    fn default() -> Self {
        Self::ASCII
    }
}

/// Descriptor for a single virtual key.
#[derive(Clone, Copy, Debug)]
pub struct VirtualKey {
    /// Display label.
    pub label: &'static str,
    /// Action triggered on press.
    pub action: KeyAction,
    /// Relative column width weight (default 10; space/done keys can be wider).
    pub weight: u16,
}

impl VirtualKey {
    const fn ch(label: &'static str, c: char) -> Self {
        Self {
            label,
            action: KeyAction::Char(c),
            weight: 10,
        }
    }

    const fn special(label: &'static str, action: KeyAction, weight: u16) -> Self {
        Self {
            label,
            action,
            weight,
        }
    }
}

const LOWER_ROW0: &[VirtualKey] = &[
    VirtualKey::ch("q", 'q'),
    VirtualKey::ch("w", 'w'),
    VirtualKey::ch("e", 'e'),
    VirtualKey::ch("r", 'r'),
    VirtualKey::ch("t", 't'),
    VirtualKey::ch("y", 'y'),
    VirtualKey::ch("u", 'u'),
    VirtualKey::ch("i", 'i'),
    VirtualKey::ch("o", 'o'),
    VirtualKey::ch("p", 'p'),
];
const LOWER_ROW1: &[VirtualKey] = &[
    VirtualKey::ch("a", 'a'),
    VirtualKey::ch("s", 's'),
    VirtualKey::ch("d", 'd'),
    VirtualKey::ch("f", 'f'),
    VirtualKey::ch("g", 'g'),
    VirtualKey::ch("h", 'h'),
    VirtualKey::ch("j", 'j'),
    VirtualKey::ch("k", 'k'),
    VirtualKey::ch("l", 'l'),
];
const LOWER_ROW2: &[VirtualKey] = &[
    VirtualKey::special("⇧", KeyAction::ToggleShift, 14),
    VirtualKey::ch("z", 'z'),
    VirtualKey::ch("x", 'x'),
    VirtualKey::ch("c", 'c'),
    VirtualKey::ch("v", 'v'),
    VirtualKey::ch("b", 'b'),
    VirtualKey::ch("n", 'n'),
    VirtualKey::ch("m", 'm'),
    VirtualKey::special("⌫", KeyAction::Backspace, 14),
];
const TEXT_ROW3: &[VirtualKey] = &[
    VirtualKey::special("123", KeyAction::ToggleSymbols, 18),
    VirtualKey::special("Space", KeyAction::Char(' '), 44),
    VirtualKey::special("Clr", KeyAction::Clear, 18),
    VirtualKey::special("Done", KeyAction::Done, 20),
];

const UPPER_ROW0: &[VirtualKey] = &[
    VirtualKey::ch("Q", 'Q'),
    VirtualKey::ch("W", 'W'),
    VirtualKey::ch("E", 'E'),
    VirtualKey::ch("R", 'R'),
    VirtualKey::ch("T", 'T'),
    VirtualKey::ch("Y", 'Y'),
    VirtualKey::ch("U", 'U'),
    VirtualKey::ch("I", 'I'),
    VirtualKey::ch("O", 'O'),
    VirtualKey::ch("P", 'P'),
];
const UPPER_ROW1: &[VirtualKey] = &[
    VirtualKey::ch("A", 'A'),
    VirtualKey::ch("S", 'S'),
    VirtualKey::ch("D", 'D'),
    VirtualKey::ch("F", 'F'),
    VirtualKey::ch("G", 'G'),
    VirtualKey::ch("H", 'H'),
    VirtualKey::ch("J", 'J'),
    VirtualKey::ch("K", 'K'),
    VirtualKey::ch("L", 'L'),
];
const UPPER_ROW2: &[VirtualKey] = &[
    VirtualKey::special("⇧", KeyAction::ToggleShift, 14),
    VirtualKey::ch("Z", 'Z'),
    VirtualKey::ch("X", 'X'),
    VirtualKey::ch("C", 'C'),
    VirtualKey::ch("V", 'V'),
    VirtualKey::ch("B", 'B'),
    VirtualKey::ch("N", 'N'),
    VirtualKey::ch("M", 'M'),
    VirtualKey::special("⌫", KeyAction::Backspace, 14),
];

const SYM_ROW0: &[VirtualKey] = &[
    VirtualKey::ch("1", '1'),
    VirtualKey::ch("2", '2'),
    VirtualKey::ch("3", '3'),
    VirtualKey::ch("4", '4'),
    VirtualKey::ch("5", '5'),
    VirtualKey::ch("6", '6'),
    VirtualKey::ch("7", '7'),
    VirtualKey::ch("8", '8'),
    VirtualKey::ch("9", '9'),
    VirtualKey::ch("0", '0'),
];
const SYM_ROW1: &[VirtualKey] = &[
    VirtualKey::ch("-", '-'),
    VirtualKey::ch("_", '_'),
    VirtualKey::ch(".", '.'),
    VirtualKey::ch("@", '@'),
    VirtualKey::ch("#", '#'),
    VirtualKey::ch(":", ':'),
    VirtualKey::ch("/", '/'),
    VirtualKey::ch("!", '!'),
    VirtualKey::ch("?", '?'),
];
const SYM_ROW2: &[VirtualKey] = &[
    VirtualKey::special("ABC", KeyAction::ToggleSymbols, 16),
    VirtualKey::ch("+", '+'),
    VirtualKey::ch("=", '='),
    VirtualKey::ch("*", '*'),
    VirtualKey::ch(",", ','),
    VirtualKey::ch(";", ';'),
    VirtualKey::ch("$", '$'),
    VirtualKey::special("⌫", KeyAction::Backspace, 16),
];

const NUM_ROW0: &[VirtualKey] = &[
    VirtualKey::ch("1", '1'),
    VirtualKey::ch("2", '2'),
    VirtualKey::ch("3", '3'),
];
const NUM_ROW1: &[VirtualKey] = &[
    VirtualKey::ch("4", '4'),
    VirtualKey::ch("5", '5'),
    VirtualKey::ch("6", '6'),
];
const NUM_ROW2: &[VirtualKey] = &[
    VirtualKey::ch("7", '7'),
    VirtualKey::ch("8", '8'),
    VirtualKey::ch("9", '9'),
];
const NUM_ROW3: &[VirtualKey] = &[
    VirtualKey::special("Clr", KeyAction::Clear, 10),
    VirtualKey::ch("0", '0'),
    VirtualKey::special("⌫", KeyAction::Backspace, 10),
    VirtualKey::special("Done", KeyAction::Done, 12),
];

/// Virtual soft-keyboard state (zero heap allocation, embedded directly in `TextInput`).
#[derive(Clone, Copy, Debug)]
pub struct VirtualKeyboard {
    /// Keyboard mode (full text or numeric).
    pub mode: InputMode,
    /// Active sub-page for full text keyboard (lower/upper/symbols).
    pub page: TextKbPage,
    /// Currently highlighted key index for encoder/keyboard navigation.
    pub selected_idx: usize,
    /// Key currently held down by pointer touch (springs back to `None` on release).
    pub pressed_idx: Option<usize>,
    /// Whether the encoder/keyboard selection ring is visible (hidden on touch so no key stays stuck).
    pub show_selection: bool,
    /// Optional custom keyboard overlay height in pixels (defaults to 168px text / 176px numeric).
    pub height: Option<u16>,
    /// Optional Flash-resident custom action key labels (defaults to [`KeyboardLabels::ASCII`]).
    pub labels: Option<&'static KeyboardLabels>,
}

impl VirtualKeyboard {
    /// Creates a soft-keyboard state for the given mode (ASCII-safe default key labels).
    #[must_use]
    pub const fn new(mode: InputMode) -> Self {
        Self {
            mode,
            page: TextKbPage::Lower,
            selected_idx: 0,
            pressed_idx: None,
            show_selection: false,
            height: None,
            labels: None,
        }
    }

    /// Sets custom Flash-resident special key labels (e.g., `&KeyboardLabels::ZH`).
    #[must_use]
    pub const fn with_labels(mut self, labels: &'static KeyboardLabels) -> Self {
        self.labels = Some(labels);
        self
    }

    /// Sets a custom overlay height in pixels (clamped to at least 72px).
    #[must_use]
    pub const fn with_height(mut self, height: u16) -> Self {
        self.height = Some(height);
        self
    }

    /// Returns the 4 key rows for the current keyboard layout.
    #[must_use]
    pub const fn rows(&self) -> [&'static [VirtualKey]; 4] {
        match self.mode {
            InputMode::Numeric => [NUM_ROW0, NUM_ROW1, NUM_ROW2, NUM_ROW3],
            InputMode::Text => match self.page {
                TextKbPage::Lower => [LOWER_ROW0, LOWER_ROW1, LOWER_ROW2, TEXT_ROW3],
                TextKbPage::Upper => [UPPER_ROW0, UPPER_ROW1, UPPER_ROW2, TEXT_ROW3],
                TextKbPage::Symbols => [SYM_ROW0, SYM_ROW1, SYM_ROW2, TEXT_ROW3],
            },
        }
    }

    /// Returns the total number of keys in the current layout.
    #[must_use]
    pub fn key_count(&self) -> usize {
        let rows = self.rows();
        rows[0].len() + rows[1].len() + rows[2].len() + rows[3].len()
    }

    /// Moves the encoder highlight to another key.
    pub fn move_selection(&mut self, delta: i16) {
        let count = self.key_count();
        if count == 0 {
            return;
        }
        let next = (self.selected_idx as i32 + i32::from(delta)).rem_euclid(count as i32) as usize;
        self.selected_idx = next;
        self.show_selection = true;
    }

    /// Returns the action for the currently highlighted key.
    #[must_use]
    pub fn selected_action(&self) -> Option<KeyAction> {
        let mut idx = 0usize;
        for row in self.rows() {
            for key in row {
                if idx == self.selected_idx {
                    return Some(key.action);
                }
                idx = idx.saturating_add(1);
            }
        }
        None
    }

    /// Computes the keyboard overlay panel rectangle at the bottom of the screen.
    #[must_use]
    pub const fn panel_rect(&self, viewport: Size) -> Rect {
        let kb_h = match self.height {
            Some(custom) => {
                let c = custom as u32;
                if c < 72 { 72 } else { c }
            }
            None => match self.mode {
                InputMode::Text => 168u32,
                InputMode::Numeric => 176u32,
            },
        };
        let h = if kb_h > viewport.height {
            viewport.height
        } else {
            kb_h
        };
        Rect::new(
            0,
            (viewport.height.saturating_sub(h)) as i32,
            viewport.width,
            h,
        )
    }

    #[inline]
    const fn spacing(panel_h: u32) -> (u32, u32) {
        if panel_h <= 128 { (3, 3) } else { (6, 4) }
    }

    /// Hit-tests which virtual key corresponds to a pointer coordinate.
    #[must_use]
    pub fn hit_test(&self, viewport: Size, pos: Point) -> Option<(usize, KeyAction)> {
        let panel = self.panel_rect(viewport);
        if !panel.contains(pos) {
            return None;
        }
        let rows = self.rows();
        let (pad, gap) = Self::spacing(panel.size.height);
        let inner_w = panel.size.width.saturating_sub(pad.saturating_mul(2));
        let inner_h = panel.size.height.saturating_sub(pad.saturating_mul(2));
        let row_h = inner_h.saturating_sub(gap.saturating_mul(3)) / 4;

        let mut global_idx = 0usize;
        for (r_idx, row) in rows.iter().enumerate() {
            let ry = panel
                .top()
                .saturating_add(pad as i32)
                .saturating_add((r_idx as u32).saturating_mul(row_h.saturating_add(gap)) as i32);
            let total_weight: u32 = row.iter().map(|k| u32::from(k.weight)).sum();
            let gaps_w = gap.saturating_mul((row.len().saturating_sub(1)) as u32);
            let avail_w = inner_w.saturating_sub(gaps_w);
            let mut rx = panel.left().saturating_add(pad as i32);

            for key in *row {
                let kw = avail_w
                    .saturating_mul(u32::from(key.weight))
                    .checked_div(total_weight)
                    .unwrap_or(0);
                let krect = Rect::new(rx, ry, kw, row_h);
                if krect.contains(pos) {
                    return Some((global_idx, key.action));
                }
                rx = rx.saturating_add(kw as i32).saturating_add(gap as i32);
                global_idx = global_idx.saturating_add(1);
            }
        }
        None
    }

    /// Draws the floating soft keyboard at the bottom of the screen.
    pub fn render<R: Renderer>(&self, ctx: &mut RenderCtx<'_, '_, R>) -> Result<(), R::Error> {
        let vp = ctx.renderer.viewport();
        let panel = self.panel_rect(vp);

        // Keyboard panel background and top border
        let panel_bg = Color::blend(
            ctx.theme.color(ColorToken::Background),
            ctx.theme.color(ColorToken::Border),
            60,
        );
        ctx.renderer.fill_rect(panel, panel_bg)?;
        ctx.renderer.fill_rect(
            Rect::new(panel.left(), panel.top(), panel.size.width, 1),
            ctx.theme.color(ColorToken::Border),
        )?;

        let rows = self.rows();
        let (pad, gap) = Self::spacing(panel.size.height);
        let inner_w = panel.size.width.saturating_sub(pad.saturating_mul(2));
        let inner_h = panel.size.height.saturating_sub(pad.saturating_mul(2));
        let row_h = inner_h.saturating_sub(gap.saturating_mul(3)) / 4;

        let mut global_idx = 0usize;
        for (r_idx, row) in rows.iter().enumerate() {
            let ry = panel
                .top()
                .saturating_add(pad as i32)
                .saturating_add((r_idx as u32).saturating_mul(row_h.saturating_add(gap)) as i32);
            let total_weight: u32 = row.iter().map(|k| u32::from(k.weight)).sum();
            let gaps_w = gap.saturating_mul((row.len().saturating_sub(1)) as u32);
            let avail_w = inner_w.saturating_sub(gaps_w);
            let mut rx = panel.left().saturating_add(pad as i32);

            for key in *row {
                let kw = avail_w
                    .saturating_mul(u32::from(key.weight))
                    .checked_div(total_weight)
                    .unwrap_or(0);
                let krect = Rect::new(rx, ry, kw, row_h);
                let is_pressed = self.pressed_idx == Some(global_idx);
                let is_sel = self.show_selection && global_idx == self.selected_idx;
                let is_done = matches!(key.action, KeyAction::Done);
                let is_shift_active =
                    matches!(key.action, KeyAction::ToggleShift) && self.page == TextKbPage::Upper;

                let (bg, fg, border) = if is_pressed || is_sel {
                    (
                        ctx.theme.color(ColorToken::FocusRing),
                        ctx.theme.color(ColorToken::OnPrimary),
                        None,
                    )
                } else if is_done || is_shift_active {
                    (
                        ctx.theme.color(ColorToken::Primary),
                        ctx.theme.color(ColorToken::OnPrimary),
                        None,
                    )
                } else {
                    (
                        ctx.theme.color(ColorToken::Surface),
                        ctx.theme.color(ColorToken::Text),
                        Some((1, ctx.theme.color(ColorToken::Border))),
                    )
                };

                ctx.renderer.draw_rounded_rect(krect, 5, Some(bg), border)?;

                match key.action {
                    KeyAction::ToggleShift => {
                        Self::draw_shift_icon(ctx.renderer, krect, fg)?;
                    }
                    KeyAction::Backspace => {
                        Self::draw_backspace_icon(ctx.renderer, krect, fg)?;
                    }
                    _ => {
                        let label = if let Some(lbl) = self.labels {
                            match key.action {
                                KeyAction::Char(' ') => lbl.space,
                                KeyAction::Clear => lbl.clear,
                                KeyAction::Done => lbl.done,
                                KeyAction::ToggleSymbols => {
                                    if self.page == TextKbPage::Symbols {
                                        lbl.letters
                                    } else {
                                        lbl.symbols
                                    }
                                }
                                _ => key.label,
                            }
                        } else {
                            key.label
                        };
                        let ts = ctx.measure_text(label, FontId::SMALL);
                        let tx = krect
                            .left()
                            .saturating_add((krect.size.width.saturating_sub(ts.width) / 2) as i32);
                        let ty = krect
                            .top()
                            .saturating_add((krect.size.height.saturating_sub(ts.height) / 2) as i32);
                        ctx.draw_text(Point::new(tx, ty), label, FontId::SMALL, fg)?;
                    }
                }

                rx = rx.saturating_add(kw as i32).saturating_add(gap as i32);
                global_idx = global_idx.saturating_add(1);
            }
        }
        Ok(())
    }

    /// Draws the Shift up-arrow icon using 256-level anti-aliased vector lines (font-independent).
    fn draw_shift_icon<R: Renderer>(
        renderer: &mut R,
        rect: Rect,
        color: Color,
    ) -> Result<(), R::Error> {
        let cx = rect.left().saturating_add((rect.size.width / 2) as i32);
        let cy = rect.top().saturating_add((rect.size.height / 2) as i32);
        let top = Point::new(cx, cy.saturating_sub(6));
        let left_wing = Point::new(cx.saturating_sub(6), cy);
        let right_wing = Point::new(cx.saturating_add(6), cy);
        let left_in = Point::new(cx.saturating_sub(3), cy);
        let right_in = Point::new(cx.saturating_add(3), cy);
        let left_bot = Point::new(cx.saturating_sub(3), cy.saturating_add(6));
        let right_bot = Point::new(cx.saturating_add(3), cy.saturating_add(6));

        renderer.draw_line(top, left_wing, 2, color)?;
        renderer.draw_line(top, right_wing, 2, color)?;
        renderer.draw_line(left_wing, left_in, 2, color)?;
        renderer.draw_line(right_wing, right_in, 2, color)?;
        renderer.draw_line(left_in, left_bot, 2, color)?;
        renderer.draw_line(right_in, right_bot, 2, color)?;
        renderer.draw_line(left_bot, right_bot, 2, color)
    }

    /// Draws the Backspace pentagon+cross icon using 256-level anti-aliased vector lines (font-independent).
    fn draw_backspace_icon<R: Renderer>(
        renderer: &mut R,
        rect: Rect,
        color: Color,
    ) -> Result<(), R::Error> {
        let cx = rect.left().saturating_add((rect.size.width / 2) as i32);
        let cy = rect.top().saturating_add((rect.size.height / 2) as i32);

        let tip = Point::new(cx.saturating_sub(8), cy);
        let tl = Point::new(cx.saturating_sub(3), cy.saturating_sub(5));
        let tr = Point::new(cx.saturating_add(7), cy.saturating_sub(5));
        let br = Point::new(cx.saturating_add(7), cy.saturating_add(5));
        let bl = Point::new(cx.saturating_sub(3), cy.saturating_add(5));

        renderer.draw_line(tip, tl, 2, color)?;
        renderer.draw_line(tl, tr, 2, color)?;
        renderer.draw_line(tr, br, 2, color)?;
        renderer.draw_line(br, bl, 2, color)?;
        renderer.draw_line(bl, tip, 2, color)?;

        // Inner "×"
        renderer.draw_line(
            Point::new(cx.saturating_sub(1), cy.saturating_sub(2)),
            Point::new(cx.saturating_add(4), cy.saturating_add(2)),
            2,
            color,
        )?;
        renderer.draw_line(
            Point::new(cx.saturating_add(4), cy.saturating_sub(2)),
            Point::new(cx.saturating_sub(1), cy.saturating_add(2)),
            2,
            color,
        )
    }
}
