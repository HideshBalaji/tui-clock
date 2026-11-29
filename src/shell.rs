//! `tui-clock shell`: runs your shell inside tui-clock, the way tmux does, and
//! draws a clock over the top corner of the screen.
//!
//! The shell runs in a pseudo-terminal (`portable-pty`: ConPTY on Windows,
//! a Unix pty on macOS and Linux). Its output goes through a terminal emulator
//! (`vt100`), which ratatui draws (`tui-term`), and the clock is drawn on top.
//! Keys typed are turned back into terminal byte sequences for the shell.

use std::{
    error::Error,
    io::{self, Read, Write},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
};

use chrono::{DateTime, Local};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::{
        event::{
            self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent,
            KeyEventKind, KeyModifiers,
        },
        execute, terminal,
    },
    layout::Rect,
    style::Stylize,
    text::{Line, Text},
    widgets::{Clear, Paragraph},
};
use tui_term::widget::{Cursor, PseudoTerminal};

use crate::{
    clock,
    config::{Config, Corner},
};

/// Set in the shell's environment, so a nested `tui-clock shell` can tell.
pub const NESTED_ENV: &str = "TUI_CLOCK_SHELL";

/// Lines of shell output kept for scrolling back with Shift+PageUp.
const SCROLLBACK: usize = 10_000;

enum Msg {
    Output(Vec<u8>),
    Input(Event),
    Exited,
}

/// Runs the shell until it exits. Succeeds whenever the shell ran, whatever
/// its exit code, so `tui-clock shell && exit` fails only if tui-clock did.
pub fn run(config: &Config) -> Result<(), Box<dyn Error>> {
    let (cols, rows) = terminal::size()?;
    let pty = native_pty_system().openpty(pty_size(rows, cols))?;
    let mut child = pty.slave.spawn_command(shell_command(&config.shell))?;
    drop(pty.slave);
    let mut reader = pty.master.try_clone_reader()?;
    let mut writer = pty.master.take_writer()?;

    let (tx, rx) = mpsc::channel();
    let output_tx = tx.clone();
    thread::spawn(move || {
        let mut buf = [0; 16 * 1024];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if output_tx.send(Msg::Output(buf[..n].to_vec())).is_err() {
                break;
            }
        }
    });
    // On Windows the output pipe stays open after the shell exits, so watch
    // the process itself to know when to stop.
    let exit_tx = tx.clone();
    thread::spawn(move || {
        let _ = child.wait();
        let _ = exit_tx.send(Msg::Exited);
    });
    thread::spawn(move || {
        while let Ok(event) = event::read() {
            if tx.send(Msg::Input(event)).is_err() {
                break;
            }
        }
    });

    let mut session = Session {
        parser: vt100::Parser::new(rows, cols, SCROLLBACK),
        master: pty.master,
        writer: &mut writer,
        config,
    };
    let mut terminal = ratatui::init();
    let _ = execute!(io::stdout(), EnableBracketedPaste);
    let result = session.run(&mut terminal, &rx);
    let _ = execute!(io::stdout(), DisableBracketedPaste);
    ratatui::restore();
    result
}

struct Session<'a> {
    parser: vt100::Parser,
    master: Box<dyn MasterPty + Send>,
    writer: &'a mut Box<dyn Write + Send>,
    config: &'a Config,
}

