//! Terminal emulation core (Step 1.2).
//!
//! Provides a VT sequence parser (`vte`) + a headless screen/grid model.
//! The `Terminal` struct owns a grid of cells with truecolor + attributes.

#![allow(dead_code)]

use anyhow::Result;
use std::sync::atomic::{AtomicBool, Ordering};
use unicode_width::UnicodeWidthChar;
use vte::{Params, Perform};

/// ANSI color palette (16 colors).
const ANSI_COLORS: [(u8, u8, u8); 16] = [
    (0x00, 0x00, 0x00), // black
    (0x80, 0x00, 0x00), // red
    (0x00, 0x80, 0x00), // green
    (0x80, 0x80, 0x00), // yellow
    (0x00, 0x00, 0x80), // blue
    (0x80, 0x00, 0x80), // magenta
    (0x00, 0x80, 0x80), // cyan
    (0xc0, 0xc0, 0xc0), // white
    (0x80, 0x80, 0x80), // bright black
    (0xff, 0x00, 0x00), // bright red
    (0x00, 0xff, 0x00), // bright green
    (0xff, 0xff, 0x00), // bright yellow
    (0x00, 0x00, 0xff), // bright blue
    (0xff, 0x00, 0xff), // bright magenta
    (0x00, 0xff, 0xff), // bright cyan
    (0xff, 0xff, 0xff), // bright white
];

/// SGR graphic rendition state.
#[derive(Debug, Clone, Copy, Default)]
pub struct Attrs {
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub blink: bool,
    pub reverse: bool,
    pub hidden: bool,
    pub fg: Option<(u8, u8, u8)>,
    pub bg: Option<(u8, u8, u8)>,
}

/// A single cell in the terminal grid.
#[derive(Debug, Clone, Default)]
pub struct Cell {
    pub ch: char,
    pub fg: Option<(u8, u8, u8)>,
    pub bg: Option<(u8, u8, u8)>,
    pub bold: bool,
    pub underline: bool,
    pub blink: bool,
    pub reverse: bool,
    pub dim: bool,
    pub italic: bool,
}

impl Cell {
    pub fn new(ch: char) -> Self {
        Cell {
            ch,
            ..Default::default()
        }
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.ch == ' ' && self.fg.is_none() && self.bg.is_none()
    }
}

/// A grid of terminal cells with scrollback.
#[allow(dead_code)]
pub struct Grid {
    rows: usize,
    cols: usize,
    visible: Vec<Vec<Cell>>,
    scrollback: Vec<Vec<Cell>>,
    pub cursor_row: usize,
    pub cursor_col: usize,
    pub cursor_visible: bool,
    pub attrs: Attrs,
    /// Dirty cell tracking for incremental rendering.
    /// Each entry is (row_start, row_end, col_start, col_end) inclusive.
    dirty_regions: Vec<(usize, usize, usize, usize)>,
    /// Whether the entire grid is dirty.
    fully_dirty: bool,
}

