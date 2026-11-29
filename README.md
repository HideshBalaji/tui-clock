# tui-clock

## Install

Get the program with any one of these:

|                                                          |                                                                                                                                                             |
| -------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Homebrew** (macOS, Linux)                              | `brew install HideshBalaji/tap/tui-clock`                                                                                                                   |
| **Scoop** (Windows)                                      | `scoop bucket add tui-clock https://github.com/HideshBalaji/tui-clock`<br>`scoop install tui-clock`                                                         |
| **Cargo** (any platform, with [Rust](https://rustup.rs)) | `cargo install tui-clock`                                                                                                                                   |
| **Download**                                             | Get the file for your system from [Releases](https://github.com/HideshBalaji/tui-clock/releases), unpack it, and run `./tui-clock install` from that folder |

Then turn on the corner clock:

```
tui-clock install
```

From a checkout of this repo, `cargo run --release -- install` builds the program and installs it in one step.

`tui-clock install` makes every new terminal open with the clock in the corner, so you never start it by hand:

- It adds a short block to your shell's startup file, marked `# >>> tui-clock >>>`:
  - zsh: `~/.zshrc`
  - bash: `~/.bashrc` (`~/.bash_profile` on macOS)
  - fish: `~/.config/fish/config.fish`
  - PowerShell on Windows: your profile, for Windows PowerShell and for PowerShell 7 if you have it
- It creates your settings file.
- If a package manager installed the program, the block runs it by name, so upgrades keep working.
- Otherwise, if the program isn't in a folder on your `PATH`, it copies it to `~/.local/bin` (`%LOCALAPPDATA%\Programs\tui-clock` on Windows), and the block adds that folder to `PATH`.

The block only starts the clock in an interactive terminal. It never starts in scripts, and never inside itself. If the program has been removed, the block does nothing. If the clock can't start (for example, if your settings have a mistake), you get your normal shell and the error message. Running `tui-clock install` again updates the block instead of adding a second one.

On Windows, PowerShell must allow startup scripts. If its execution policy is `Restricted`, `install` says so and tells you the command to allow them.

## Uninstall

```
tui-clock uninstall
```

- It removes the block from every startup file it's in. A file left holding nothing else is deleted.
- It asks whether to delete your settings too. Use `tui-clock uninstall --purge` to delete them without asking.
- It removes the program if `install` copied it. On Windows that happens as soon as tui-clock stops running, so close any terminal still showing the clock.
- If a package manager installed it, finish with that one: `brew uninstall tui-clock`, `scoop uninstall tui-clock` or `cargo uninstall tui-clock`. `tui-clock uninstall` tells you which.

## Releasing (for maintainers)

1. Bump `version` in `Cargo.toml`, run `cargo build` so `Cargo.lock` follows, and commit.
2. Tag and push: `git tag v0.1.0` then `git push origin main v0.1.0`.
3. The [release workflow](.github/workflows/release.yml) does the rest:
   - builds for every platform and publishes a GitHub Release;
   - pushes the updated Homebrew formula to [HideshBalaji/homebrew-tap](https://github.com/HideshBalaji/homebrew-tap);
   - commits the updated Scoop manifest (`bucket/`) to `main`;
   - publishes the crate to crates.io.

### One-time setup

**Homebrew tap token.** The workflow pushes to `homebrew-tap` with a token stored as the `HOMEBREW_TAP_TOKEN` secret in this repo, since the workflow's built-in token can only write to this repo. To create or renew it:

1. GitHub → Settings → Developer settings → Fine-grained tokens → Generate new token.
2. Repository access: only `HideshBalaji/homebrew-tap`. Permissions: Contents → Read and write. Nothing else.
3. In this repo: Settings → Secrets and variables → Actions → `HOMEBREW_TAP_TOKEN` → paste the token. Never commit it.

The token expires on the date you chose, and GitHub emails you beforehand. If it expires, a release still publishes to GitHub Releases, Scoop and crates.io, but the last step, "Push the formula to the Homebrew tap", fails and Homebrew stays on the old version. Renew the token, then re-run the failed job from the Actions tab. The re-run skips anything already done.

**crates.io trusted publishing.** crates.io gives the workflow a short-lived token itself, so there's no crates.io token to store or renew. It's set up on crates.io under tui-clock → Settings → Trusted Publishing, trusting repository `HideshBalaji/tui-clock` with workflow `release.yml`. If you rename the workflow file, update it there too.

**Workflow security.** Jobs that compile code get read-only access, tokens are passed to git as headers rather than written to disk ([packaging/git-auth.sh](packaging/git-auth.sh)), and every action is pinned to an exact commit, with its version in a comment. Pinned actions don't update themselves. To update one, find the new release's commit on its GitHub page, then replace both the hash and the comment.

## Use

- `tui-clock` for a full-screen clock.
- `tui-clock shell` to use your shell as normal, with a clock in the top corner. `install` sets this up for every terminal.

`tui-clock shell` runs your shell inside tui-clock, the way tmux does, and draws the clock on top. While it runs:

- Shift+PageUp and Shift+PageDown scroll back through output. Any other key jumps back to the bottom. Some terminals use Shift+PageUp themselves, and then it won't reach tui-clock.
- The clock covers whatever is under it in that corner, including inside full-screen programs like vim.
- The mouse wheel doesn't scroll, and programs inside can't use the mouse.

## Keys (full-screen clock)

| Key                  | Does                                |
| -------------------- | ----------------------------------- |
| `c`                  | Next colour                         |
| `s`                  | Show or hide seconds                |
| `2`                  | Switch between 12- and 24-hour time |
| `d`                  | Show or hide the date               |
| `q`, `Esc`, `Ctrl+C` | Quit                                |

Changes made with these keys are saved to the config file when you quit.

## Config

The first run creates `config.toml`, with a comment on every setting:

- Windows: `%APPDATA%\tui-clock\config.toml`
- macOS: `~/Library/Application Support/tui-clock/config.toml`
- Linux: `~/.config/tui-clock/config.toml`

Set `TUI_CLOCK_CONFIG` to a file path to use a different file.

| Setting              | Default          | Notes                                                                                                                                                                  |
| -------------------- | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `color`              | `"cyan"`         | Colour of the clock, in both clocks: a name (`"green"`), a hex code (`"#ff8800"`) or a palette index (`"208"`). Key `c` cycles through colours                         |
| `twelve_hour`        | `false`          | 12-hour time with AM/PM instead of 24-hour time, in both clocks. Key `2` switches                                                                                      |
| `show_seconds`       | `true`           | Show seconds (`14:05:32`) or not (`14:05`), in both clocks. Key `s` switches                                                                                           |
| `show_date`          | `true`           | Show the date under the full-screen clock. Key `d` switches. The corner clock uses `corner_show_date` instead                                                          |
| `date_format`        | `"%A, %d %B %Y"` | How the full-screen date is written, e.g. `Sunday, 29 November 2026`, using [chrono's strftime codes](https://docs.rs/chrono/latest/chrono/format/strftime/index.html) |
| `pixel`              | `"██"`           | The character(s) each pixel of the big digits is drawn with. Two characters wide looks square in most terminals; try `"▓▓"` or `"##"`                                  |
| `show_help`          | `true`           | Show the key help line at the bottom of the full-screen clock                                                                                                          |
| `corner`             | `"top-right"`    | `"top-right"` or `"top-left"`, for `tui-clock shell`                                                                                                                   |
| `corner_big`         | `false`          | Big digits in the corner instead of one line                                                                                                                           |
| `corner_show_date`   | `true`           | Show the date before the time in the corner, e.g. `Sun 29 Nov  14:05:32`                                                                                               |
| `corner_date_format` | `"%a %d %b"`     | How the corner date is written, using the same codes as `date_format`                                                                                                  |
| `shell`              | `[]`             | The shell `tui-clock shell` runs, e.g. `["zsh"]` or `["pwsh", "-NoLogo"]`. Empty = `$SHELL` on macOS and Linux, PowerShell on Windows                                  |

The full-screen clock and the corner clock have separate date settings, so they can show the date differently.

A setting left out of the file uses its default. A misspelled setting or an invalid value stops the clock with an error that names the problem.
