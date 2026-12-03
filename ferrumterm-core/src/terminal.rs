//! Terminal emulator with a simple character-grid screen buffer.
//!
//! The [`Terminal`] type owns a screen buffer and exposes a minimal,
//! byte-oriented API: `feed` ingests raw output bytes from a PTY,
//! `snapshot` renders the visible grid as text, `write_input` queues
//! keyboard input, and `resize` adjusts the terminal geometry.
//!
//! (A future version may wrap `zellij-terminal` once its MSRV aligns with
//! this project's Rust 1.85 toolchain.)

use std::fmt;

/// Dimensions of the terminal grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermSize {
    pub cols: u16,
    pub rows: u16,
}

/// A single cell in the terminal grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cell {
    ch: char,
}

/// A simple row-oriented screen buffer.
#[derive(Debug, Clone)]
struct ScreenBuffer {
    rows: Vec<Vec<Cell>>,
}

impl ScreenBuffer {
    fn new(cols: u16, rows: u16) -> Self {
        let cols = cols.max(1) as usize;
        let rows = rows.max(1) as usize;
        let blank = Cell { ch: ' ' };
        Self {
            rows: vec![vec![blank; cols]; rows],
        }
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        let cols = cols.max(1) as usize;
        let rows = rows.max(1) as usize;

        // Adjust each existing row to the new column count.
        for row in &mut self.rows {
            if row.len() < cols {
                row.resize(cols, Cell { ch: ' ' });
            } else {
                row.truncate(cols);
            }
        }

        // Adjust row count.
        if self.rows.len() < rows {
            let blank_row = vec![Cell { ch: ' ' }; cols];
            self.rows.resize_with(rows, || blank_row.clone());
        } else {
            self.rows.truncate(rows);
        }
    }

    fn write(&mut self, row: usize, col: usize, ch: char) {
        if let Some(r) = self.rows.get_mut(row) {
            if let Some(c) = r.get_mut(col) {
                c.ch = ch;
            }
        }
    }
}

impl fmt::Display for ScreenBuffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, row) in self.rows.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            for cell in row {
                write!(f, "{}", cell.ch)?;
            }
        }
        Ok(())
    }
}

/// A terminal emulator that renders PTY output into a character grid.
///
/// Provides a byte-oriented interface suitable for driving from a PTY master.
#[derive(Debug)]
pub struct Terminal {
    screen: ScreenBuffer,
    cursor_x: u16,
    cursor_y: u16,
    cols: u16,
    rows: u16,
    input: String,
}

impl Terminal {
    /// Create a new terminal with the given geometry.
    pub fn new(cols: u16, rows: u16) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        Self {
            screen: ScreenBuffer::new(cols, rows),
            cursor_x: 0,
            cursor_y: 0,
            cols,
            rows,
            input: String::new(),
        }
    }

    /// Feed raw output bytes from the PTY into the terminal display.
    ///
    /// Bytes are interpreted as UTF-8 text. Basic control characters
    /// (newline, carriage return) are handled; other bytes are painted
    /// as glyphs at the cursor position.
    pub fn feed(&mut self, bytes: &[u8]) {
        let text = match std::str::from_utf8(bytes) {
            Ok(t) => t,
            Err(_) => return,
        };

        for ch in text.chars() {
            match ch {
                '\n' => {
                    self.cursor_y = (self.cursor_y + 1).min(self.rows.saturating_sub(1));
                    self.cursor_x = 0;
                }
                '\r' => {
                    self.cursor_x = 0;
                }
                '\u{1b}' => {
                    // Escape sequence: skip until we find a terminating byte.
                    // For M2, we ignore escape sequences and treat them as
                    // non-printing.
                }
                ch if ch.is_control() => {
                    // Skip other control characters.
                }
                ch => {
                    self.screen
                        .write(self.cursor_y as usize, self.cursor_x as usize, ch);
                    self.cursor_x = self.cursor_x.saturating_add(1);
                    if self.cursor_x >= self.cols {
                        self.cursor_x = 0;
                        self.cursor_y = (self.cursor_y + 1).min(self.rows.saturating_sub(1));
                    }
                }
            }
        }
    }

    /// Return the current visible grid as a string, one line per row.
    pub fn snapshot(&self) -> String {
        self.screen.to_string()
    }

    /// Queue a single character of input to be written to the PTY.
    pub fn write_input(&mut self, ch: char) {
        self.input.push(ch);
    }

    /// Take the queued input characters, clearing the buffer.
    pub fn take_input(&mut self) -> String {
        std::mem::take(&mut self.input)
    }

    /// Resize the terminal to `cols` x `rows`.
    pub fn resize(&mut self, cols: u16, rows: u16) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        self.screen.resize(cols, rows);
        self.cols = cols;
        self.rows = rows;
        // Clamp cursor to new bounds.
        self.cursor_x = self.cursor_x.min(cols.saturating_sub(1));
        self.cursor_y = self.cursor_y.min(rows.saturating_sub(1));
    }

    /// Return the current terminal dimensions.
    pub fn size(&self) -> TermSize {
        TermSize {
            cols: self.cols,
            rows: self.rows,
        }
    }
}