impl Grid {
    pub fn new(rows: usize, cols: usize) -> Self {
        let row: Vec<Cell> = vec![Cell::new(' '); cols];
        let visible: Vec<Vec<Cell>> = (0..rows).map(|_| row.clone()).collect();
        Self {
            rows,
            cols,
            visible,
            scrollback: Vec::new(),
            cursor_row: 0,
            cursor_col: 0,
            cursor_visible: true,
            attrs: Attrs::default(),
            dirty_regions: Vec::new(),
            fully_dirty: true,
        }
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn cell(&self, row: usize, col: usize) -> Option<&Cell> {
        self.visible.get(row).and_then(|r| r.get(col))
    }

    pub fn set_cell(&mut self, row: usize, col: usize, cell: Cell) -> Result<()> {
        if row < self.rows && col < self.cols {
            self.visible[row][col] = cell;
            self.mark_dirty(row, row, col, col);
            Ok(())
        } else {
            Err(anyhow::anyhow!("cell out of bounds: {},{}", row, col))
        }
    }

    /// Mark a rectangular region as dirty (needs re-rendering).
    pub fn mark_dirty(
        &mut self,
        row_start: usize,
        row_end: usize,
        col_start: usize,
        col_end: usize,
    ) {
        if row_start >= self.rows || col_start >= self.cols {
            return;
        }
        let row_end = row_end.min(self.rows - 1);
        let col_end = col_end.min(self.cols - 1);
        self.dirty_regions
            .push((row_start, row_end, col_start, col_end));
    }

    /// Mark the entire grid as dirty.
    pub fn mark_fully_dirty(&mut self) {
        self.fully_dirty = true;
        self.dirty_regions.clear();
    }

    /// Return dirty regions and clear the dirty state.
    pub fn take_dirty_regions(&mut self) -> Vec<(usize, usize, usize, usize)> {
        if self.fully_dirty {
            self.fully_dirty = false;
            self.dirty_regions.clear();
            return vec![(0, self.rows - 1, 0, self.cols - 1)];
        }
        std::mem::take(&mut self.dirty_regions)
    }

    /// Check if there are any dirty regions.
    pub fn is_dirty(&self) -> bool {
        self.fully_dirty || !self.dirty_regions.is_empty()
    }

    pub fn scrollback_len(&self) -> usize {
        self.scrollback.len()
    }

    pub fn visible_rows(&self) -> &[Vec<Cell>] {
        &self.visible
    }

    fn clamp_cursor(&mut self) {
        if self.cursor_row >= self.rows {
            self.cursor_row = self.rows.saturating_sub(1);
        }
        if self.cursor_col >= self.cols {
            self.cursor_col = self.cols.saturating_sub(1);
        }
    }

    fn new_line(&mut self) {
        self.cursor_col = 0;
        self.cursor_row += 1;
        if self.cursor_row >= self.rows {
            self.scrollback.push(self.visible.remove(0));
            let row: Vec<Cell> = vec![Cell::new(' '); self.cols];
            self.visible.push(row);
            self.cursor_row = self.rows - 1;
            self.mark_fully_dirty();
        } else {
            self.mark_dirty(self.cursor_row, self.cursor_row, 0, self.cols - 1);
        }
    }

    fn carriage_return(&mut self) {
        self.cursor_col = 0;
        // Cursor move doesn't change cell content, but cursor position changed
        self.mark_dirty(self.cursor_row, self.cursor_row, 0, self.cols - 1);
    }

    fn erase_display(&mut self, mode: u8) {
        match mode {
            0 => {
                // From cursor to end of screen
                for r in self.cursor_row..self.rows {
                    let start = if r == self.cursor_row {
                        self.cursor_col
                    } else {
                        0
                    };
                    for cell in self.visible[r].iter_mut().skip(start) {
                        *cell = Cell::new(' ');
                    }
                }
                self.mark_dirty(
                    self.cursor_row,
                    self.rows - 1,
                    0,
                    self.cols.saturating_sub(1),
                );
            }
            1 => {
                // From beginning to cursor
                for r in 0..=self.cursor_row {
                    let end = if r == self.cursor_row {
                        self.cursor_col + 1
                    } else {
                        self.cols
                    };
                    for cell in self.visible[r].iter_mut().take(end) {
                        *cell = Cell::new(' ');
                    }
                }
                self.mark_dirty(0, self.cursor_row, 0, self.cols.saturating_sub(1));
            }
            2 => {
                // Whole screen
                for row in &mut self.visible {
                    for cell in row.iter_mut() {
                        *cell = Cell::new(' ');
                    }
                }
                self.mark_fully_dirty();
            }
            _ => {}
        }
    }

    fn erase_line(&mut self, mode: u8) {
        let row = self.cursor_row;
        match mode {
            0 => {
                // From cursor to end of line
                for cell in self.visible[row].iter_mut().skip(self.cursor_col) {
                    *cell = Cell::new(' ');
                }
                self.mark_dirty(row, row, self.cursor_col, self.cols.saturating_sub(1));
            }
            1 => {
                // From beginning to cursor
                for cell in self.visible[row].iter_mut().take(self.cursor_col + 1) {
                    *cell = Cell::new(' ');
                }
                self.mark_dirty(
                    row,
                    row,
                    0,
                    self.cursor_col.min(self.cols.saturating_sub(1)),
                );
            }
            2 => {
                // Whole line
                for cell in self.visible[row].iter_mut() {
                    *cell = Cell::new(' ');
                }
                self.mark_dirty(row, row, 0, self.cols.saturating_sub(1));
            }
            _ => {}
        }
    }

    fn param_first(params: &Params) -> u16 {
        params
            .iter()
            .next()
            .map(|p| p.first().copied().unwrap_or(0))
            .unwrap_or(0)
    }

    fn param_nth(params: &Params, n: usize) -> u16 {
        params
            .iter()
            .nth(n)
            .map(|p| p.first().copied().unwrap_or(0))
            .unwrap_or(0)
    }
}

/// The terminal emulator: VT parser + grid.
#[allow(dead_code)]
pub struct Terminal {
    parser: vte::Parser,
    grid: Grid,
    dirty: AtomicBool,
}

impl Terminal {
    pub fn new(rows: usize, cols: usize) -> Self {
        Self {
            parser: vte::Parser::new(),
            grid: Grid::new(rows, cols),
            dirty: AtomicBool::new(true),
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.grid, bytes);
        self.dirty.store(true, Ordering::SeqCst);
    }

    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    pub fn grid_mut(&mut self) -> &mut Grid {
        &mut self.grid
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty.load(Ordering::SeqCst)
    }

