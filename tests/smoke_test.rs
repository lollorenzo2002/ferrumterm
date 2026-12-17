//! Smoke/integration tests (Step 6.5).
//!
//! Tests the full PTY → terminal emulation → UI rendering flow.

#![allow(dead_code)]

use ferrumterm::{is_newer_version, new_pty_session, Terminal};

#[test]
fn test_pty_spawn_and_output() {
    let mut pty = new_pty_session();
    assert!(pty
        .spawn(
            "echo",
            None,
            &[("TEST_VAR".to_string(), "hello".to_string())]
        )
        .is_ok());

    let _ = pty.resize(80, 24);

    let _ = pty.read_output();
    let _ = pty.write_input(b"\n");

    std::thread::sleep(std::time::Duration::from_millis(100));

    let _output = pty.read_output().unwrap();
}

#[test]
fn test_terminal_feed_and_grid() {
    let mut terminal = Terminal::new(24, 80);

    terminal.feed(b"Hello, World!\n");
    terminal.feed(b"\x1b[31m");
    terminal.feed(b"Red text\n");
    terminal.feed(b"\x1b[H");

    let (rows, cols, first_char) = {
        let grid = terminal.grid();
        let cell = grid.cell(0, 0).unwrap();
        (grid.rows(), grid.cols(), cell.ch)
    };
    assert_eq!(rows, 24);
    assert_eq!(cols, 80);
    assert_eq!(first_char, 'H');
}

#[test]
fn test_terminal_dirty_tracking() {
    let mut terminal = Terminal::new(24, 80);

    assert!(terminal.grid().is_dirty());

    let regions = terminal.grid_mut().take_dirty_regions();
    assert!(!regions.is_empty());

    assert!(!terminal.grid().is_dirty());

    terminal.feed(b"test\n");
    assert!(terminal.grid().is_dirty());

    let regions = terminal.grid_mut().take_dirty_regions();
    assert!(!regions.is_empty());
}

#[test]
fn test_terminal_escape_sequences() {
    let mut terminal = Terminal::new(24, 80);

    terminal.feed(b"\x1b[1;31m");
    terminal.feed(b"test");

    let (ch, bold, fg) = {
        let grid = terminal.grid();
        let cell = grid.cell(0, 0).unwrap();
        (cell.ch, cell.bold, cell.fg)
    };
    assert_eq!(ch, 't');
    assert!(bold);
    assert_eq!(fg, Some((0x80, 0x00, 0x00)));

    terminal.feed(b"\x1b[5;10H");
    let (cursor_row, cursor_col) = {
        let grid = terminal.grid();
        (grid.cursor_row, grid.cursor_col)
    };
    assert_eq!(cursor_row, 4);
    assert_eq!(cursor_col, 9);

    terminal.feed(b"\x1b[2J");
    assert!(terminal.grid().is_dirty());
}

#[test]
fn test_terminal_resize() {
    let mut terminal = Terminal::new(24, 80);
    terminal.feed(b"test content\n");

    terminal.resize(10, 40);
    let (rows, cols) = {
        let grid = terminal.grid();
        (grid.rows(), grid.cols())
    };
    assert_eq!(rows, 10);
    assert_eq!(cols, 40);

    terminal.resize(50, 120);
    let (rows, cols) = {
        let grid = terminal.grid();
        (grid.rows(), grid.cols())
    };
    assert_eq!(rows, 50);
    assert_eq!(cols, 120);
}

#[test]
fn test_updater_version_comparison() {
    assert!(is_newer_version("0.2.0", "0.1.0"));
    assert!(!is_newer_version("0.1.0", "0.2.0"));
    assert!(!is_newer_version("0.1.0", "0.1.0"));
}