impl Session<'_> {
    fn run(
        &mut self,
        terminal: &mut DefaultTerminal,
        rx: &mpsc::Receiver<Msg>,
    ) -> Result<(), Box<dyn Error>> {
        loop {
            terminal.draw(|frame| self.draw(frame))?;
            // Wake at least every 250ms so the clock ticks with no other activity.
            let first = match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(msg) => msg,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            };
            // Handle whatever else is already queued too, so a burst of output
            // costs one redraw instead of hundreds.
            for msg in std::iter::once(first).chain(rx.try_iter().take(512)) {
                match msg {
                    Msg::Output(bytes) => {
                        self.parser.process(&bytes);
                        let reply = replies(&bytes, self.parser.screen());
                        if !reply.is_empty() {
                            self.send(&reply)?;
                        }
                    }
                    Msg::Exited => return Ok(()),
                    Msg::Input(event) => self.handle_event(event)?,
                }
            }
        }
    }

    fn handle_event(&mut self, event: Event) -> io::Result<()> {
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                let screen = self.parser.screen();
                let page = usize::from(screen.size().0.max(2) / 2);
                let scrolled = screen.scrollback();
                if key.modifiers.contains(KeyModifiers::SHIFT) {
                    let to = match key.code {
                        KeyCode::PageUp => Some(scrolled + page),
                        KeyCode::PageDown => Some(scrolled.saturating_sub(page)),
                        _ => None,
                    };
                    if let Some(to) = to {
                        self.parser.screen_mut().set_scrollback(to);
                        return Ok(());
                    }
                }
                // Typing anything else jumps back to the live screen.
                self.parser.screen_mut().set_scrollback(0);
                if let Some(bytes) = key_bytes(key, self.parser.screen().application_cursor()) {
                    self.send(&bytes)?;
                }
            }
            Event::Paste(text) => {
                let text = text.replace("\r\n", "\r").replace('\n', "\r");
                let bytes = if self.parser.screen().bracketed_paste() {
                    format!("\x1b[200~{text}\x1b[201~")
                } else {
                    text
                };
                self.send(bytes.as_bytes())?;
            }
            Event::Resize(cols, rows) => {
                self.parser.screen_mut().set_size(rows, cols);
                self.master
                    .resize(pty_size(rows, cols))
                    .map_err(io::Error::other)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.writer.write_all(bytes)?;
        self.writer.flush()
    }

    fn draw(&self, frame: &mut Frame) {
        let screen = self.parser.screen();
        // Use the real terminal cursor rather than tui-term's drawn one, so it
        // keeps the user's cursor shape and blinking.
        let mut cursor = Cursor::default();
        cursor.hide();
        frame.render_widget(PseudoTerminal::new(screen).cursor(cursor), frame.area());
        if !screen.hide_cursor() && screen.scrollback() == 0 {
            let (row, col) = screen.cursor_position();
            frame.set_cursor_position((col, row));
        }
        draw_corner_clock(frame, self.config);
    }
}

/// What the corner shows, and the blank margin to leave around it.
fn corner_text(config: &Config, now: DateTime<Local>) -> (Text<'static>, u16) {
    let (time, am_pm) = clock::time_parts(config, now);
    let date = config
        .corner_show_date
        .then(|| now.format(&config.corner_date_format).to_string());

    if config.corner_big {
        let mut text = clock::big_text(&time, &config.pixel);
        let under: Vec<String> = date.into_iter().chain(am_pm).collect();
        if !under.is_empty() {
            text.lines
                .push(Line::from(under.join("  ")).right_aligned());
        }
        (text, 1)
    } else {
        let mut label = String::from(" ");
        if let Some(date) = date {
            label += &format!("{date}  ");
        }
        label += &time;
        if let Some(am_pm) = am_pm {
            label += &format!(" {am_pm}");
        }
        label.push(' ');
        (Text::from(label).reversed(), 0)
    }
}

fn draw_corner_clock(frame: &mut Frame, config: &Config) {
    let area = frame.area();
    let (text, pad) = corner_text(config, Local::now());

    // A blank margin of `pad` cells keeps shell text from touching big digits.
    let width = text.width() as u16 + 2 * pad;
    let height = text.height() as u16 + pad;
    let x = match config.corner {
        Corner::TopLeft => area.x,
        Corner::TopRight => area.right().saturating_sub(width),
    };
    let box_area = Rect::new(x, area.y, width, height).intersection(area);
    let text_area = Rect {
        x: box_area.x + pad,
        width: box_area.width.saturating_sub(2 * pad),
        ..box_area
    };

    frame.render_widget(Clear, box_area);
    frame.render_widget(Paragraph::new(text).fg(config.color()).bold(), text_area);
}