    pub fn mark_clean(&mut self) {
        self.dirty.store(false, Ordering::SeqCst);
    }

    pub fn resize(&mut self, rows: usize, cols: usize) {
        let mut new_visible: Vec<Vec<Cell>> = Vec::with_capacity(rows);
        for r in 0..rows {
            let mut row: Vec<Cell> = Vec::with_capacity(cols);
            if r < self.grid.visible.len() {
                for cell in self.grid.visible[r].iter().take(cols) {
                    row.push(cell.clone());
                }
            }
            while row.len() < cols {
                row.push(Cell::new(' '));
            }
            new_visible.push(row);
        }
        self.grid.visible = new_visible;
        self.grid.rows = rows;
        self.grid.cols = cols;
        self.grid.clamp_cursor();
        self.grid.mark_fully_dirty();
        self.dirty.store(true, Ordering::SeqCst);
    }
}

impl Default for Terminal {
    fn default() -> Self {
        Self::new(24, 80)
    }
}

// Implement vte::Perform for Grid so the VT parser can drive it.
impl Perform for Grid {
    fn print(&mut self, c: char) {
        let width = c.width().unwrap_or(0);
        if width == 0 {
            return;
        }

        if width > 1 && self.cursor_col + 1 < self.cols {
            // Wide character: occupy this cell and mark next as continuation
            self.visible[self.cursor_row][self.cursor_col] = Cell {
                ch: c,
                fg: self.attrs.fg,
                bg: self.attrs.bg,
                bold: self.attrs.bold,
                underline: self.attrs.underline,
                blink: self.attrs.blink,
                reverse: self.attrs.reverse,
                dim: self.attrs.dim,
                italic: self.attrs.italic,
            };
            self.cursor_col += 1;
            self.visible[self.cursor_row][self.cursor_col] = Cell::new(' ');
            self.cursor_col += 1;
            let end_col = self.cursor_col.min(self.cols - 1);
            self.mark_dirty(
                self.cursor_row,
                self.cursor_row,
                self.cursor_col.saturating_sub(2),
                end_col,
            );
        } else {
            self.visible[self.cursor_row][self.cursor_col] = Cell {
                ch: c,
                fg: self.attrs.fg,
                bg: self.attrs.bg,
                bold: self.attrs.bold,
                underline: self.attrs.underline,
                blink: self.attrs.blink,
                reverse: self.attrs.reverse,
                dim: self.attrs.dim,
                italic: self.attrs.italic,
            };
            let col = self.cursor_col;
            self.cursor_col += 1;
            self.mark_dirty(self.cursor_row, self.cursor_row, col, col);
        }

        if self.cursor_col >= self.cols {
            self.cursor_col = 0;
            self.cursor_row += 1;
            if self.cursor_row >= self.rows {
                self.scrollback.push(self.visible.remove(0));
                let row: Vec<Cell> = vec![Cell::new(' '); self.cols];
                self.visible.push(row);
                self.cursor_row = self.rows - 1;
                self.mark_fully_dirty();
            } else {
                self.mark_dirty(self.cursor_row, self.cursor_row, 0, self.cols - 1);
            }
        }
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            0x07 => {} // BEL - ignore
            0x08 => {
                // BACKSPACE
                if self.cursor_col > 0 {
                    self.cursor_col -= 1;
                }
            }
            0x0A => {
                // LINE FEED
                self.new_line();
            }
            0x0D => {
                // CARRIAGE RETURN
                self.carriage_return();
            }
            0x09 => {
                // TAB - advance to next tab stop (simplified: 8 spaces)
                self.cursor_col = (self.cursor_col + 8) & !7;
                if self.cursor_col >= self.cols {
                    self.cursor_col = 0;
                    self.new_line();
                }
            }
            _ => {}
        }
    }

