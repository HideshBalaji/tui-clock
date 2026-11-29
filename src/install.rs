//! `tui-clock install` and `tui-clock uninstall`.
//!
//! `install` puts the program somewhere stable and adds a short block to your
//! shell's startup file, so every new terminal opens inside `tui-clock shell`.
//! `uninstall` takes the block out again, offers to delete your settings, and
//! removes the program.

use std::{
    env,
    error::Error,
    fs,
    io::{self, BufRead, IsTerminal, Write},
    path::{Path, PathBuf},
};

const BEGIN: &str = "# >>> tui-clock >>>";
const END: &str = "# <<< tui-clock <<<";
const NOTE: &str = "# Added by `tui-clock install`. Remove it with `tui-clock uninstall`.";

// Each platform writes only its own shells' startup files.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// bash and zsh
    Posix,
    Fish,
    PowerShell,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StartupFile {
    pub path: PathBuf,
    pub kind: Kind,
}

/// Where everything lives. `detect` finds the real places; tests use temp folders.
pub struct Places {
    /// Where the program is copied when it isn't already in a folder on PATH.
    pub install_dir: PathBuf,
    /// The startup files `install` writes to.
    pub startup: Vec<StartupFile>,
    /// Every startup file `uninstall` checks, including other shells' files.
    pub all_startup: Vec<StartupFile>,
    pub settings_dir: Option<PathBuf>,
    pub cargo_bin: Option<PathBuf>,
}

fn exe_name() -> &'static str {
    if cfg!(windows) {
        "tui-clock.exe"
    } else {
        "tui-clock"
    }
}

impl Places {
    pub fn detect() -> Result<Self, Box<dyn Error>> {
        let home = dirs::home_dir().ok_or("couldn't find your home folder")?;
        let cargo_bin = env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".cargo"))
            .join("bin");
        let (install_dir, startup, all_startup) = platform_places(&home)?;
        Ok(Self {
            install_dir,
            startup,
            all_startup,
            settings_dir: crate::config::standard_dir(),
            cargo_bin: Some(cargo_bin),
        })
    }
}

#[cfg(not(windows))]
type PlatformPlaces = (PathBuf, Vec<StartupFile>, Vec<StartupFile>);

#[cfg(not(windows))]
fn platform_places(home: &Path) -> Result<PlatformPlaces, Box<dyn Error>> {
    let file = |path: &str, kind| StartupFile {
        path: home.join(path),
        kind,
    };
    let all = vec![
        file(".zshrc", Kind::Posix),
        file(".bashrc", Kind::Posix),
        file(".bash_profile", Kind::Posix),
        file(".config/fish/config.fish", Kind::Fish),
    ];
    let shell = env::var("SHELL").unwrap_or_default();
    let name = Path::new(&shell)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let startup = match name {
        "zsh" => vec![file(".zshrc", Kind::Posix)],
        // macOS terminals start bash as a login shell, which reads .bash_profile.
        "bash" if cfg!(target_os = "macos") => vec![file(".bash_profile", Kind::Posix)],
        "bash" => vec![file(".bashrc", Kind::Posix)],
        "fish" => vec![file(".config/fish/config.fish", Kind::Fish)],
        _ => Vec::new(), // `install` explains
    };
    Ok((home.join(".local").join("bin"), startup, all))
}

#[cfg(windows)]
type PlatformPlaces = (PathBuf, Vec<StartupFile>, Vec<StartupFile>);

#[cfg(windows)]
fn platform_places(_home: &Path) -> Result<PlatformPlaces, Box<dyn Error>> {
    // Documents may be redirected (to OneDrive, say); ask Windows where it is.
    let documents = dirs::document_dir().ok_or("couldn't find your Documents folder")?;
    let install_dir = dirs::data_local_dir()
        .ok_or("couldn't find your AppData\\Local folder")?
        .join("Programs")
        .join("tui-clock");

    let mut startup = Vec::new();
    let mut all = Vec::new();
    // Windows PowerShell 5.1 and PowerShell 7 each have their own profile.
    for (program, folder) in [
        ("powershell.exe", "WindowsPowerShell"),
        ("pwsh.exe", "PowerShell"),
    ] {
        let file = StartupFile {
            path: documents
                .join(folder)
                .join("Microsoft.PowerShell_profile.ps1"),
            kind: Kind::PowerShell,
        };
        all.push(file.clone());
        let Some(policy) = execution_policy(program) else {
            continue; // not installed
        };
        if matches!(policy.as_str(), "Restricted" | "AllSigned") {
            println!(
                "Skipping {program}: its execution policy is {policy}, so it won't run startup files.\n  \
                 To allow them, run this in {program} and then `tui-clock install` again:\n  \
                 Set-ExecutionPolicy -Scope CurrentUser RemoteSigned"
            );
            continue;
        }
        startup.push(file);
    }
    Ok((install_dir, startup, all))
}

