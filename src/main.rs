//! `v6plan` command-line interface.

use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;
use v6plan::{
    build, free_blocks, parse_length, parse_plan, Allocation, Diagnostic, Ipv6Prefix, LevelPlan,
    Plan, Severity,
};

/// Exit status when the plan or input is invalid.
const EXIT_INVALID: u8 = 1;
/// Exit status for usage and I/O errors.
const EXIT_ERROR: u8 = 2;
/// `split` refuses to print more prefixes than this without --count.
const SPLIT_LIMIT: u128 = 65_536;

#[derive(Parser)]
#[command(
    name = "v6plan",
    version,
    about = "IPv6 addressing plans: nibble-aligned allocation, prefix info and free space"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build an allocation table from a YAML or TOML plan file.
    Plan(PlanArgs),
    /// Validate a plan file and show the derived levels, without the table.
    Check(CheckArgs),
    /// Split a prefix into equal sub-prefixes.
    Split(SplitArgs),
    /// Show addresses, sizes and reverse DNS zones of a prefix.
    Info(InfoArgs),
    /// Show the free blocks of a prefix after existing allocations.
    Free(FreeArgs),
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    Text,
    Csv,
    Json,
    Markdown,
}

#[derive(Args)]
struct PlanArgs {
    /// Plan file (.yaml, .yml, .json or .toml); "-" reads YAML from stdin.
    file: PathBuf,
    /// Output format.
    #[arg(short, long, value_enum, default_value_t = Format::Text)]
    format: Format,
    /// Only show the first N levels.
    #[arg(long, value_name = "N")]
    depth: Option<usize>,
    /// Exit with status 1 when there are warnings.
    #[arg(long)]
    deny_warnings: bool,
}

#[derive(Args)]
struct CheckArgs {
    /// Plan file (.yaml, .yml, .json or .toml); "-" reads YAML from stdin.
    file: PathBuf,
    /// Exit with status 1 when there are warnings.
    #[arg(long)]
    deny_warnings: bool,
}

#[derive(Args)]
struct SplitArgs {
    /// The prefix to split, e.g. 2001:db8::/32.
    prefix: Ipv6Prefix,
    /// Length of the sub-prefixes, e.g. /48.
    #[arg(long, value_name = "LEN", value_parser = parse_length)]
    into: u8,
    /// Number of sub-prefixes to print (default: all, up to 65536).
    #[arg(long, value_name = "N")]
    count: Option<u128>,
    /// Index of the first sub-prefix to print.
    #[arg(long, value_name = "N", default_value_t = 0)]
    offset: u128,
    /// Output format.
    #[arg(short, long, value_enum, default_value_t = Format::Text)]
    format: Format,
}

#[derive(Args)]
struct InfoArgs {
    /// The prefix, e.g. 2001:db8::/48.
    prefix: Ipv6Prefix,
    /// Output format (text or json).
    #[arg(short, long, value_enum, default_value_t = Format::Text)]
    format: Format,
}

#[derive(Args)]
struct FreeArgs {
    /// The parent prefix.
    parent: Ipv6Prefix,
    /// Allocated prefixes.
    used: Vec<Ipv6Prefix>,
    /// Read allocated prefixes from FILE ("-" for stdin), one per line;
    /// text after the prefix and lines starting with '#' are ignored.
    #[arg(long, value_name = "FILE")]
    used_file: Option<PathBuf>,
    /// Output format.
    #[arg(short, long, value_enum, default_value_t = Format::Text)]
    format: Format,
}

struct CliError(String);

impl<E: std::fmt::Display> From<E> for CliError {
    fn from(e: E) -> Self {
        CliError(e.to_string())
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Plan(a) => cmd_plan(&a),
        Command::Check(a) => cmd_check(&a),
        Command::Split(a) => cmd_split(&a),
        Command::Info(a) => cmd_info(&a),
        Command::Free(a) => cmd_free(&a),
    };
    match result {
        Ok(code) => code,
        Err(CliError(msg)) => {
            eprintln!("v6plan: error: {msg}");
            ExitCode::from(EXIT_ERROR)
        }
    }
}