fn pty_size(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn shell_command(shell: &[String]) -> CommandBuilder {
    let mut cmd = match shell.split_first() {
        Some((program, args)) => {
            let mut cmd = CommandBuilder::new(program);
            cmd.args(args);
            cmd
        }
        None => default_shell(),
    };
    if let Ok(dir) = std::env::current_dir() {
        cmd.cwd(dir);
    }
    cmd.env(NESTED_ENV, "1");
    // Describe the emulator tui-clock actually provides, not the outer terminal.
    #[cfg(not(windows))]
    cmd.env("TERM", "xterm-256color");
    cmd
}

#[cfg(windows)]
fn default_shell() -> CommandBuilder {
    let on_path = |name: &str| {
        std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
    };
    // PowerShell 7 if it's installed, else the Windows PowerShell every Windows has.
    CommandBuilder::new(if on_path("pwsh.exe") {
        "pwsh.exe"
    } else {
        "powershell.exe"
    })
}

#[cfg(not(windows))]
fn default_shell() -> CommandBuilder {
    // $SHELL as a login shell, as macOS Terminal and most Linux terminals do.
    CommandBuilder::new_default_prog()
}

/// Answers the questions programs ask a terminal and wait for a reply to.
/// ConPTY on Windows asks where the cursor is as soon as it starts, and holds
/// back all output until it hears back.
fn replies(output: &[u8], screen: &vt100::Screen) -> Vec<u8> {
    let mut reply = Vec::new();
    let contains = |seq: &[u8]| output.windows(seq.len()).any(|w| w == seq);
    if contains(b"\x1b[6n") {
        let (row, col) = screen.cursor_position();
        reply.extend(format!("\x1b[{};{}R", row + 1, col + 1).into_bytes());
    }
    if contains(b"\x1b[c") || contains(b"\x1b[0c") {
        reply.extend(b"\x1b[?1;2c"); // "a VT100 with advanced video"
    }
    reply
}

/// The bytes a terminal sends for a key, in xterm's encoding.
fn key_bytes(key: KeyEvent, application_cursor: bool) -> Option<Vec<u8>> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    // xterm's modifier number: 1 + Shift(1) + Alt(2) + Ctrl(4).
    let m = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);

    let csi_letter = |letter: char| {
        if m > 1 {
            format!("\x1b[1;{m}{letter}")
        } else if application_cursor {
            format!("\x1bO{letter}")
        } else {
            format!("\x1b[{letter}")
        }
        .into_bytes()
    };
    let csi_tilde = |n: u8| {
        if m > 1 {
            format!("\x1b[{n};{m}~")
        } else {
            format!("\x1b[{n}~")
        }
        .into_bytes()
    };
    let alt_prefixed = |bytes: Vec<u8>| {
        if alt {
            [b"\x1b".as_slice(), &bytes].concat()
        } else {
            bytes
        }
    };

    let bytes = match key.code {
        // AltGr arrives as Ctrl+Alt on Windows, and types a plain character.
        KeyCode::Char(c) if ctrl && alt && !c.is_ascii_alphabetic() => c.to_string().into_bytes(),
        KeyCode::Char(c) => {
            let control = ctrl.then(|| control_byte(c)).flatten();
            alt_prefixed(control.map_or_else(|| c.to_string().into_bytes(), |b| vec![b]))
        }
        KeyCode::Enter => alt_prefixed(b"\r".to_vec()),
        KeyCode::Tab if shift => b"\x1b[Z".to_vec(),
        KeyCode::Tab => alt_prefixed(b"\t".to_vec()),
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Backspace => alt_prefixed(if ctrl { vec![0x08] } else { vec![0x7f] }),
        KeyCode::Esc => b"\x1b".to_vec(),
        KeyCode::Up => csi_letter('A'),
        KeyCode::Down => csi_letter('B'),
        KeyCode::Right => csi_letter('C'),
        KeyCode::Left => csi_letter('D'),
        KeyCode::Home => csi_letter('H'),
        KeyCode::End => csi_letter('F'),
        KeyCode::Insert => csi_tilde(2),
        KeyCode::Delete => csi_tilde(3),
        KeyCode::PageUp => csi_tilde(5),
        KeyCode::PageDown => csi_tilde(6),
        KeyCode::F(n @ 1..=4) => {
            let letter = ['P', 'Q', 'R', 'S'][usize::from(n - 1)];
            if m > 1 {
                format!("\x1b[1;{m}{letter}").into_bytes()
            } else {
                format!("\x1bO{letter}").into_bytes()
            }
        }
        KeyCode::F(n @ 5..=12) => csi_tilde([15, 17, 18, 19, 20, 21, 23, 24][usize::from(n - 5)]),
        _ => return None,
    };
    Some(bytes)
}

