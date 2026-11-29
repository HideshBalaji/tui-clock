//! The big digits, and the full-screen clock (`tui-clock` with no arguments).

use std::{io, time::Duration};

use chrono::{DateTime, Local};
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    layout::{Constraint, Layout},
    style::Stylize,
    text::{Line, Span, Text},
    widgets::Paragraph,
};

use crate::config::Config;

/// Colours the `c` key steps through.
const COLORS: [&str; 7] = ["cyan", "green", "yellow", "magenta", "red", "blue", "white"];

// 3x5 pixel font: '#' = filled. Index 10 is the colon.
const FONT: [[&str; 5]; 11] = [
    ["###", "# #", "# #", "# #", "###"], // 0
    ["  #", "  #", "  #", "  #", "  #"], // 1
    ["###", "  #", "###", "#  ", "###"], // 2
    ["###", "  #", "###", "  #", "###"], // 3
    ["# #", "# #", "###", "  #", "  #"], // 4
    ["###", "#  ", "###", "  #", "###"], // 5
    ["###", "#  ", "###", "# #", "###"], // 6
    ["###", "  #", "  #", "  #", "  #"], // 7
    ["###", "# #", "###", "# #", "###"], // 8
    ["###", "# #", "###", "  #", "###"], // 9
    [" ", "#", " ", "#", " "],           // :
];

fn glyph(c: char) -> &'static [&'static str; 5] {
    match c.to_digit(10) {
        Some(d) => &FONT[d as usize],
        None => &FONT[10],
    }
}

/// Turns "12:34:56" into 5 rows of big digits drawn with `pixel`.
pub fn big_text(time: &str, pixel: &str) -> Text<'static> {
    let blank = " ".repeat(Span::raw(pixel).width());
    let rows = (0..5).map(|row| {
        let parts: Vec<String> = time
            .chars()
            .map(|c| {
                glyph(c)[row]
                    .chars()
                    .map(|p| if p == '#' { pixel } else { blank.as_str() })
                    .collect()
            })
            .collect();
        Line::from(parts.join(&blank))
    });
    Text::from_iter(rows)
}

/// The time as the digits show it, plus "AM"/"PM" in 12-hour mode.
pub fn time_parts(config: &Config, now: DateTime<Local>) -> (String, Option<String>) {
    let format = match (config.twelve_hour, config.show_seconds) {
        (false, true) => "%H:%M:%S",
        (false, false) => "%H:%M",
        (true, true) => "%I:%M:%S",
        (true, false) => "%I:%M",
    };
    let am_pm = config.twelve_hour.then(|| now.format("%p").to_string());
    (now.format(format).to_string(), am_pm)
}

struct App {
    config: Config,
}

impl App {
    fn next_color(&mut self) {
        let current = COLORS.iter().position(|c| *c == self.config.color);
        let next = current.map_or(0, |i| (i + 1) % COLORS.len());
        self.config.color = COLORS[next].into();
    }

    /// Returns false when the user asked to quit.
    fn handle_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> bool {
        match code {
            KeyCode::Char('q') | KeyCode::Esc => return false,
            KeyCode::Char('c') if modifiers.contains(KeyModifiers::CONTROL) => return false,
            KeyCode::Char('c') => self.next_color(),
            KeyCode::Char('s') => self.config.show_seconds ^= true,
            KeyCode::Char('2') => self.config.twelve_hour ^= true,
            KeyCode::Char('d') => self.config.show_date ^= true,
            _ => {}
        }
        true
    }

    fn draw(&self, frame: &mut Frame) {
        let config = &self.config;
        let now = Local::now();
        let (time, am_pm) = time_parts(config, now);

        let mut info: Vec<String> = am_pm.into_iter().collect();
        if config.show_date {
            info.push(now.format(&config.date_format).to_string());
        }

        let [_, clock_area, _, info_area, _, help_area] = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(5),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(config.show_help as u16),
        ])
        .areas(frame.area());

        let clock = Paragraph::new(big_text(&time, &config.pixel))
            .centered()
            .fg(config.color());
        frame.render_widget(clock, clock_area);
        frame.render_widget(
            Paragraph::new(info.join("  ·  ")).centered().dim(),
            info_area,
        );

        if config.show_help {
            let help = "q quit   c colour   s seconds   2 12/24h   d date";
            frame.render_widget(Paragraph::new(help).centered().dark_gray(), help_area);
        }
    }

    fn run(&mut self, terminal: &mut DefaultTerminal) -> io::Result<()> {
        loop {
            terminal.draw(|frame| self.draw(frame))?;
            // Wait up to 250ms for a key, then redraw so the seconds tick.
            if event::poll(Duration::from_millis(250))?
                && let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
                && !self.handle_key(key.code, key.modifiers)
            {
                return Ok(());
            }
        }
    }
}

/// Runs the full-screen clock and returns the settings as the keys left them.
pub fn run(config: Config) -> io::Result<Config> {
    let mut app = App { config };
    let mut terminal = ratatui::init(); // switches to full-screen mode
    let result = app.run(&mut terminal);
    ratatui::restore(); // puts the terminal back to normal, even after an error
    result.map(|()| app.config)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &Text) -> Vec<String> {
        text.lines.iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn draws_digits_with_the_chosen_pixel() {
        assert_eq!(
            rows(&big_text("1:0", "#")),
            [
                "  #   ###",
                "  # # # #",
                "  #   # #",
                "  # # # #",
                "  #   ###"
            ]
        );
    }

    #[test]
    fn wide_pixels_get_wide_blanks() {
        let text = big_text("1", "██");
        assert_eq!(rows(&text)[0], "    ██");
    }

    #[test]
    fn time_follows_the_settings() {
        let now = Local::now();
        let mut config = Config {
            show_seconds: false,
            ..Config::default()
        };
        assert_eq!(
            time_parts(&config, now),
            (now.format("%H:%M").to_string(), None)
        );
        config.twelve_hour = true;
        assert!(time_parts(&config, now).1.is_some());
    }

    #[test]
    fn color_key_cycles_and_wraps() {
        let mut app = App {
            config: Config {
                color: "white".into(),
                ..Config::default()
            },
        };
        app.handle_key(KeyCode::Char('c'), KeyModifiers::NONE);
        assert_eq!(app.config.color, "cyan");
        app.config.color = "#123456".into(); // a custom colour jumps to the start
        app.handle_key(KeyCode::Char('c'), KeyModifiers::NONE);
        assert_eq!(app.config.color, "cyan");
    }

    #[test]
    fn ctrl_c_quits_but_c_does_not() {
        let mut app = App {
            config: Config::default(),
        };
        assert!(app.handle_key(KeyCode::Char('c'), KeyModifiers::NONE));
        assert!(!app.handle_key(KeyCode::Char('c'), KeyModifiers::CONTROL));
    }
}
