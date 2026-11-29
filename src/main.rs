mod clock;
mod config;
mod install;
mod shell;

use std::process::ExitCode;

const USAGE: &str = "\
Usage:
  tui-clock                     full-screen clock
  tui-clock shell               your shell, with a clock in the top corner
  tui-clock install             start every new terminal with the corner clock
  tui-clock uninstall           undo `install` and remove the program
  tui-clock uninstall --purge   ...and delete your settings without asking
";

enum Mode {
    Clock,
    Shell,
    Install,
    Uninstall { purge: bool },
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mode = match args.as_slice() {
        [] => Mode::Clock,
        ["shell"] => Mode::Shell,
        ["install"] => Mode::Install,
        ["uninstall"] => Mode::Uninstall { purge: false },
        ["uninstall", "--purge"] => Mode::Uninstall { purge: true },
        ["-h" | "--help" | "help"] => {
            print!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        _ => {
            eprint!("tui-clock: unknown command {:?}\n\n{USAGE}", args.join(" "));
            return ExitCode::FAILURE;
        }
    };

    let result = match mode {
        Mode::Install => run_install(),
        Mode::Uninstall { purge } => run_uninstall(purge),
        Mode::Clock | Mode::Shell => run_clock(matches!(mode, Mode::Shell)),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("tui-clock: {e}");
            ExitCode::FAILURE
        }
    }
}

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn run_clock(shell_mode: bool) -> Result {
    if shell_mode && std::env::var_os(shell::NESTED_ENV).is_some() {
        // Already inside `tui-clock shell`: don't open a second one inside it.
        return Ok(());
    }
    let path = config::default_path().ok_or_else(|| {
        format!(
            "couldn't find a config folder; set {} to a file path",
            config::PATH_ENV
        )
    })?;
    // Load before taking over the screen, so config errors stay readable.
    let config = config::load(&path).map_err(|e| format!("bad config: {e}"))?;

    if shell_mode {
        return shell::run(&config);
    }
    let changed = clock::run(config.clone())?;
    if changed != config {
        config::save(&path, &changed)
            .map_err(|e| format!("couldn't save settings to {}: {e}", path.display()))?;
    }
    Ok(())
}

fn run_install() -> Result {
    let places = install::Places::detect()?;
    install::install(&places, &std::env::current_exe()?, install::on_path)?;
    if let Some(path) = config::default_path() {
        // Create the settings file now, so it's there to edit.
        match config::load(&path) {
            Ok(_) => println!("Your settings are in {}", path.display()),
            Err(e) => println!("Warning: your settings have a problem: {e}"),
        }
    }
    println!("\nOpen a new terminal to see the clock. To undo all of this: tui-clock uninstall");
    Ok(())
}

fn run_uninstall(purge: bool) -> Result {
    let places = install::Places::detect()?;
    install::uninstall(
        &places,
        &std::env::current_exe()?,
        install::ask_delete_settings(purge),
    )?;
    println!("\ntui-clock is uninstalled. Terminals you open from now on won't show the clock.");
    Ok(())
}
