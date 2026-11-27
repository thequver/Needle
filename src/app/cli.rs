use crate::{
    app::{
        index,
        query::{Kind, Query},
        search, Config,
    },
    os,
};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64},
        Arc,
    },
};
const HELP: &str = concat!("Needle ", env!("CARGO_PKG_VERSION"), " — portable file search\n\nUsage: needle [--root PATH]... [--query QUERY] [OPTIONS]\n\n  --root PATH          Index this file or directory (repeatable; Windows default: local drives; Linux: home)\n  --all-drives         Select local drives (no network/virtual mounts)\n  --diagnose PATH      Explain scope/matching for a known file; no full scan\n  --reset-search       Clear filters and case/path/regex/type restrictions\n  --query QUERY        Initial search query\n  --case               Case-sensitive matching\n  --path               Match full paths instead of names\n  --regex              Treat the entire query as a regular expression\n  --files / --folders  Restrict result types\n  --refresh            Force a fresh scan instead of the saved database\n  --watch / --no-watch  Recursive watcher; changes trigger full rescans\n  --portable           Use saved scope/database for CLI; GUI does this by default\n  --memory-only        Never read or write settings/index cache\n  --filter QUERY       Additional independent query filter\n  --sort PROPERTY     name/path/size/modified/created/accessed/extension/attributes/type\n  --ascending / --descending  Set sort direction\n  --columns A,B,C,D    Choose four displayed properties\n  --content-limit-mib N  On-demand text safety cap, 1..256 MiB (default 16)\n  --max-entries N      Entry safety cap (default 2000000; limit is reported)\n  --headless           Print matches and exit; --portable uses saved database\n  --help / -h          Show command-line help\n  --version / -V       Print application version\n\nSettings and index cache are managed automatically beside the executable (needle.toml and needle.index). --memory-only disables both.\nSaved results may miss changes made while closed: F5 / --refresh checks them. Set refresh_on_start = true in TOML to always verify.\nOS execution records, swap and explicitly opened applications are not controlled.\nF1 in the GUI shows query syntax and keyboard shortcuts.\n");
fn parse(args: impl IntoIterator<Item = std::ffi::OsString>) -> Result<Option<Config>, String> {
    let args: Vec<_> = args.into_iter().collect();
    let mut portable = false;
    let mut memory = false;
    let mut headless = false;
    let mut info = false;
    let mut scan = args.iter();
    while let Some(arg) = scan.next() {
        match arg.to_str() {
            Some(
                "--root"
                | "--query"
                | "--filter"
                | "--max-entries"
                | "--content-limit-mib"
                | "--sort"
                | "--columns"
                | "--diagnose",
            ) => {
                scan.next();
            }
            Some("--portable") => portable = true,
            Some("--memory-only") => memory = true,
            Some("--headless") => headless = true,
            Some("--help" | "-h" | "--version" | "-V") => info = true,
            _ => {}
        }
    }
    if portable && memory {
        return Err("Choose --portable or --memory-only, not both".into());
    }
    let mut config = if info || memory || (headless && !portable) {
        Config::default()
    } else {
        super::persistence::load()?
    };
    config.memory_only = memory;
    let mut args = args.into_iter();
    let mut explicit_roots = false;
    while let Some(arg) = args.next() {
        match arg.to_str().ok_or("Option is not valid Unicode")? {
            "--help" | "-h" => {
                print!("{HELP}");
                return Ok(None);
            }
            "--version" | "-V" => {
                println!("Needle {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--all-drives" => {
                config.all_drives = true;
                explicit_roots = false;
            }
            "--reset-search" => {
                config.options = Default::default();
                config.filter = None;
            }
            "--diagnose" => {
                config.diagnose = Some(PathBuf::from(
                    args.next().ok_or("--diagnose requires a path")?,
                ));
            }
            "--root" => {
                config.all_drives = false;
                let root = args.next().ok_or("--root requires a path")?;
                if !explicit_roots {
                    config.roots.clear();
                    explicit_roots = true;
                }
                config.roots.push(PathBuf::from(root));
            }
            "--query" => {
                config.query = args
                    .next()
                    .ok_or("--query requires text")?
                    .into_string()
                    .map_err(|_| "Query must be Unicode")?
            }
            "--portable" | "--memory-only" => {}
            "--filter" => {
                let query = args
                    .next()
                    .ok_or("--filter requires text")?
                    .into_string()
                    .map_err(|_| "Filter must be Unicode")?;
                config.filter = Some(super::catalog::Filter {
                    name: "CLI".into(),
                    query,
                    options: Default::default(),
                });
            }
            "--sort" => {
                let value = args.next().ok_or("--sort requires a property")?;
                config.sort.column =
                    search::Column::parse(value.to_str().ok_or("Invalid sort property")?)
                        .ok_or("Unknown sort property")?;
            }
            "--descending" => config.sort.descending = true,
            "--ascending" => config.sort.descending = false,
            "--columns" => {
                let value = args
                    .next()
                    .ok_or("--columns requires 4 comma-separated properties")?;
                let columns = value
                    .to_str()
                    .ok_or("Invalid columns")?
                    .split(',')
                    .map(|s| search::Column::parse(s.trim()).ok_or("Unknown column property"))
                    .collect::<Result<Vec<_>, _>>()?;
                config.column_types = columns
                    .try_into()
                    .map_err(|_| "--columns requires exactly 4 properties")?;
            }
            "--no-watch" => config.watch = false,
            "--refresh" => config.refresh = true,
            "--no-case" => config.options.case = false,
            "--no-path" => config.options.path = false,
            "--no-regex" => config.options.regex = false,
            "--all" => config.options.kind = Kind::All,
            "--case" => config.options.case = true,
            "--path" => config.options.path = true,
            "--regex" => config.options.regex = true,
            "--files" => config.options.kind = Kind::Files,
            "--folders" => config.options.kind = Kind::Folders,
            "--watch" => config.watch = true,
            "--headless" => config.headless = true,
            "--content-limit-mib" => {
                let limit: usize = args
                    .next()
                    .ok_or("--content-limit-mib requires 1..256")?
                    .to_str()
                    .ok_or("Invalid content limit")?
                    .parse()
                    .map_err(|_| "Invalid content limit")?;
                if !(1..=256).contains(&limit) {
                    return Err("Content limit must be 1..256 MiB".into());
                }
                config.content_limit = limit * 1024 * 1024;
            }
            "--max-entries" => {
                config.max_entries = args
                    .next()
                    .ok_or("--max-entries requires a number")?
                    .to_str()
                    .ok_or("Invalid number")?
                    .parse()
                    .map_err(|_| "Invalid entry count")?;
                if config.max_entries == 0 {
                    return Err("Entry cap must be positive".into());
                }
            }
            value => return Err(format!("Unknown option: {value}. Try --help")),
        }
    }
    config.refresh_scope()?;
    Ok(Some(config))
}
fn run(config: Config) -> Result<i32, String> {
    if let Some(path) = &config.diagnose {
        let (text, matched) = super::coverage::diagnose(&config, path)?;
        print!("{text}");
        return Ok(if matched { 0 } else { 2 });
    }
    if config.headless {
        Query::compile(&config.query, config.options)?;
        let mut loaded = false;
        let saved = if config.portable.is_some()
            && !config.memory_only
            && !config.refresh
            && !config.refresh_on_start
        {
            match super::cache::load(&config) {
                Ok(index) => index,
                Err(error) => {
                    eprintln!("Database ignored; rebuilding: {error}");
                    None
                }
            }
        } else {
            None
        };
        let snapshot = if let Some(index) = saved {
            loaded = true;
            index
        } else {
            let index = index::scan_with_exclusions(
                &config.roots,
                &config.excluded_mounts,
                &AtomicBool::new(false),
                config.max_entries,
                |_, _| {},
            )
            .ok_or("Scan canceled")?;
            if config.portable.is_some() && !config.memory_only {
                if let Err(error) = super::cache::save(&config, &index) {
                    eprintln!("Database autosave failed: {error}");
                }
            }
            index
        };
        if loaded {
            eprintln!("Using saved database; --refresh checks changes made while closed");
        }
        eprintln!(
            "{} entries; {} errors; {} ms{}",
            snapshot.entries.len(),
            snapshot.errors,
            snapshot.elapsed_ms,
            if snapshot.truncated {
                "; ENTRY LIMIT REACHED"
            } else {
                ""
            }
        );
        for sample in &snapshot.samples {
            eprintln!("Scan error: {sample}");
        }
        let incomplete = snapshot.truncated || snapshot.errors > 0;
        if incomplete {
            eprintln!("INCOMPLETE: scan hit access/metadata errors or the entry cap; listed names are retained, but unreadable contents are not indexed");
        }
        let result = search::execute(
            search::Job {
                generation: 1,
                index: Arc::new(snapshot),
                text: config.query,
                filter: config.filter.map(|f| (f.query, f.options)),
                content_limit: config.content_limit,
                options: config.options,
                sort: config.sort,
            },
            &AtomicU64::new(1),
        )
        .ok_or("Search canceled")?;
        if result.content_errors > 0 {
            eprintln!(
                "INCOMPLETE: {} content read(s) skipped",
                result.content_errors
            );
            for sample in &result.samples {
                eprintln!("Content: {sample}");
            }
        }
        let incomplete = incomplete || result.content_errors > 0;
        if let Some(error) = result.error {
            return Err(error);
        }
        use std::io::Write;
        let mut stdout = std::io::BufWriter::new(std::io::stdout().lock());
        for row in result.rows.iter() {
            if let Err(e) = writeln!(
                stdout,
                "{}",
                crate::os::paths::display(&result.index.entries[row].path())
            ) {
                if e.kind() == std::io::ErrorKind::BrokenPipe {
                    return Ok(0);
                }
                return Err(e.to_string());
            }
        }
        stdout.flush().map_err(|e| e.to_string())?;
        return Ok(if incomplete { 2 } else { 0 });
    }
    let window = config.window;
    os::runtime::run(
        os::runtime::WindowOptions {
            title: "Needle — Portable File Search",
            size: (window[0], window[1]),
            minimum: (860, 420),
            dark: true,
        },
        |sink| super::controller::App::new(config, sink),
    )?;
    Ok(0)
}
pub fn main() {
    match parse(std::env::args_os().skip(1)).and_then(|c| c.map(run).transpose()) {
        Ok(Some(code)) if code != 0 => std::process::exit(code),
        Ok(_) => {}
        Err(e) => {
            os::console::report_error(&e);
            std::process::exit(1);
        }
    }
}