#[cfg(windows)]
fn execution_policy(program: &str) -> Option<String> {
    let output = std::process::Command::new(program)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-ExecutionPolicy",
        ])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub fn same_dir(a: &Path, b: &Path) -> bool {
    let clean = |p: &Path| {
        let s = p.to_string_lossy();
        let s = s.trim_end_matches(['/', '\\']);
        if cfg!(windows) {
            s.to_lowercase()
        } else {
            s.to_string()
        }
    };
    clean(a) == clean(b)
}

pub fn on_path(dir: &Path) -> bool {
    env::var_os("PATH").is_some_and(|path| env::split_paths(&path).any(|p| same_dir(&p, dir)))
}

// ---- install ----

pub fn install(
    places: &Places,
    current_exe: &Path,
    on_path: impl Fn(&Path) -> bool,
) -> Result<(), Box<dyn Error>> {
    if places.startup.is_empty() {
        return Err(if cfg!(windows) {
            "no PowerShell here will run startup files, so there's nowhere to add the clock"
                .to_string()
        } else {
            format!(
                "your shell is {:?}; tui-clock can start with zsh, bash and fish",
                env::var("SHELL").unwrap_or_default()
            )
        }
        .into());
    }
    let current_dir = current_exe.parent().unwrap_or(Path::new(""));
    let (program, add_to_path) = if on_path(current_dir)
        || package_manager(current_exe, places.cargo_bin.as_deref()).is_some()
    {
        // A package manager (or you) put it on PATH. Run it by name, since
        // its real location can change with every upgrade.
        (Program::OnPath, None)
    } else {
        let dest = places.install_dir.join(exe_name());
        place_program(current_exe, &dest)?;
        println!("Installed the program to {}", dest.display());
        let dir = places.install_dir.as_path();
        (Program::At(dest.clone()), (!on_path(dir)).then_some(dir))
    };

    for file in &places.startup {
        let text = fs::read_to_string(&file.path).unwrap_or_default();
        let new = with_block(&text, &block(file.kind, &program, add_to_path));
        if let Some(dir) = file.path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(&file.path, new)?;
        println!("Added the clock to {}", file.path.display());
    }
    Ok(())
}

/// How the startup block finds the program.
#[derive(Debug, Clone, PartialEq)]
enum Program {
    /// By name, through PATH.
    OnPath,
    /// At this exact path.
    At(PathBuf),
}

/// The command that removes the program, if a package manager installed it.
fn package_manager(exe: &Path, cargo_bin: Option<&Path>) -> Option<&'static str> {
    let path = exe.to_string_lossy().to_lowercase().replace('\\', "/");
    let dir = exe.parent().unwrap_or(Path::new(""));
    if path.contains("/cellar/") || path.contains("/homebrew/") || path.contains("/linuxbrew/") {
        Some("brew uninstall tui-clock")
    } else if path.contains("/scoop/apps/") {
        Some("scoop uninstall tui-clock")
    } else if path.contains("/.cargo/bin/") || cargo_bin.is_some_and(|bin| same_dir(bin, dir)) {
        Some("cargo uninstall tui-clock")
    } else {
        None
    }
}