/// The control character Ctrl+`c` types, if it has one.
fn control_byte(c: char) -> Option<u8> {
    match c.to_ascii_lowercase() {
        c @ 'a'..='z' => Some(c as u8 - b'a' + 1),
        ' ' | '@' | '2' => Some(0),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '/' | '7' => Some(0x1f),
        '?' | '8' => Some(0x7f),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::time::Instant;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> Vec<u8> {
        key_bytes(KeyEvent::new(code, modifiers), false).unwrap()
    }

    #[test]
    fn encodes_keys_like_xterm() {
        use KeyCode::*;
        let none = KeyModifiers::NONE;
        let ctrl = KeyModifiers::CONTROL;
        let alt = KeyModifiers::ALT;
        assert_eq!(key(Char('a'), none), b"a");
        assert_eq!(key(Char('é'), none), "é".as_bytes());
        assert_eq!(key(Char('c'), ctrl), b"\x03");
        assert_eq!(key(Char('b'), alt), b"\x1bb");
        assert_eq!(key(Enter, none), b"\r");
        assert_eq!(key(Backspace, none), b"\x7f");
        assert_eq!(key(Up, none), b"\x1b[A");
        assert_eq!(key(Left, ctrl), b"\x1b[1;5D");
        assert_eq!(key(Delete, none), b"\x1b[3~");
        assert_eq!(key(PageUp, ctrl), b"\x1b[5;5~");
        assert_eq!(key(F(1), none), b"\x1bOP");
        assert_eq!(key(F(5), none), b"\x1b[15~");
        // AltGr+Q types '@' on a German keyboard.
        assert_eq!(key(Char('@'), ctrl | alt), b"@");
    }

    #[test]
    fn corner_shows_the_date_unless_turned_off() {
        let now = Local.with_ymd_and_hms(2026, 11, 29, 14, 5, 32).unwrap();
        let label = |config: &Config| corner_text(config, now).0.to_string();
        let mut config = Config::default();
        assert_eq!(label(&config), " Sun 29 Nov  14:05:32 ");
        config.corner_show_date = false;
        assert_eq!(label(&config), " 14:05:32 ");
        config.twelve_hour = true;
        config.show_seconds = false;
        assert_eq!(label(&config), " 02:05 PM ");
        config.corner_show_date = true;
        config.corner_date_format = "%d/%m".into();
        assert_eq!(label(&config), " 29/11  02:05 PM ");
    }

    #[test]
    fn arrows_follow_application_cursor_mode() {
        let up = KeyEvent::new(KeyCode::Up, KeyModifiers::NONE);
        assert_eq!(key_bytes(up, true).unwrap(), b"\x1bOA");
    }

    #[test]
    fn answers_cursor_position_and_device_queries() {
        let mut parser = vt100::Parser::new(24, 80, 0);
        parser.process(b"hi");
        assert_eq!(replies(b"\x1b[6n", parser.screen()), b"\x1b[1;3R");
        assert_eq!(replies(b"\x1b[c", parser.screen()), b"\x1b[?1;2c");
        assert!(replies(b"plain output", parser.screen()).is_empty());
    }

    /// Runs a real command in a real pseudo-terminal and checks its output
    /// reaches the emulator.
    #[test]
    fn runs_a_command_in_a_pty() {
        let shell: Vec<String> = if cfg!(windows) {
            ["cmd.exe", "/c", "echo hello-from-pty"]
        } else {
            ["sh", "-c", "echo hello-from-pty"]
        }
        .map(String::from)
        .into();

        let pty = native_pty_system().openpty(pty_size(24, 80)).unwrap();
        let mut child = pty.slave.spawn_command(shell_command(&shell)).unwrap();
        drop(pty.slave);
        let mut reader = pty.master.try_clone_reader().unwrap();
        let mut writer = pty.master.take_writer().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut buf = [0; 4096];
            while let Ok(n @ 1..) = reader.read(&mut buf) {
                let _ = tx.send(buf[..n].to_vec());
            }
        });

        let mut parser = vt100::Parser::new(24, 80, 0);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !parser.screen().contents().contains("hello-from-pty") {
            assert!(
                Instant::now() < deadline,
                "no output: {:?}",
                parser.screen().contents()
            );
            if let Ok(bytes) = rx.recv_timeout(Duration::from_millis(100)) {
                parser.process(&bytes);
                let reply = replies(&bytes, parser.screen());
                writer.write_all(&reply).unwrap();
            }
        }
        child.wait().unwrap();
    }
}