fn read_input(path: &Path) -> Result<String, CliError> {
    if path.as_os_str() == "-" {
        let mut s = String::new();
        io::stdin().read_to_string(&mut s)?;
        Ok(s)
    } else {
        fs::read_to_string(path)
            .map_err(|e| CliError(format!("cannot read {}: {e}", path.display())))
    }
}

/// Loads and builds a plan. Returns the plan, or prints the diagnostics and
/// returns `None` if it is invalid.
fn load_plan(path: &Path) -> Result<Option<Plan>, CliError> {
    let text = read_input(path)?;
    let is_toml = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("toml"));
    let spec = parse_plan(&text, is_toml).map_err(CliError)?;
    match build(&spec) {
        Ok(plan) => {
            for d in &plan.diagnostics {
                eprintln!("{d}");
            }
            Ok(Some(plan))
        }
        Err(e) => {
            for d in &e.diagnostics {
                eprintln!("{d}");
            }
            Ok(None)
        }
    }
}

fn status(plan: &Plan, deny_warnings: bool) -> ExitCode {
    let warned = plan
        .diagnostics
        .iter()
        .any(|d| d.severity == Severity::Warning);
    if deny_warnings && warned {
        ExitCode::from(EXIT_INVALID)
    } else {
        ExitCode::SUCCESS
    }
}

/// Runs `f` on a buffered stdout and ignores a closed pipe.
fn with_stdout(f: impl FnOnce(&mut dyn Write) -> io::Result<()>) -> Result<(), CliError> {
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    match f(&mut out).and_then(|()| out.flush()) {
        Err(e) if e.kind() != io::ErrorKind::BrokenPipe => Err(e.into()),
        _ => Ok(()),
    }
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn md_field(s: &str) -> String {
    s.replace('|', "\\|")
}

fn levels_summary(out: &mut dyn Write, plan: &Plan) -> io::Result<()> {
    let title = plan.name.as_deref().unwrap_or("plan");
    writeln!(out, "{title} for {}", plan.prefix)?;
    writeln!(
        out,
        "{:<16} {:>6} {:>8} {:>8} {:>12}",
        "level", "length", "count", "growth", "capacity"
    )?;
    for l in &plan.levels {
        let capacity = l
            .capacity
            .map_or_else(|| "2^128".to_string(), |c| c.to_string());
        writeln!(
            out,
            "{:<16} {:>6} {:>8} {:>8} {:>12}",
            l.name,
            format!("/{}", l.length),
            l.count,
            l.reserve,
            capacity
        )?;
    }
    Ok(())
}

/// JSON shape of `plan --format json` (field order is part of the output).
#[derive(Serialize)]
struct PlanJson<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<&'a str>,
    prefix: Ipv6Prefix,
    levels: &'a [LevelPlan],
    allocations: &'a [&'a Allocation],
    diagnostics: &'a [Diagnostic],
}

fn cmd_plan(args: &PlanArgs) -> Result<ExitCode, CliError> {
    let Some(plan) = load_plan(&args.file)? else {
        return Ok(ExitCode::from(EXIT_INVALID));
    };
    let depth = args.depth.unwrap_or(usize::MAX);
    let rows: Vec<_> = plan
        .allocations
        .iter()
        .filter(|a| a.depth < depth)
        .collect();
    with_stdout(|out| match args.format {
        Format::Text => {
            levels_summary(out, &plan)?;
            writeln!(out)?;
            let width = rows
                .iter()
                .map(|a| a.prefix.to_string().len())
                .max()
                .unwrap_or(0);
            for a in &rows {
                let indent = "  ".repeat(a.depth);
                let prefix = a.prefix.to_string();
                writeln!(out, "{indent}{prefix:<width$}  {}", a.path)?;
            }
            Ok(())
        }
        Format::Csv => {
            writeln!(out, "prefix,level,path")?;
            for a in &rows {
                writeln!(
                    out,
                    "{},{},{}",
                    a.prefix,
                    csv_field(&a.level),
                    csv_field(&a.path)
                )?;
            }
            Ok(())
        }
        Format::Markdown => {
            writeln!(out, "| Prefix | Level | Name |")?;
            writeln!(out, "|---|---|---|")?;
            for a in &rows {
                writeln!(
                    out,
                    "| `{}` | {} | {} |",
                    a.prefix,
                    md_field(&a.level),
                    md_field(&a.path)
                )?;
            }
            Ok(())
        }
        Format::Json => {
            let json = PlanJson {
                name: plan.name.as_deref(),
                prefix: plan.prefix,
                levels: &plan.levels,
                allocations: &rows,
                diagnostics: &plan.diagnostics,
            };
            serde_json::to_writer_pretty(&mut *out, &json)?;
            writeln!(out)
        }
    })?;
    Ok(status(&plan, args.deny_warnings))
}