/// Copies the program into place. Works even while an older copy is running:
/// on Windows a running program can't be overwritten but can be renamed.
fn place_program(from: &Path, to: &Path) -> io::Result<()> {
    if from == to {
        return Ok(());
    }
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    let new = to.with_extension("new");
    fs::copy(from, &new)?;
    if cfg!(windows) && to.exists() {
        let old = to.with_extension("old");
        let _ = fs::remove_file(&old);
        if fs::remove_file(to).is_err() {
            fs::rename(to, &old)?;
        }
    }
    fs::rename(&new, to)
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn fish_quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', r"\\").replace('\'', r"\'"))
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// The lines added to a startup file. They start the clock only in an
/// interactive terminal, never in scripts, and never inside itself. They also
/// check the program is still there, so a block left behind after a package
/// manager removed tui-clock does nothing instead of printing an error.
fn block(kind: Kind, program: &Program, add_to_path: Option<&Path>) -> String {
    let path_string = |dir: &Path| dir.to_string_lossy().to_string();
    let mut lines = vec![BEGIN.to_string(), NOTE.to_string()];
    match kind {
        Kind::Posix => {
            if let Some(dir) = add_to_path {
                lines.push(format!(
                    "export PATH={}:\"$PATH\"",
                    sh_quote(&path_string(dir))
                ));
            }
            let (exists, run) = match program {
                Program::OnPath => (
                    "command -v tui-clock >/dev/null 2>&1".to_string(),
                    "tui-clock".to_string(),
                ),
                Program::At(exe) => {
                    let exe = sh_quote(&path_string(exe));
                    (format!("[ -x {exe} ]"), exe)
                }
            };
            lines.extend([
                "case $- in *i*)".to_string(),
                format!(
                    "  if [ -z \"$TUI_CLOCK_SHELL\" ] && [ -t 0 ] && [ -t 1 ] && {exists}; then"
                ),
                format!("    {run} shell && exit"),
                "  fi ;;".to_string(),
                "esac".to_string(),
            ]);
        }
        Kind::Fish => {
            if let Some(dir) = add_to_path {
                lines.push(format!(
                    "set -gx PATH {} $PATH",
                    fish_quote(&path_string(dir))
                ));
            }
            let (exists, run) = match program {
                Program::OnPath => ("command -q tui-clock".to_string(), "tui-clock".to_string()),
                Program::At(exe) => {
                    let exe = fish_quote(&path_string(exe));
                    (format!("test -x {exe}"), exe)
                }
            };
            lines.extend([
                format!(
                    "if status is-interactive; and not set -q TUI_CLOCK_SHELL; \
                     and test -t 0; and test -t 1; and {exists}"
                ),
                format!("    {run} shell; and exit"),
                "end".to_string(),
            ]);
        }
        Kind::PowerShell => {
            if let Some(dir) = add_to_path {
                let dir = ps_quote(&format!("{};", path_string(dir)));
                lines.push(format!("$env:Path = {dir} + $env:Path"));
            }
            let (exists, run) = match program {
                Program::OnPath => (
                    "(Get-Command tui-clock -CommandType Application -ErrorAction SilentlyContinue)"
                        .to_string(),
                    "tui-clock".to_string(),
                ),
                Program::At(exe) => {
                    let exe = ps_quote(&path_string(exe));
                    (format!("(Test-Path -LiteralPath {exe})"), exe)
                }
            };
            // Skip `powershell -Command ...`, `-File ...` and friends: those are scripts.
            let script_flags = "'^[-/](c|command|f|file|e|ec|encodedcommand|noni|noninteractive)$'";
            lines.extend([
                "if (-not $env:TUI_CLOCK_SHELL -and $Host.Name -eq 'ConsoleHost' -and".to_string(),
                "    -not [Console]::IsInputRedirected -and -not [Console]::IsOutputRedirected -and"
                    .to_string(),
                format!(
                    "    -not ([Environment]::GetCommandLineArgs() -match {script_flags}) -and"
                ),
                format!("    {exists}) {{"),
                format!("    & {run} shell"),
                "    if ($LASTEXITCODE -eq 0) { exit }".to_string(),
                "}".to_string(),
            ]);
        }
    }
    lines.push(END.to_string());
    lines.join(
        "
",
    )
}

/// Finds our block: the byte range from its first line through its last
/// line's newline.
fn block_range(text: &str) -> Option<(usize, usize)> {
    let start = text.find(BEGIN)?;
    let end = start + text[start..].find(END)? + END.len();
    let end = if text[end..].starts_with("\r\n") {
        end + 2
    } else if text[end..].starts_with('\n') {
        end + 1
    } else {
        end
    };
    Some((start, end))
}

