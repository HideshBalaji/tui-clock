# tui-clock
TUI clock built in Rust which can be customized to will.

Works on macOS, Linux and Windows.

## Install

You need [Rust](https://rustup.rs). Then:

```
cargo install --git https://github.com/HideshBalaji/tui-clock
tui-clock install
```

From a checkout of this repo, `cargo run --release -- install` does both steps.

`tui-clock install` makes every new terminal open with the clock in the corner, so you never start it by hand:

- It adds a short block to your shell's startup file, marked `# >>> tui-clock >>>`:
  - zsh: `~/.zshrc`
  - bash: `~/.bashrc` (`~/.bash_profile` on macOS)
  - fish: `~/.config/fish/config.fish`
  - PowerShell on Windows: your profile, for Windows PowerShell and for PowerShell 7 if you have it
- It creates your settings file.
- If the program isn't in a folder on your `PATH`, it copies it to `~/.local/bin` (`%LOCALAPPDATA%\Programs\tui-clock` on Windows), and the block adds that folder to `PATH`.

The block only starts the clock in an interactive terminal. It never starts in scripts, and never inside itself. If the clock can't start (for example, if your settings have a mistake), you get your normal shell and the error message. Running `tui-clock install` again updates the block instead of adding a second one.

On Windows, PowerShell must allow startup scripts. If its execution policy is `Restricted`, `install` says so and tells you the command to allow them.

## Uninstall

```
tui-clock uninstall
```

- It removes the block from every startup file it's in. A file left holding nothing else is deleted.
- It asks whether to delete your settings too. Use `tui-clock uninstall --purge` to delete them without asking.
- It removes the program if `install` copied it. On Windows that happens as soon as tui-clock stops running, so close any terminal still showing the clock.
- If you installed with `cargo install`, finish with `cargo uninstall tui-clock`.

## Use

- `tui-clock` for a full-screen clock.
- `tui-clock shell` to use your shell as normal, with a clock in the top corner. `install` sets this up for every terminal.

`tui-clock shell` runs your shell inside tui-clock, the way tmux does, and draws the clock on top. While it runs:

- Shift+PageUp and Shift+PageDown scroll back through output. Any other key jumps back to the bottom. Some terminals use Shift+PageUp themselves, and then it won't reach tui-clock.
- The clock covers whatever is under it in that corner, including inside full-screen programs like vim.
- The mouse wheel doesn't scroll, and programs inside can't use the mouse.

## Keys (full-screen clock)

| Key | Does |
|---|---|
| `c` | Next colour |
| `s` | Show or hide seconds |
| `2` | Switch between 12- and 24-hour time |
| `d` | Show or hide the date |
| `q`, `Esc`, `Ctrl+C` | Quit |

Changes made with these keys are saved to the config file when you quit.

## Config

The first run creates `config.toml`, with a comment on every setting:

- Windows: `%APPDATA%\tui-clock\config.toml`
- macOS: `~/Library/Application Support/tui-clock/config.toml`
- Linux: `~/.config/tui-clock/config.toml`

Set `TUI_CLOCK_CONFIG` to a file path to use a different file.

| Setting | Default | Notes |
|---|---|---|
| `color` | `"cyan"` | A name, a hex code (`"#ff8800"`) or a palette index (`"208"`) |
| `twelve_hour` | `false` | 12-hour time with AM/PM |
| `show_seconds` | `true` | |
| `show_date` | `true` | |
| `date_format` | `"%A, %d %B %Y"` | [chrono strftime codes](https://docs.rs/chrono/latest/chrono/format/strftime/index.html) |
| `pixel` | `"██"` | The character(s) each digit pixel is drawn with |
| `show_help` | `true` | The key help line at the bottom |
| `corner` | `"top-right"` | `"top-right"` or `"top-left"`, for `tui-clock shell` |
| `corner_big` | `false` | Big digits in the corner instead of one line |
| `corner_show_date` | `true` | Show the date before the time in the corner, e.g. ` Sun 29 Nov  14:05:32 ` |
| `corner_date_format` | `"%a %d %b"` | How the corner date is written, using the same codes as `date_format` |
| `shell` | `[]` | The shell to run, e.g. `["zsh"]` or `["pwsh", "-NoLogo"]`. Empty = `$SHELL` on macOS and Linux, PowerShell on Windows |

The corner clock also uses `color`, `twelve_hour`, `show_seconds` and, for big digits, `pixel`. `show_date` and `date_format` only affect the full-screen clock, so the two clocks can show the date differently.

A setting left out of the file uses its default. A misspelled setting or an invalid value stops the clock with an error that names the problem.