fn cmd_check(args: &CheckArgs) -> Result<ExitCode, CliError> {
    let Some(plan) = load_plan(&args.file)? else {
        return Ok(ExitCode::from(EXIT_INVALID));
    };
    with_stdout(|out| {
        levels_summary(out, &plan)?;
        writeln!(
            out,
            "{} blocks allocated, plan is valid",
            plan.allocations.len()
        )
    })?;
    Ok(status(&plan, args.deny_warnings))
}

fn cmd_split(args: &SplitArgs) -> Result<ExitCode, CliError> {
    let parent = args.prefix;
    if args.into < parent.len() {
        return Err(CliError(format!(
            "--into /{} is shorter than {parent}",
            args.into
        )));
    }
    // `None` means 2^128 sub-prefixes.
    let total = parent.count_of(args.into);
    let remaining = total.map(|t| t.saturating_sub(args.offset));
    let count = match (args.count, remaining) {
        (Some(c), Some(r)) => c.min(r),
        (Some(c), None) => c,
        (None, Some(r)) if r <= SPLIT_LIMIT => r,
        (None, _) => {
            return Err(CliError(format!(
                "{parent} contains {} /{} prefixes; use --count to limit the output",
                total.map_or_else(|| "2^128".to_string(), |t| t.to_string()),
                args.into
            )));
        }
    };
    let prefixes: Vec<Ipv6Prefix> = (0..count)
        .map_while(|i| args.offset.checked_add(i))
        .map_while(|i| parent.subprefix(args.into, i))
        .collect();
    with_stdout(|out| match args.format {
        Format::Text => {
            for p in &prefixes {
                writeln!(out, "{p}")?;
            }
            Ok(())
        }
        Format::Csv => {
            writeln!(out, "index,prefix")?;
            for (i, p) in prefixes.iter().enumerate() {
                writeln!(out, "{},{p}", args.offset + i as u128)?;
            }
            Ok(())
        }
        Format::Markdown => {
            writeln!(out, "| # | Prefix |")?;
            writeln!(out, "|---|---|")?;
            for (i, p) in prefixes.iter().enumerate() {
                writeln!(out, "| {} | `{p}` |", args.offset + i as u128)?;
            }
            Ok(())
        }
        Format::Json => {
            serde_json::to_writer_pretty(&mut *out, &prefixes)?;
            writeln!(out)
        }
    })?;
    Ok(ExitCode::SUCCESS)
}

#[derive(Serialize)]
struct Info {
    prefix: Ipv6Prefix,
    length: u8,
    first: String,
    last: String,
    /// Number of addresses as a decimal string (may be 2^128).
    addresses: String,
    /// Number of /64 subnets, or null if the prefix is longer than /64.
    subnets_64: Option<String>,
    /// Number of /48 sites, or null if the prefix is longer than /48.
    sites_48: Option<String>,
    nibble_aligned: bool,
    reverse_zones: Vec<String>,
}

fn count_str(n: Option<u128>) -> String {
    n.map_or_else(
        || "340282366920938463463374607431768211456".to_string(),
        |c| c.to_string(),
    )
}