/// `text` with our block added, or replaced if it's already there.
fn with_block(text: &str, block: &str) -> String {
    if let Some((start, end)) = block_range(text) {
        return format!("{}{block}\n{}", &text[..start], &text[end..]);
    }
    let mut out = text.to_string();
    if !out.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    out.push_str(block);
    out.push('\n');
    out
}

/// `text` with our block taken out, or `None` if it isn't there.
fn without_block(text: &str) -> Option<String> {
    let (start, end) = block_range(text)?;
    // Drop the blank line `with_block` put before the block, too.
    let before = &text[..start];
    let before = before
        .strip_suffix("\r\n\r\n")
        .map(|b| format!("{b}\r\n"))
        .or_else(|| before.strip_suffix("\n\n").map(|b| format!("{b}\n")))
        .unwrap_or_else(|| before.to_string());
    Some(before + &text[end..])
}

// ---- uninstall ----

pub fn uninstall(
    places: &Places,
    current_exe: &Path,
    delete_settings: impl FnOnce(&Path) -> io::Result<bool>,
) -> Result<(), Box<dyn Error>> {
    let mut removed_any = false;
    for file in &places.all_startup {
        let Ok(text) = fs::read_to_string(&file.path) else {
            continue;
        };
        let Some(rest) = without_block(&text) else {
            continue;
        };
        if rest.trim().is_empty() {
            fs::remove_file(&file.path)?; // nothing left but our block
        } else {
            fs::write(&file.path, rest)?;
        }
        println!("Removed the clock from {}", file.path.display());
        removed_any = true;
    }
    if !removed_any {
        println!("The clock wasn't in any shell startup file.");
    }

    if let Some(dir) = &places.settings_dir
        && dir.exists()
        && delete_settings(dir)?
    {
        fs::remove_dir_all(dir)?;
        println!("Deleted your settings in {}", dir.display());
    }

    let ours = places.install_dir.join(exe_name());
    if ours.exists() {
        remove_program(&ours)?;
    }
    if current_exe != ours {
        if let Some(command) = package_manager(current_exe, places.cargo_bin.as_deref()) {
            println!("To remove the program itself, run: {command}");
        } else if !ours.exists() {
            println!(
                "The program you ran is still at {}. Delete it whenever you like.",
                current_exe.display()
            );
        }
    }
    Ok(())
}

/// Asks before deleting settings, since they may hold your customizations.
pub fn ask_delete_settings(purge: bool) -> impl FnOnce(&Path) -> io::Result<bool> {
    move |dir| {
        if purge {
            return Ok(true);
        }
        if !io::stdin().is_terminal() {
            return Ok(false);
        }
        print!("Also delete your settings in {}? [y/N] ", dir.display());
        io::stdout().flush()?;
        let mut answer = String::new();
        io::stdin().lock().read_line(&mut answer)?;
        Ok(matches!(answer.trim(), "y" | "Y" | "yes" | "Yes"))
    }
}

#[cfg(not(windows))]
fn remove_program(exe: &Path) -> io::Result<()> {
    // Unix lets you delete a program while it's running.
    fs::remove_file(exe)?;
    println!("Removed the program from {}", exe.display());
    Ok(())
}

