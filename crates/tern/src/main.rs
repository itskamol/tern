//! tern: a fast, low-memory SSH terminal.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod activity_log;
#[cfg(target_os = "macos")]
mod agent_menu;
mod agents;
mod alloc;
mod chrome;
mod chrome_list;
mod clipboard;
mod command_history;
mod command_history_window;
mod command_rows;
mod commands;
mod connections;
mod decision_center;
mod decisions;
#[cfg(any(debug_assertions, feature = "dev-keys"))]
mod devkeys;
mod directory_pane;
mod drawables;
mod empty_state;
mod files_model;
mod files_panel;
mod files_panel_clip;
mod files_panel_edit;
mod files_panel_model;
mod files_panel_send;
mod files_panel_view;
mod files_pick;
mod files_tab;
mod files_tab_copy;
mod files_tab_edit;
mod files_tab_login;
mod files_tab_model;
mod files_tab_parts;
#[cfg(test)]
mod files_tab_tests;
mod files_tab_view;
mod files_text;
mod forward_spec;
mod host_description;
mod host_live;
mod hover;
mod icons;
mod import_sheet;
mod indicator;
mod keeper;
mod keeper_gate;
mod keeper_recover;
mod keeper_store;
mod keeper_unlock;
mod keymap;
mod lifecycle;
mod lock_on_sleep;
mod login;
mod login_ladder;
mod main_area;
mod messages;
mod panel_login;
mod password_command;
mod picker;
mod platform;
mod saved_connections;
#[cfg(test)]
mod seal_cost_tests;
mod session;
mod session_log;
mod settings;
mod settings_search;
mod settings_widgets;
mod shell;
mod sidebar;
mod single_instance;
mod snippets;
mod split;
mod start_page;
mod status_dot;
mod statusline;
mod sync_module;
mod tab_set;
mod tabs;
mod tabs_store;
mod text_input;
mod theme;
mod theme_picker;
mod transfer_rows;
mod transfers;
mod update_feed;
mod update_outcome;
#[cfg(target_os = "macos")]
mod updater;
mod updates;
mod vault_pin;

use gpui::App;
use tracing_subscriber::EnvFilter;

/// What the command line asks for. Flags are answered before any window opens, and nothing
/// starting with `-` is ever taken as a host to dial.
#[derive(Debug, PartialEq, Eq)]
enum Cli {
    Open(Option<String>),
    Print(String),
    Refuse(String),
    VaultInit,
    Mcp,
    Exec(agents::exec_cli::ExecCliArgs),
}

fn parse_exec_args(rest: &[String], usage: &str) -> Cli {
    let exec_usage = "usage: tern exec [--timeout <secs>] <host> -- <command...>";
    let mut timeout_secs: Option<u64> = None;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "-h" | "--help" => return Cli::Print(format!("{exec_usage}\n\n{usage}")),
            "-t" | "--timeout" => {
                let Some(val) = rest.get(i + 1) else {
                    return Cli::Refuse(format!("missing value for {}\n{exec_usage}", rest[i]));
                };
                match val.parse::<u64>() {
                    Ok(secs) if secs >= 1 => timeout_secs = Some(secs),
                    _ => {
                        return Cli::Refuse(format!(
                            "invalid timeout '{val}' (expected positive integer seconds)\n{exec_usage}"
                        ));
                    }
                }
                i += 2;
            }
            flag if flag.starts_with("--timeout=") => {
                let val = &flag["--timeout=".len()..];
                match val.parse::<u64>() {
                    Ok(secs) if secs >= 1 => timeout_secs = Some(secs),
                    _ => {
                        return Cli::Refuse(format!(
                            "invalid timeout '{val}' (expected positive integer seconds)\n{exec_usage}"
                        ));
                    }
                }
                i += 1;
            }
            "--" => {
                i += 1;
                break;
            }
            flag if flag.starts_with('-') => {
                return Cli::Refuse(format!("unknown option {flag} for exec\n{exec_usage}"));
            }
            _ => break,
        }
    }

    let Some(host) = rest.get(i) else {
        return Cli::Refuse(format!("missing host for exec\n{exec_usage}"));
    };
    i += 1;
    if rest.get(i).map(String::as_str) == Some("--") {
        i += 1;
    }
    let cmd_parts = &rest[i..];
    if cmd_parts.is_empty() {
        return Cli::Refuse(format!("missing command for exec\n{exec_usage}"));
    }
    let command = cmd_parts.join(" ");
    Cli::Exec(agents::exec_cli::ExecCliArgs {
        host: host.clone(),
        command,
        timeout_secs,
    })
}