    fn csi_dispatch(
        &mut self,
        params: &Params,
        _intermediates: &[u8],
        _ignore: bool,
        action: char,
    ) {
        let p1 = Grid::param_first(params);
        let p2 = Grid::param_nth(params, 1);

        match action {
            // Cursor movement
            'A' => {
                // CUU - Cursor Up
                let n = p1.max(1) as usize;
                self.cursor_row = self.cursor_row.saturating_sub(n);
            }
            'B' => {
                // CUD - Cursor Down
                let n = p1.max(1) as usize;
                self.cursor_row = (self.cursor_row + n).min(self.rows - 1);
            }
            'C' => {
                // CUF - Cursor Forward
                let n = p1.max(1) as usize;
                self.cursor_col = (self.cursor_col + n).min(self.cols - 1);
            }
            'D' => {
                // CUB - Cursor Backward
                let n = p1.max(1) as usize;
                self.cursor_col = self.cursor_col.saturating_sub(n);
            }
            'H' | 'f' => {
                // CUP/HVP - Cursor Position
                let row = p1.saturating_sub(1).min((self.rows - 1) as u16) as usize;
                let col = p2.saturating_sub(1).min((self.cols - 1) as u16) as usize;
                self.cursor_row = row;
                self.cursor_col = col;
            }
            'J' => {
                // ED - Erase Display
                self.erase_display(p1 as u8);
            }
            'K' => {
                // EL - Erase Line
                self.erase_line(p1 as u8);
            }
            'm' => {
                // SGR - Select Graphic Rendition
                if params.is_empty() {
                    self.attrs = Attrs::default();
                } else {
                    for n in 0..params.len() {
                        let p = params
                            .iter()
                            .nth(n)
                            .and_then(|p| p.first().copied())
                            .unwrap_or(0);
                        apply_sgr(&mut self.attrs, p);
                    }
                }
            }
            'c' => {
                // DA - Device Attributes (ignore)
            }
            'h' | 'l' => {
                // SET/RESET MODE (ignore for now)
            }
            _ => {}
        }
        self.clamp_cursor();
    }

    fn esc_dispatch(&mut self, _intermediates: &[u8], _ignore: bool, byte: u8) {
        match byte {
            b'c' => {
                // RIS - Reset to Initial State
                self.attrs = Attrs::default();
                self.cursor_row = 0;
                self.cursor_col = 0;
            }
            b'=' => {
                // DECKPAM - Keypad mode (ignore)
            }
            b'>' => {
                // DECKPNM - Normal keypad mode (ignore)
            }
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, _params: &[&[u8]], _bell_terminated: bool) {
        // OSC sequences (e.g. window title) - ignore
    }
}

#[allow(dead_code)]
fn apply_sgr(attrs: &mut Attrs, code: u16) {
    match code {
        0 => *attrs = Attrs::default(),
        1 => attrs.bold = true,
        2 => attrs.dim = true,
        3 => attrs.italic = true,
        4 => attrs.underline = true,
        5 => attrs.blink = true,
        7 => attrs.reverse = true,
        8 => attrs.hidden = true,
        21 => attrs.bold = false,
        22 => {
            attrs.bold = false;
            attrs.dim = false;
        }
        23 => attrs.italic = false,
        24 => attrs.underline = false,
        25 => attrs.blink = false,
        27 => attrs.reverse = false,
        28 => attrs.hidden = false,
        // Foreground colors (30-37, 90-97)
        n @ 30..=37 => {
            attrs.fg = Some(ANSI_COLORS[(n - 30) as usize]);
        }
        n @ 90..=97 => {
            attrs.fg = Some(ANSI_COLORS[8 + (n - 90) as usize]);
        }
        // Background colors (40-47, 100-107)
        n @ 40..=47 => {
            attrs.bg = Some(ANSI_COLORS[(n - 40) as usize]);
        }
        n @ 100..=107 => {
            attrs.bg = Some(ANSI_COLORS[8 + (n - 100) as usize]);
        }
        38 | 48 => {
            // Truecolor (24-bit) - simplified: only handle 38;2;r;g;b and 48;2;r;g;b
            // This requires consuming additional params, which is complex with the
            // current param iteration. Skip for now; fallback to default.
        }
        39 => attrs.fg = None,
        49 => attrs.bg = None,
        _ => {}
    }
}