#[cfg(windows)]
fn remove_program(exe: &Path) -> io::Result<()> {
    let dir = exe.parent().unwrap_or(Path::new(""));
    let _ = fs::remove_file(exe.with_extension("old"));
    if fs::remove_file(exe).is_ok() {
        let _ = fs::remove_dir(dir);
        println!("Removed the program from {}", exe.display());
        return Ok(());
    }
    // Windows won't delete a running program, and this one is running (it's
    // doing the uninstalling, and may be showing the clock too). Leave a
    // hidden PowerShell behind to delete it once every copy has stopped.
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = format!(
        "$p = {exe}; for ($i = 0; $i -lt 86400 -and (Test-Path -LiteralPath $p); $i++) {{ \
           Remove-Item -LiteralPath $p -Force -ErrorAction SilentlyContinue; \
           if (Test-Path -LiteralPath $p) {{ Start-Sleep -Seconds 1 }} }}; \
         Remove-Item -LiteralPath {dir} -Recurse -Force -ErrorAction SilentlyContinue",
        exe = ps_quote(&exe.to_string_lossy()),
        dir = ps_quote(&dir.to_string_lossy()),
    );
    std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW)
        .spawn()?;
    println!(
        "Removing the program from {} as soon as tui-clock stops running \
         (close any terminal that still shows the clock).",
        exe.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_replaces_and_removes_the_block() {
        let original = "alias ll='ls -l'\n";
        let once = with_block(original, "# >>> tui-clock >>>\nA\n# <<< tui-clock <<<");
        assert_eq!(
            once,
            "alias ll='ls -l'\n\n# >>> tui-clock >>>\nA\n# <<< tui-clock <<<\n"
        );
        // Installing again replaces the block instead of adding a second one.
        let twice = with_block(&once, "# >>> tui-clock >>>\nB\n# <<< tui-clock <<<");
        assert_eq!(twice.matches(BEGIN).count(), 1);
        assert!(twice.contains("\nB\n") && !twice.contains("\nA\n"));
        // Uninstalling puts the file back exactly as it was.
        assert_eq!(without_block(&twice).unwrap(), original);
        assert_eq!(without_block(original), None);
    }

    #[test]
    fn keeps_lines_after_the_block_and_windows_line_endings() {
        let text = "a\r\n\r\n# >>> tui-clock >>>\r\nX\r\n# <<< tui-clock <<<\r\nb\r\n";
        assert_eq!(without_block(text).unwrap(), "a\r\nb\r\n");
    }

    #[test]
    fn blocks_quote_paths_with_spaces_and_quotes() {
        let exe = Program::At("/home/o'neil/my bin/tui-clock".into());
        let posix = block(Kind::Posix, &exe, Some(Path::new("/home/o'neil/my bin")));
        assert!(posix.contains(r"'/home/o'\''neil/my bin/tui-clock' shell && exit"));
        assert!(posix.contains(r"[ -x '/home/o'\''neil/my bin/tui-clock' ]"));
        assert!(posix.contains(r#"export PATH='/home/o'\''neil/my bin':"$PATH""#));
        let ps_exe = Program::At(r"C:\Users\O'Neil\tui-clock.exe".into());
        let ps = block(Kind::PowerShell, &ps_exe, None);
        assert!(ps.contains(r"& 'C:\Users\O''Neil\tui-clock.exe' shell"));
        assert!(!ps.contains("$env:Path"));
        let fish = block(Kind::Fish, &exe, None);
        assert!(fish.contains(r"'/home/o\'neil/my bin/tui-clock' shell; and exit"));
    }

    #[test]
    fn posix_block_reads_well() {
        assert_eq!(
            block(Kind::Posix, &Program::OnPath, None),
            "# >>> tui-clock >>>\n\
             # Added by `tui-clock install`. Remove it with `tui-clock uninstall`.\n\
             case $- in *i*)\n  \
               if [ -z \"$TUI_CLOCK_SHELL\" ] && [ -t 0 ] && [ -t 1 ] && command -v tui-clock >/dev/null 2>&1; then\n    \
                 tui-clock shell && exit\n  \
               fi ;;\n\
             esac\n\
             # <<< tui-clock <<<"
        );
    }

    #[test]
    fn package_managed_programs_run_by_name() {
        let brew = Path::new("/opt/homebrew/Cellar/tui-clock/0.1.0/bin/tui-clock");
        let scoop = Path::new(r"C:\Users\me\scoop\apps\tui-clock\current\tui-clock.exe");
        let cargo = Path::new("/home/me/.cargo/bin/tui-clock");
        assert_eq!(
            package_manager(brew, None),
            Some("brew uninstall tui-clock")
        );
        assert_eq!(
            package_manager(scoop, None),
            Some("scoop uninstall tui-clock")
        );
        assert_eq!(
            package_manager(cargo, None),
            Some("cargo uninstall tui-clock")
        );
        assert_eq!(package_manager(Path::new("/tmp/x/tui-clock"), None), None);
        let posix = block(Kind::Posix, &Program::OnPath, None);
        assert!(posix.contains("command -v tui-clock >/dev/null 2>&1; then"));
        assert!(posix.contains("    tui-clock shell && exit"));
    }

    /// Runs each block in whichever of its shells is installed, as a script.
    /// That checks the syntax, and that the block stays out of the way of
    /// scripts: the program it points at doesn't exist, so trying to start
    /// it would fail.
    fn unix_only(shells: Vec<&str>) -> Vec<&str> {
        if cfg!(windows) { Vec::new() } else { shells }
    }

    #[test]
    fn blocks_are_valid_and_skip_scripts() {
        use std::process::Command;
        let dir = env::temp_dir().join(format!("tui-clock-blocks-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("no such program");
        let cases = [
            // On Windows `bash` may be WSL's launcher, which runs Linux, not this.
            (
                Kind::Posix,
                "block.sh",
                unix_only(vec!["bash", "sh", "zsh"]),
                vec![],
            ),
            (Kind::Fish, "block.fish", unix_only(vec!["fish"]), vec![]),
            (
                Kind::PowerShell,
                "block.ps1",
                vec!["powershell", "pwsh"],
                vec!["-NoProfile", "-NonInteractive", "-File"],
            ),
        ];
        let mut ran = 0;
        for (kind, name, shells, flags) in cases {
            let script = dir.join(name);
            // Once with a full path, once by name (not on PATH here either).
            let text = [Program::At(missing.clone()), Program::OnPath]
                .map(|program| block(kind, &program, Some(&dir)))
                .join("\n")
                + "\necho block-done\n";
            fs::write(&script, text).unwrap();
            for shell in shells {
                let Ok(out) = Command::new(shell).args(&flags).arg(&script).output() else {
                    continue; // not installed here
                };
                ran += 1;
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                assert!(
                    out.status.success() && stdout.contains("block-done") && stderr.is_empty(),
                    "{shell} ran {name} badly:\n{stdout}\n{stderr}"
                );
            }
        }
        assert!(ran > 0, "no shell found to try the blocks in");
        let _ = fs::remove_dir_all(&dir);
    }

    /// The whole install-then-uninstall cycle, in a temp folder.
    #[test]
    fn install_then_uninstall_leaves_nothing_behind() {
        let root = env::temp_dir().join(format!("tui-clock-install-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let build = root.join("target");
        fs::create_dir_all(&build).unwrap();
        let built = build.join(exe_name());
        fs::write(&built, "pretend program").unwrap();

        let rc = root.join("home").join(".zshrc");
        fs::create_dir_all(rc.parent().unwrap()).unwrap();
        fs::write(&rc, "export EDITOR=vim\n").unwrap();
        let profile = root.join("Documents").join("profile.ps1"); // doesn't exist yet
        let settings = root.join("settings");
        fs::create_dir_all(&settings).unwrap();
        fs::write(settings.join("config.toml"), "color = \"red\"\n").unwrap();

        let files = vec![
            StartupFile {
                path: rc.clone(),
                kind: Kind::Posix,
            },
            StartupFile {
                path: profile.clone(),
                kind: Kind::PowerShell,
            },
        ];
        let places = Places {
            install_dir: root.join("bin"),
            startup: files.clone(),
            all_startup: files,
            settings_dir: Some(settings.clone()),
            cargo_bin: None,
        };
        let installed = places.install_dir.join(exe_name());

        install(&places, &built, |_| false).unwrap();
        assert_eq!(fs::read_to_string(&installed).unwrap(), "pretend program");
        let rc_text = fs::read_to_string(&rc).unwrap();
        assert!(rc_text.starts_with("export EDITOR=vim\n\n# >>> tui-clock >>>"));
        assert!(rc_text.contains(&installed.to_string_lossy().to_string()));
        assert!(fs::read_to_string(&profile).unwrap().contains("$env:Path"));

        // Install twice, as an update would: still one block per file.
        install(&places, &built, |_| false).unwrap();
        assert_eq!(fs::read_to_string(&rc).unwrap().matches(BEGIN).count(), 1);

        // Keep settings when the user says no.
        uninstall(&places, &built, |_| Ok(false)).unwrap();
        assert_eq!(fs::read_to_string(&rc).unwrap(), "export EDITOR=vim\n");
        assert!(
            !profile.exists(),
            "a profile holding only our block is deleted"
        );
        assert!(settings.exists());
        #[cfg(not(windows))]
        assert!(!installed.exists());

        // Uninstalling again is harmless, and deletes settings when asked.
        uninstall(&places, &built, |_| Ok(true)).unwrap();
        assert!(!settings.exists());

        let _ = fs::remove_dir_all(&root);
    }
}
