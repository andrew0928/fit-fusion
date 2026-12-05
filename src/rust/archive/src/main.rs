#[path = "../../cli_help.rs"]
mod cli_help;
#[allow(dead_code)] // The other query tools also use the range parser.
#[path = "../../query_dates.rs"]
mod dates;
#[path = "../../effective_args.rs"]
mod effective_args;
mod plan;
mod provider;
mod settings;
mod store;

use clap::{Args, FromArgMatches, Parser, Subcommand, ValueEnum};
use jiff::{Timestamp, civil::Date};
use serde_json::{Value, json};
use settings::{Counters, Settings};
use std::{
    error::Error,
    fs::File,
    io::{self, IsTerminal},
    process::ExitCode,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(message.into().into())
}
fn sha(value: &str) -> std::result::Result<String, String> {
    if value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(value.to_ascii_lowercase())
    } else {
        Err("expected a 64-digit Bryton SHA-256 ID".into())
    }
}
fn token(value: &str) -> std::result::Result<String, String> {
    let (id, hash) = value
        .split_once('.')
        .ok_or("expected a proposal from plan --json")?;
    Ok(format!("{}.{}", sha(id)?, sha(hash)?))
}

#[derive(Parser)]
#[command(
    about = "Plan and archive cycling activities using the local fit-* tools",
    arg_required_else_help = true,
    after_help = "Examples\n  fit-archive plan --date 2026-12-05 --offline\n  fit-archive run --offline\n  fit-archive --skill workflow"
)]
struct Cli {
    /// Machine-readable output
    #[arg(long, global = true)]
    json: bool,
    /// Use only local inputs and verified cached originals
    #[arg(long, global = true)]
    offline: bool,
    /// Read an offline agent guide
    #[arg(long,num_args=0..=1,default_missing_value="index",conflicts_with_all=["json","offline"])]
    skill: Option<Skill>,
    #[command(subcommand)]
    action: Option<Action>,
}
#[derive(Clone, Copy, ValueEnum)]
enum Skill {
    Index,
    Workflow,
    Config,
    Recovery,
    Author,
}
impl Skill {
    fn guide(self) -> &'static str {
        match self {
            Self::Index => include_str!("../guides/index.md"),
            Self::Workflow => include_str!("../guides/workflow.md"),
            Self::Config => include_str!("../guides/config.md"),
            Self::Recovery => include_str!("../guides/recovery.md"),
            Self::Author => cli_help::AUTHOR_GUIDE,
        }
    }
}
#[derive(Args)]
struct Select {
    /// Local Bryton departure date (default: today)
    #[arg(long,value_parser=dates::parse_date,conflicts_with="id")]
    date: Option<Date>,
    /// Original Bryton SHA-256 from a previous plan
    #[arg(long,value_parser=sha)]
    id: Option<String>,
}
#[derive(Subcommand)]
enum Action {
    /// Preview sources, visited places, counts and filenames
    #[command(after_help = "Example\n  fit-archive plan --date 2026-12-05 --offline --json")]
    Plan(Select),
    /// Confirm and archive each selected ride
    #[command(after_help = "Example\n  fit-archive run --date 2026-12-05 --offline")]
    Run {
        #[command(flatten)]
        select: Select,
        /// Apply one reviewed proposal without prompting
        #[arg(long,value_parser=token,conflicts_with_all=["date","id"])]
        confirm: Option<String>,
        /// Explicit filename for the confirmed proposal
        #[arg(long, requires = "confirm")]
        name: Option<String>,
    },
}

