mod filter;
mod parse;
mod report;
mod stats;

use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::ExitCode;

use filter::Filter;
use stats::Stats;

const USAGE: &str = "\
Usage: logpeek <file>... [options]

Summarises nginx/Apache access logs in the combined format. Use - to read stdin,
which is how gzipped logs get in:

  zcat access.log.*.gz | logpeek -

Options:
  -n, --limit <n>        Rows per table (default 10)
      --status <code>    Only this status code
      --class <n>        Only this status class, e.g. 4 for all 4xx
      --path <prefix>    Only paths starting with this
      --grep <text>      Only paths containing this
      --since <date>     From this date, inclusive (YYYY-MM-DD)
      --until <date>     To this date, inclusive
      --bots             Only bot and tool traffic
      --no-bots          Exclude bots and tools
      --json             Machine-readable output
  -h, --help             This message

Examples:
  logpeek /var/log/nginx/access.log
  logpeek access.log --class 4 -n 25
  logpeek access.log --path /wp- --no-bots
  logpeek access.log --since 2026-06-01 --json > june.json
";

struct Options {
    files: Vec<String>,
    filter: Filter,
    limit: usize,
    json: bool,
}

fn main() -> ExitCode {
    let options = match parse_args(std::env::args().skip(1)) {
        Ok(Some(options)) => options,
        Ok(None) => {
            print!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("logpeek: {message}");
            eprintln!("Try 'logpeek --help'.");
            return ExitCode::from(2);
        }
    };

    let mut stats = Stats::default();

    for name in &options.files {
        if let Err(err) = read_into(name, &options.filter, &mut stats) {
            eprintln!("logpeek: {name}: {err}");
            return ExitCode::FAILURE;
        }
    }

    if stats.parsed == 0 {
        eprintln!("logpeek: no matching log lines ({} read)", stats.lines);
        return ExitCode::FAILURE;
    }

    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    let result = if options.json {
        report::write_json(&mut out, &stats, options.limit)
    } else {
        report::write_text(&mut out, &stats, options.limit, !options.filter.is_empty())
    };

    match result.and_then(|_| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        // A closed pipe (logpeek ... | head) is not an error worth shouting about.
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("logpeek: {err}");
            ExitCode::FAILURE
        }
    }
}

fn read_into(name: &str, filter: &Filter, stats: &mut Stats) -> io::Result<()> {
    let reader: Box<dyn BufRead> = if name == "-" {
        Box::new(BufReader::new(io::stdin().lock()))
    } else {
        let path = Path::new(name);
        if path.extension().map(|e| e == "gz").unwrap_or(false) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "gzipped logs are not read directly - pipe them in with: zcat file.gz | logpeek -",
            ));
        }
        Box::new(BufReader::with_capacity(64 * 1024, File::open(path)?))
    };

    // One line at a time, so a 4 GB log costs the same memory as a 4 KB one.
    for line in reader.lines() {
        let line = line?;
        stats.lines += 1;

        match parse::parse_line(&line) {
            Some(entry) if filter.matches(&entry) => stats.add(&entry),
            Some(_) => {}
            None => stats.invalid += 1,
        }
    }

    Ok(())
}

fn parse_args<I: Iterator<Item = String>>(mut argv: I) -> Result<Option<Options>, String> {
    let mut files = Vec::new();
    let mut filter = Filter::default();
    let mut limit = 10usize;
    let mut json = false;

    while let Some(arg) = argv.next() {
        let mut value = |name: &str| -> Result<String, String> {
            argv.next().ok_or_else(|| format!("{name} needs a value"))
        };

        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "-n" | "--limit" => {
                let raw = value("--limit")?;
                limit = raw.parse().map_err(|_| format!("limit '{raw}' is not a number"))?;
                if limit == 0 {
                    return Err("limit must be at least 1".to_string());
                }
            }
            "--status" => {
                let raw = value("--status")?;
                filter.status = Some(raw.parse().map_err(|_| format!("status '{raw}' is not a number"))?);
            }
            "--class" => {
                let raw = value("--class")?;
                let class: u16 = raw.parse().map_err(|_| format!("class '{raw}' is not a number"))?;
                if !(1..=5).contains(&class) {
                    return Err("class must be between 1 and 5".to_string());
                }
                filter.status_class = Some(class);
            }
            "--path" => filter.path_prefix = Some(value("--path")?),
            "--grep" => filter.contains = Some(value("--grep")?),
            "--since" => filter.since = Some(check_date(value("--since")?)?),
            "--until" => filter.until = Some(check_date(value("--until")?)?),
            "--bots" => filter.bots_only = true,
            "--no-bots" => filter.no_bots = true,
            "--json" => json = true,
            other if other.starts_with('-') && other != "-" => {
                return Err(format!("unknown option '{other}'"))
            }
            other => files.push(other.to_string()),
        }
    }

    if filter.bots_only && filter.no_bots {
        return Err("--bots and --no-bots contradict each other".to_string());
    }

    if files.is_empty() {
        return Err("no log file given".to_string());
    }

    Ok(Some(Options { files, filter, limit, json }))
}

fn check_date(value: String) -> Result<String, String> {
    let valid = value.len() == 10
        && value.as_bytes()[4] == b'-'
        && value.as_bytes()[7] == b'-'
        && value
            .chars()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());

    if valid {
        Ok(value)
    } else {
        Err(format!("date '{value}' should look like 2026-06-21"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &[&str]) -> Result<Option<Options>, String> {
        parse_args(line.iter().map(|s| s.to_string()))
    }

    #[test]
    fn takes_one_or_more_files() {
        let options = args(&["a.log", "b.log"]).unwrap().unwrap();

        assert_eq!(options.files, vec!["a.log", "b.log"]);
        assert_eq!(options.limit, 10);
        assert!(options.filter.is_empty());
    }

    #[test]
    fn a_lone_dash_means_stdin() {
        let options = args(&["-"]).unwrap().unwrap();
        assert_eq!(options.files, vec!["-"]);
    }

    #[test]
    fn reads_the_filters() {
        let options = args(&[
            "a.log", "--class", "4", "--path", "/wp-", "--since", "2026-06-01", "--no-bots", "-n", "25",
        ])
        .unwrap()
        .unwrap();

        assert_eq!(options.filter.status_class, Some(4));
        assert_eq!(options.filter.path_prefix.as_deref(), Some("/wp-"));
        assert_eq!(options.filter.since.as_deref(), Some("2026-06-01"));
        assert!(options.filter.no_bots);
        assert_eq!(options.limit, 25);
    }

    #[test]
    fn rejects_bad_arguments() {
        assert!(args(&[]).is_err());
        assert!(args(&["a.log", "--class", "9"]).is_err());
        assert!(args(&["a.log", "--since", "21/06/2026"]).is_err());
        assert!(args(&["a.log", "--limit", "0"]).is_err());
        assert!(args(&["a.log", "--bots", "--no-bots"]).is_err());
        assert!(args(&["a.log", "--nope"]).is_err());
    }

    #[test]
    fn help_short_circuits() {
        assert!(args(&["--help"]).unwrap().is_none());
    }

    #[test]
    fn dates_must_be_iso() {
        assert!(check_date("2026-06-21".to_string()).is_ok());
        assert!(check_date("2026-6-1".to_string()).is_err());
        assert!(check_date("yesterday".to_string()).is_err());
    }
}