fn parse_cli(args: &[String]) -> Cli {
    let usage = "usage: tern [alias | user@host[:port]]\n       tern exec [--timeout <secs>] <host> -- <command...>\n       tern mcp\n       tern vault init   (passphrase, then PIN, on standard input)";
    match args.first().map(String::as_str) {
        None => Cli::Open(None),
        Some("-V" | "--version") => Cli::Print(format!("tern {}", env!("CARGO_PKG_VERSION"))),
        Some("-h" | "--help") => Cli::Print(usage.to_owned()),
        Some("vault") if args.get(1).map(String::as_str) == Some("init") => Cli::VaultInit,
        Some("mcp") => match args.get(1..) {
            Some([]) | None => Cli::Mcp,
            Some([flag]) if flag == "-h" || flag == "--help" => Cli::Print(usage.to_owned()),
            _ => Cli::Refuse(format!("invalid arguments for mcp\n{usage}")),
        },
        Some("exec") => parse_exec_args(&args[1..], usage),
        Some(flag) if flag.starts_with('-') => {
            Cli::Refuse(format!("unknown option {flag}\n{usage}"))
        }
        Some(target) => Cli::Open(Some(target.to_owned())),
    }
}

/// What to say instead of starting, when this binary was built to seal vaults cheaply. Cargo
/// builds the app that way whenever it builds it in one go with its tests or examples
/// (`cargo build --all-targets`), and such a binary would write a person's vault at the cost
/// meant for tests.
fn cheap_build_refusal(seals_cheaply: bool) -> Option<&'static str> {
    seals_cheaply.then_some(
        "tern: this build seals vaults at the low cost meant for tests, because it was built \
         together with the tests or examples. Build the app on its own: cargo build -p tern",
    )
}