fn cmd_info(args: &InfoArgs) -> Result<ExitCode, CliError> {
    let p = args.prefix;
    let info = Info {
        prefix: p,
        length: p.len(),
        first: p.first().to_string(),
        last: p.last().to_string(),
        addresses: count_str(p.count_of(128)),
        subnets_64: (p.len() <= 64).then(|| count_str(p.count_of(64))),
        sites_48: (p.len() <= 48).then(|| count_str(p.count_of(48))),
        nibble_aligned: p.is_nibble_aligned(),
        reverse_zones: p.reverse_zones(),
    };
    with_stdout(|out| match args.format {
        Format::Json => {
            serde_json::to_writer_pretty(&mut *out, &info)?;
            writeln!(out)
        }
        _ => {
            writeln!(out, "prefix:         {}", info.prefix)?;
            writeln!(out, "first address:  {}", info.first)?;
            writeln!(out, "last address:   {}", info.last)?;
            writeln!(out, "addresses:      {}", info.addresses)?;
            if let Some(n) = &info.subnets_64 {
                writeln!(out, "/64 subnets:    {n}")?;
            }
            if let Some(n) = &info.sites_48 {
                writeln!(out, "/48 sites:      {n}")?;
            }
            writeln!(
                out,
                "nibble aligned: {}",
                if info.nibble_aligned { "yes" } else { "no" }
            )?;
            writeln!(out, "reverse zones:  {}", info.reverse_zones.join(" "))?;
            Ok(())
        }
    })?;
    Ok(ExitCode::SUCCESS)
}

fn read_used(path: &Path) -> Result<Vec<Ipv6Prefix>, CliError> {
    let reader: Box<dyn BufRead> = if path.as_os_str() == "-" {
        Box::new(io::stdin().lock())
    } else {
        let file = fs::File::open(path)
            .map_err(|e| CliError(format!("cannot read {}: {e}", path.display())))?;
        Box::new(io::BufReader::new(file))
    };
    let mut used = Vec::new();
    for (n, line) in reader.lines().enumerate() {
        let line = line?;
        let text = line.trim();
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let first = text
            .split(|c: char| c.is_whitespace() || c == ',')
            .next()
            .unwrap_or_default();
        let prefix = first
            .parse()
            .map_err(|e| CliError(format!("{}:{}: {e}", path.display(), n + 1)))?;
        used.push(prefix);
    }
    Ok(used)
}

fn cmd_free(args: &FreeArgs) -> Result<ExitCode, CliError> {
    let mut used = args.used.clone();
    if let Some(path) = &args.used_file {
        used.extend(read_used(path)?);
    }
    let space = free_blocks(args.parent, &used);
    for p in &space.outside {
        eprintln!(
            "warning[outside]: {p} is not inside {} and is ignored",
            args.parent
        );
    }
    for (a, b) in &space.overlaps {
        eprintln!("warning[overlap]: allocations {a} and {b} overlap");
    }
    with_stdout(|out| match args.format {
        Format::Text => {
            for p in &space.free {
                writeln!(out, "{p}")?;
            }
            Ok(())
        }
        Format::Csv => {
            writeln!(out, "prefix,length,subnets_64")?;
            for p in &space.free {
                let n = p.count_of(64).map(|c| c.to_string()).unwrap_or_default();
                writeln!(out, "{p},{},{n}", p.len())?;
            }
            Ok(())
        }
        Format::Markdown => {
            writeln!(out, "| Free prefix | /64 subnets |")?;
            writeln!(out, "|---|---|")?;
            for p in &space.free {
                let n = p.count_of(64).map(|c| c.to_string()).unwrap_or_default();
                writeln!(out, "| `{p}` | {n} |")?;
            }
            Ok(())
        }
        Format::Json => {
            serde_json::to_writer_pretty(&mut *out, &space.free)?;
            writeln!(out)
        }
    })?;
    let problems = !space.outside.is_empty() || !space.overlaps.is_empty();
    Ok(if problems {
        ExitCode::from(EXIT_INVALID)
    } else {
        ExitCode::SUCCESS
    })
}