fn execute(cli: &Cli, action: &Action) -> Result<(Vec<Value>, bool)> {
    let (select, write, confirmation, name) = match action {
        Action::Plan(s) => (s, false, None, None),
        Action::Run {
            select,
            confirm,
            name,
        } => (select, true, confirm.as_deref(), name.as_deref()),
    };
    let cfg = Settings::load()?;
    // Directory locking also works for read-only previews and leaves no lockfile behind.
    let lock = File::open(&cfg.root)?;
    if write {
        lock.lock()?;
        store::recover(&cfg.root)?;
    } else {
        lock.lock_shared()?;
    }
    let archived = store::completed(&cfg.root)?;
    let id = confirmation
        .and_then(|s| s.split_once('.').map(|p| p.0))
        .or(select.id.as_deref());
    if let Some(id) = id
        && let Some(path) = archived.get(id)
    {
        return Ok((
            vec![json!({"status":"already_archived","bryton_id":id,"path":path})],
            false,
        ));
    }
    let interactive = write && confirmation.is_none();
    if interactive && !io::stdin().is_terminal() {
        return fail("run needs a terminal or --confirm PROPOSAL from plan --json");
    }
    let mut counters = Counters::read(&cfg.root)?;
    let date = select
        .date
        .unwrap_or_else(|| Timestamp::now().to_zoned_datetime(cfg.zone.clone()).date());
    let rides = provider::primaries(&cfg, date, id)?;
    let mut rows = vec![];
    let mut blocked = false;
    for ride in rides {
        if let Some(path) = archived.get(&ride.id) {
            rows.push(json!({"status":"already_archived","bryton_id":ride.id,"path":path}));
            continue;
        }
        if ride.path.as_ref().is_some_and(|p| p.starts_with(&cfg.root)) {
            if id.is_some() {
                return fail("selected Bryton file belongs to archive outputs");
            }
            continue;
        }
        let ride_id = ride.id.clone();
        let plan = match plan::prepare(&cfg, &counters, ride, cli.offline, interactive) {
            Ok(p) => p,
            Err(e) => {
                rows.push(json!({"status":"blocked","bryton_id":ride_id,"error":e.to_string()}));
                blocked = true;
                continue;
            }
        };
        if interactive {
            plan::describe(&plan, io::stderr().lock())?;
        } else if !cli.json {
            plan::describe(&plan, io::stdout().lock())?;
        }
        if !plan.issues.is_empty() {
            rows.push(json!({"status":"blocked","plan":plan}));
            blocked = true;
            continue;
        }
        if !write {
            plan::apply_counts(&mut counters, &plan.places);
            rows.push(json!({"status":"ready","plan":plan}));
            continue;
        }
        if confirmation.is_some() && confirmation != plan.proposal.as_deref() {
            return fail("proposal changed; preview again");
        }
        let mut requested = name.map(String::from);
        let accepted = loop {
            if interactive {
                let Some(input) =
                    plan::prompt("Filename [Enter accepts suggestion, /skip skips]: ")?
                else {
                    break None;
                };
                if input == "/skip" {
                    break None;
                }
                requested = (!input.is_empty()).then_some(input);
            }
            let candidate = requested.as_deref().or(plan.suggested_name.as_deref());
            let result = candidate
                .ok_or_else(|| "a filename is required".into())
                .and_then(store::filename);
            match result {
                Ok(n) if !store::destination(&cfg, &plan, &n).try_exists()? => break Some(n),
                Ok(_) if interactive => eprintln!("Name already exists. Choose another name."),
                Err(e) if interactive => eprintln!("{e}"),
                Ok(_) => return fail("archive name conflict"),
                Err(e) => return Err(e),
            }
        };
        let Some(name) = accepted else {
            rows.push(json!({"status":"skipped","bryton_id":ride_id}));
            continue;
        };
        match store::commit(&cfg, &counters, &plan, &name, cli.offline) {
            Ok(path) => {
                plan::apply_counts(&mut counters, &plan.places);
                rows.push(json!({"status":"archived","bryton_id":ride_id,"path":path,"places":plan.places}));
            }
            Err(e) => {
                rows.push(json!({"status":"blocked","bryton_id":ride_id,"error":e.to_string()}));
                blocked = true;
                if cfg.root.join(".pending-ride.json").try_exists()? {
                    break;
                }
            }
        }
    }
    Ok((rows, blocked))
}

fn main() -> ExitCode {
    let mut tree = cli_help::command::<Cli>("external fit-* executables", "");
    let matches = tree.clone().get_matches();
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    if let Some(skill) = cli.skill {
        if cli.action.is_some() {
            tree.error(
                clap::error::ErrorKind::ArgumentConflict,
                "use --skill on its own",
            )
            .exit();
        }
        print!("{}", skill.guide());
        return ExitCode::SUCCESS;
    }
    let Some(action) = &cli.action else {
        tree.clone().print_help().ok();
        return ExitCode::from(2);
    };
    let mut origins = effective_args::Origins::default();
    if let Some(home) = std::env::var_os("HOME") {
        let path = std::path::PathBuf::from(home).join(".fit-fusion/config.yaml");
        origins.file =
            Some(json!({"path":path,"status":if path.is_file() {"present"} else {"missing"}}));
    }
    effective_args::report(&tree, &matches, &origins);
    let result = execute(&cli, action);
    let (doc, failed) = match result {
        Ok((rides, blocked)) => (
            json!({"status":if blocked {"blocked"} else {"ok"},"rides":rides}),
            blocked,
        ),
        Err(e) => (json!({"status":"error","message":e.to_string()}), true),
    };
    if cli.json {
        println!("{doc}");
    } else if let Some(rows) = doc["rides"].as_array() {
        if rows.is_empty() {
            println!("No rides found.");
        }
        for row in rows {
            let id = row["bryton_id"]
                .as_str()
                .or(row["plan"]["bryton"]["id"].as_str())
                .unwrap_or("");
            let detail = row["path"]
                .as_str()
                .or(row["error"].as_str())
                .or(row["plan"]["suggested_name"].as_str())
                .unwrap_or("");
            println!("{}  {id}  {detail}", row["status"].as_str().unwrap_or(""));
        }
    } else {
        eprintln!(
            "fit-archive: {}",
            doc["message"].as_str().unwrap_or("failed")
        );
    }
    if failed {
        ExitCode::from(3)
    } else {
        ExitCode::SUCCESS
    }
}