#[allow(clippy::print_stdout, clippy::print_stderr)]
fn main() {
    if let Some(refusal) = cheap_build_refusal(tern_vault::cap::CHEAP_SEALS) {
        eprintln!("{refusal}");
        std::process::exit(2);
    }
    alloc::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let target = match parse_cli(&args) {
        Cli::Open(target) => target,
        Cli::Print(text) => {
            println!("{text}");
            return;
        }
        Cli::Refuse(text) => {
            eprintln!("{text}");
            std::process::exit(2);
        }
        Cli::VaultInit => match vault_pin::init(std::io::stdin().lock()) {
            Ok(text) => {
                println!("{text}");
                return;
            }
            Err(text) => {
                eprintln!("{text}");
                std::process::exit(1);
            }
        },
        Cli::Mcp => {
            if let Err(e) = agents::mcp::run() {
                eprintln!("tern mcp failed: {e}");
                std::process::exit(1);
            }
            return;
        }
        Cli::Exec(exec_args) => match agents::exec_cli::run(exec_args) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("tern exec failed: {e}");
                std::process::exit(1);
            }
        },
    };
    let _log_guard = init_logging();
    // One tern per settings folder: a second launch hands its host to the first and exits.
    let instance =
        match settings::dir().map(|dir| (single_instance::claim(&dir, target.as_deref()), dir)) {
            Some((single_instance::Claim::First(instance), _)) => Some(instance),
            Some((single_instance::Claim::Handed, _)) => return,
            Some((single_instance::Claim::Unanswered(e), dir)) => {
                eprintln!(
                    "tern is already running for {} but did not answer: {e}",
                    dir.display()
                );
                std::process::exit(1);
            }
            None => None,
        };
    tern_term::frame_stats::init();
    log_panics();
    let _app = tracing::info_span!("app", service = "tern", env = env()).entered();
    let application = gpui_platform::application();
    #[cfg(target_os = "macos")]
    application.on_reopen(agent_menu::reopen);
    application
        .with_assets(icons::Assets)
        .run(move |cx: &mut App| {
            platform::register_fonts(cx);
            chrome::init_menus(cx);
            let keychain = settings::dir()
                .map(|d| settings::Settings::load(&d).vault_keychain)
                .unwrap_or(false);
            keeper::Keeper::install(keychain, cx);
            let keymap = settings::dir()
                .map(|d| keymap::Keymap::load(&d))
                .unwrap_or_default();
            cx.set_global(keymap);
            if let Some(dir) = settings::dir() {
                cx.set_global(command_history::CommandHistory::new(dir.join("history")));
            }
            keymap::apply(cx);
            if let Err(e) = platform::SshRuntime::install(cx) {
                tracing::error!(error = %e, "ssh_runtime_start_failed");
                cx.quit();
                return;
            }
            activity_log::ActivityLog::install(cx);
            updates::Updates::install(settings::dir(), cx);
            saved_connections::SavedConnections::install(settings::dir(), cx);
            sync_module::SyncModule::install(settings::dir(), cx);
            let decisions = decision_center::DecisionCenter::install(cx);
            let coordinator =
                agents::coordinator::AgentCoordinator::install(settings::dir(), decisions, cx);
            keeper::Keeper::subscribe(cx, |transition, cx| {
                if let Some(window) = shell::main_window(cx) {
                    let _ = window.update(cx, |shell, _, cx| {
                        shell.on_vault_transition(transition, cx);
                    });
                }
            });
            let window = match shell::open_main_window(cx) {
                Ok(w) => w,
                Err(e) => {
                    tracing::error!(error = %e, "window_open_failed");
                    cx.quit();
                    return;
                }
            };
            if let Some(err) = coordinator.update(cx, |c, _| c.take_startup_error()) {
                activity_log::ActivityLog::global(cx)
                    .update(cx, |log, cx| log.alert_failed(err, cx));
            }
            if let Some(target) = target {
                let _ = window.update(cx, |shell, window, cx| {
                    shell.connect_target(&target, window, cx)
                });
            }
            if let Some(instance) = instance {
                instance.serve(cx, move |target, cx| {
                    if let Ok(window) = shell::ensure_main_window(cx)
                        && let Some(target) = target
                    {
                        let _ = window.update(cx, |shell, window, cx| {
                            shell.connect_target(&target, window, cx);
                        });
                    }
                });
            }
            lock_on_sleep::start(cx, move |cause, cx| {
                if let Some(window) = shell::main_window(cx) {
                    let _ = window.update(cx, |shell, _, cx| shell.lock_vault_for(cause, cx));
                } else {
                    let lock_vault = settings::dir()
                        .map(|d| settings::Settings::load(&d).vault_lock_on_sleep)
                        .unwrap_or(false);
                    lock_on_sleep::lock(lock_vault, cx);
                }
                agents::coordinator::AgentCoordinator::global(cx).update(cx, |c, cx| {
                    c.on_sleep_or_lock(cause, cx);
                });
            });
            #[cfg(any(debug_assertions, feature = "dev-keys"))]
            devkeys::replay(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty()
                    && !agents::coordinator::AgentCoordinator::stays_resident(cx)
                {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
            tracing::info!("app_started");
        });
}

/// A panic is also written to `panic.log` in the log directory (`settings::log_dir`) with a backtrace: launched from
/// Finder or the Dock, tern has no terminal, and a Rust panic leaves no macOS crash report.
fn log_panics() {
    let Some(dir) = settings::log_dir() else {
        return;
    };
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        let entry = format!(
            "--- {} tern {} panicked: {info}\n{backtrace}\n",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            env!("CARGO_PKG_VERSION"),
        );
        if session_log::make_private(&dir).is_ok() {
            use std::io::Write as _;
            let mut options = std::fs::OpenOptions::new();
            options.create(true).append(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            if let Ok(mut f) = options.open(dir.join("panic.log")) {
                let _ = f.write_all(entry.as_bytes());
            }
        }
        tracing::error!(panic = %info, "panic");
        previous(info);
    }));
}

