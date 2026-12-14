use crate::git::{Repo, Scope, ScopeSpec, files};
use crate::review::{self, Resolution, Session, State, Store, export};
use anyhow::{Result, anyhow, bail};
use clap::{Parser, Subcommand, ValueEnum};
use std::io::{IsTerminal, Write};
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "margin",
    version,
    about = "Review code and leave comments for coding agents.",
    long_about = "Run margin to review code and leave comments in the terminal.\n\nUse the commands below to read or update reviews from scripts or coding agents.",
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    /// Review scope: A..B or A...B. Defaults to the working tree relative to HEAD.
    scope: Option<String>,

    /// List all files and open the File view.
    #[arg(long)]
    source: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Print open comments in the active session.
    Comments {
        #[arg(long, value_enum, default_value_t = ExportFormat::Markdown)]
        format: ExportFormat,
        /// Include resolved comments.
        #[arg(long)]
        all: bool,
        /// Filter by current or original path, relative to the repository root.
        #[arg(long, value_name = "PATH")]
        file: Option<String>,
        /// Use this session instead of the active one.
        #[arg(long, value_name = "SESSION-ID")]
        session: Option<String>,
    },
    /// Mark comments as resolved.
    Resolve {
        #[arg(required = true, value_name = "COMMENT-ID")]
        ids: Vec<String>,
    },
    /// Reopen resolved comments.
    Reopen {
        #[arg(required = true, value_name = "COMMENT-ID")]
        ids: Vec<String>,
    },
    /// Show the repository, active session and comment counts.
    Status {
        #[arg(long, value_enum, default_value_t = ReportFormat::Text)]
        format: ReportFormat,
    },
    /// List review sessions.
    Sessions {
        #[arg(long, value_enum, default_value_t = ReportFormat::Text)]
        format: ReportFormat,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum ExportFormat {
    Markdown,
    Json,
}

#[derive(Clone, Copy, ValueEnum)]
enum ReportFormat {
    Text,
    Json,
}

pub fn run() -> ExitCode {
    let cli = Cli::parse();
    match execute(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("margin: {}", export::printable(&format!("{err:#}")));
            ExitCode::FAILURE
        }
    }
}

fn print(text: &str) -> Result<()> {
    let mut out = std::io::stdout().lock();
    out.write_all(text.as_bytes())?;
    if !text.ends_with('\n') {
        out.write_all(b"\n")?;
    }
    Ok(())
}

fn print_json(value: &serde_json::Value) -> Result<()> {
    print(&serde_json::to_string_pretty(value)?)
}

fn execute(cli: Cli) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let Some(command) = cli.command else {
        return interactive(&cwd, cli.scope.as_deref(), cli.source);
    };
    let repo = Repo::discover(&cwd)?;
    let store = Store::new(&repo);
    let root = repo.root.display().to_string();
    match command {
        Command::Comments {
            format,
            all,
            file,
            session,
        } => {
            let (state, session) = refreshed(&repo, &store, session.as_deref())?;
            let file = file.map(|f| f.trim_start_matches("./").to_owned());
            let comments: Vec<_> = session
                .as_ref()
                .map(|s| review::session_comments(&state, &s.id))
                .unwrap_or_default()
                .into_iter()
                .filter(|c| all || c.is_open())
                .filter(|c| {
                    file.as_ref().is_none_or(|file| {
                        &c.path == file
                            || c.original_path() == file
                            || c.anchor.as_ref().is_some_and(|a| &a.original.path == file)
                    })
                })
                .collect();
            match format {
                ExportFormat::Markdown => {
                    print(&export::markdown(&root, session.as_ref(), &comments))
                }
                ExportFormat::Json => print_json(&export::json(&root, session.as_ref(), &comments)),
            }
        }
        Command::Resolve { ids } => set_resolution(&store, &ids, Resolution::Resolved),
        Command::Reopen { ids } => set_resolution(&store, &ids, Resolution::Open),
        Command::Status { format } => {
            let (state, session) = refreshed(&repo, &store, None)?;
            let counts = export::Counts::of(
                state
                    .comments
                    .iter()
                    .filter(|c| session.as_ref().is_some_and(|s| s.id == c.session_id)),
            );
            match format {
                ReportFormat::Text => print(&export::status_text(&root, session.as_ref(), counts)),
                ReportFormat::Json => {
                    print_json(&export::status_json(&root, session.as_ref(), counts))
                }
            }
        }
        Command::Sessions { format } => {
            let state = store.load()?;
            match format {
                ReportFormat::Text => print(&export::sessions_text(&state)),
                ReportFormat::Json => print_json(&export::sessions_json(&root, &state)),
            }
        }
    }
}

fn set_resolution(store: &Store, ids: &[String], status: Resolution) -> Result<()> {
    let comments = review::set_resolution(store, ids, status)?;
    let mut out = String::new();
    for comment in comments {
        out.push_str(&format!("{} {}\n", comment.id, comment.status.as_str()));
    }
    print(&out)
}

/// Loads state for an agent-facing read, first bringing anchor positions up
/// to date with the current source. A scope that no longer resolves only
/// produces a warning: the stored comments are still worth reporting.
fn refreshed(
    repo: &Repo,
    store: &Store,
    session_id: Option<&str>,
) -> Result<(State, Option<Session>)> {
    let state = store.load()?;
    let session = match session_id {
        Some(id) => Some(state.session(id).cloned().ok_or_else(|| {
            anyhow!("unknown session '{id}'; run `margin sessions` to list them")
        })?),
        None => state.active().cloned(),
    };
    let Some(session) = session else {
        return Ok((state, None));
    };
    let synced = Scope::resolve(repo, &session.scope).and_then(|scope| {
        let changed = files::changed_files(repo, &scope)?;
        review::sync_anchors(store, repo, &scope, &session.id, &changed)
    });
    match synced {
        Ok(()) => {
            let state = store.load()?;
            let session = state.session(&session.id).cloned();
            Ok((state, session))
        }
        Err(err) => {
            eprintln!(
                "margin: warning: showing saved comment positions. Refresh failed: {}",
                export::printable(&format!("{err:#}"))
            );
            Ok((state, Some(session)))
        }
    }
}

fn interactive(cwd: &std::path::Path, scope: Option<&str>, source: bool) -> Result<()> {
    let spec = ScopeSpec::parse(scope)?;
    let repo = Repo::discover(cwd)?;
    let config = crate::config::Config::load()?;
    Scope::resolve(&repo, &spec)?;
    if !std::io::stdout().is_terminal() || !std::io::stdin().is_terminal() {
        bail!(
            "the review interface needs an interactive terminal; use `margin comments`, `margin status` or `margin sessions` in scripts"
        );
    }
    crate::tui::run(repo, config, spec, source)
}