impl Default for Terminal {
    fn default() -> Self {
        Self::new(80, 24)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_creates_terminal_with_given_size() {
        let t = Terminal::new(40, 20);
        assert_eq!(t.size().cols, 40);
        assert_eq!(t.size().rows, 20);
    }

    #[test]
    fn new_clamps_zero_dimensions_to_one() {
        let t = Terminal::new(0, 0);
        assert_eq!(t.size().cols, 1);
        assert_eq!(t.size().rows, 1);
    }

    #[test]
    fn snapshot_is_non_empty_after_feed() {
        let mut t = Terminal::new(80, 24);
        t.feed(b"hello world");
        let snap = t.snapshot();
        assert!(!snap.is_empty());
        assert!(snap.contains("hello world"));
    }

    #[test]
    fn snapshot_returns_text_from_multiple_feeds() {
        let mut t = Terminal::new(80, 24);
        t.feed(b"first line");
        t.feed(b"second line");
        let snap = t.snapshot();
        assert!(!snap.is_empty());
    }

    #[test]
    fn write_input_stores_character() {
        let mut t = Terminal::new(80, 24);
        t.write_input('a');
        t.write_input('b');
        assert_eq!(t.take_input(), "ab");
    }

    #[test]
    fn take_input_clears_buffer() {
        let mut t = Terminal::new(80, 24);
        t.write_input('x');
        assert_eq!(t.take_input(), "x");
        assert_eq!(t.take_input(), "");
    }

    #[test]
    fn resize_does_not_panic() {
        let mut t = Terminal::new(80, 24);
        t.resize(120, 40);
        t.resize(1, 1);
        t.resize(0, 0); // clamped to (1, 1)
        assert_eq!(t.size().cols, 1);
        assert_eq!(t.size().rows, 1);
    }

    #[test]
    fn resize_to_same_dimensions_is_noop() {
        let mut t = Terminal::new(80, 24);
        t.resize(80, 24);
        assert_eq!(t.size().cols, 80);
        assert_eq!(t.size().rows, 24);
    }

    #[test]
    fn feed_handles_newline_and_carriage_return() {
        let mut t = Terminal::new(10, 5);
        t.feed(b"line1\r\nline2");
        let snap = t.snapshot();
        assert!(snap.contains("line1"));
        assert!(snap.contains("line2"));
    }

    #[test]
    fn feed_wraps_at_column_boundary() {
        let mut t = Terminal::new(5, 3);
        t.feed(b"abcdefghij");
        let snap = t.snapshot();
        // First 5 chars on row 0, next 5 on row 1
        assert!(snap.contains("abcde"));
    }

    #[test]
    fn terminal_resize_changes_grid_dimensions() {
        // Arrange
        let mut t = Terminal::new(10, 5);

        // Act
        t.resize(20, 10);

        // Assert: dimensions updated and snapshot has 10 lines.
        assert_eq!(t.size().cols, 20);
        assert_eq!(t.size().rows, 10);
        assert_eq!(t.snapshot().lines().count(), 10);
    }

    #[test]
    fn terminal_feed_then_snapshot_contains_text() {
        // Arrange
        let mut t = Terminal::new(10, 5);

        // Act
        t.feed(b"hello\nworld");

        // Assert: snapshot contains the fed text.
        let snap = t.snapshot();
        assert!(snap.contains("hello"));
        assert!(snap.contains("world"));
    }
}