/// Structured JSON logs on stderr and, so that a tern started from Finder or the Dock still
/// leaves a record, in `tern.log` in `settings::log_dir` (daily files, a week kept). Filtered by
/// `TERN_LOG` (default `info`). The folder is the user's only (`session_log::make_private`).
/// The returned guard flushes the file on exit.
fn init_logging() -> Option<tracing_appender::non_blocking::WorkerGuard> {
    use tracing_subscriber::layer::SubscriberExt as _;
    use tracing_subscriber::util::SubscriberInitExt as _;
    let filter = || EnvFilter::try_from_env("TERN_LOG").unwrap_or_else(|_| "info".into());
    let stderr = tracing_subscriber::fmt::layer()
        .json()
        .with_current_span(true)
        .with_writer(std::io::stderr);
    let mut not_private = None;
    let (file, guard) = match settings::log_dir().and_then(|dir| {
        not_private = session_log::make_private(&dir).err();
        tracing_appender::rolling::Builder::new()
            .rotation(tracing_appender::rolling::Rotation::DAILY)
            .filename_prefix("tern")
            .filename_suffix("log")
            .max_log_files(7)
            .build(dir)
            .ok()
    }) {
        Some(appender) => {
            let (writer, guard) = tracing_appender::non_blocking(appender);
            (
                Some(
                    tracing_subscriber::fmt::layer()
                        .json()
                        .with_current_span(true)
                        .with_ansi(false)
                        .with_writer(writer),
                ),
                Some(guard),
            )
        }
        None => (None, None),
    };
    tracing_subscriber::registry()
        .with(filter())
        .with(stderr)
        .with(file)
        .init();
    if let Some(e) = not_private {
        tracing::warn!(error = %e, "log_dir_not_private");
    }
    guard
}

fn env() -> &'static str {
    if cfg!(debug_assertions) {
        "dev"
    } else {
        "production"
    }
}

#[cfg(test)]
mod cli_tests {
    use super::{Cli, parse_cli};

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn flags_never_become_hosts() {
        assert!(
            matches!(parse_cli(&args(&["--version"])), Cli::Print(v) if v.starts_with("tern "))
        );
        assert!(matches!(parse_cli(&args(&["-h"])), Cli::Print(_)));
        assert!(matches!(parse_cli(&args(&["--verbose"])), Cli::Refuse(_)));
        assert_eq!(
            parse_cli(&args(&["deploy@10.0.0.5:2222"])),
            Cli::Open(Some("deploy@10.0.0.5:2222".to_owned()))
        );
        assert_eq!(parse_cli(&[]), Cli::Open(None));
    }

    #[test]
    fn mcp_and_vault_subcommands_parse_before_gui_startup() {
        assert_eq!(parse_cli(&args(&["mcp"])), Cli::Mcp);
        assert!(matches!(parse_cli(&args(&["mcp", "-h"])), Cli::Print(_)));
        assert!(matches!(
            parse_cli(&args(&["mcp", "--socket", "/tmp/agent.sock"])),
            Cli::Refuse(_)
        ));
        assert!(matches!(
            parse_cli(&args(&["mcp", "--bogus"])),
            Cli::Refuse(_)
        ));
        assert_eq!(parse_cli(&args(&["vault", "init"])), Cli::VaultInit);
    }

    #[test]
    fn exec_subcommand_parses_host_command_and_optional_timeout() {
        use crate::agents::exec_cli::ExecCliArgs;

        assert_eq!(
            parse_cli(&args(&[
                "exec",
                "alpha",
                "--",
                "tail -n 30 -F ~/.pm2/logs/server-error.log"
            ])),
            Cli::Exec(ExecCliArgs {
                host: "alpha".into(),
                command: "tail -n 30 -F ~/.pm2/logs/server-error.log".into(),
                timeout_secs: None,
            })
        );
        assert_eq!(
            parse_cli(&args(&["exec", "--timeout", "15", "alpha", "--", "uptime"])),
            Cli::Exec(ExecCliArgs {
                host: "alpha".into(),
                command: "uptime".into(),
                timeout_secs: Some(15),
            })
        );
        assert_eq!(
            parse_cli(&args(&["exec", "--timeout=45", "alpha", "ls", "-la"])),
            Cli::Exec(ExecCliArgs {
                host: "alpha".into(),
                command: "ls -la".into(),
                timeout_secs: Some(45),
            })
        );
        assert!(matches!(parse_cli(&args(&["exec", "-h"])), Cli::Print(_)));
        assert!(matches!(parse_cli(&args(&["exec"])), Cli::Refuse(_)));
        assert!(matches!(
            parse_cli(&args(&["exec", "alpha"])),
            Cli::Refuse(_)
        ));
        assert!(matches!(
            parse_cli(&args(&["exec", "--timeout", "0", "alpha", "--", "ls"])),
            Cli::Refuse(_)
        ));
    }
}
