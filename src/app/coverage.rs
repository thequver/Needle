use super::{
    index::{Entry, Snapshot},
    query::{Evaluation, Query},
    Config,
};
use std::path::{Path, PathBuf};

pub fn lines(config: &Config, index: &Snapshot, scanning: bool) -> Vec<String> {
    let mut lines = vec![
        "Index coverage — Ctrl+C copies this report".into(),
        format!(
            "Scope: {} | {} configured root(s)",
            if config.all_drives {
                "all local drives"
            } else {
                "selected roots"
            },
            config.roots.len()
        ),
        format!(
            "Backend: directory traversal | {} entries | {} skipped/error(s)",
            index.entries.len(),
            index.errors
        ),
        format!("Index payload: {:.1} MiB (records + names + shared folders; excludes allocator, watcher and window)", index.payload_bytes() as f64 / 1048576.0),
        format!(
            "Entry cap: {} | {}",
            config.max_entries,
            if index.truncated {
                "INCOMPLETE — ENTRY LIMIT REACHED"
            } else {
                "limit not reached"
            }
        ),
        "Name matching does not include parent folders. Enable Path for folder-name matches."
            .into(),
        "Listed names are retained when metadata is denied; unreadable contents remain skipped."
            .into(),
        "No symlink/junction traversal; network drives excluded from automatic scope.".into(),
    ];
    if cfg!(target_os = "linux") && config.all_drives && !config.excluded_mounts.is_empty() {
        lines.push(
            "Linux all-local scope: automatic 60-second polling; virtual/network mounts excluded."
                .into(),
        );
    }
    if scanning {
        lines.push(
            "Scan in progress; per-root figures below describe the previous snapshot.".into(),
        );
    }
    if index.coverage.is_empty() {
        for root in &config.roots {
            lines.push(format!("Pending: {}", crate::os::paths::display(root)));
        }
    }
    for root in &index.coverage {
        lines.push(format!("Root: {}", crate::os::paths::display(&root.root)));
        lines.push(format!(
            "  {} entries; {} skipped; {}",
            root.entries,
            root.errors,
            if !root.started {
                "NOT SCANNED"
            } else if !root.complete {
                "PARTIAL — entry cap/interruption"
            } else if root.errors > 0 {
                "finished with skips"
            } else {
                "complete"
            }
        ));
    }
    if !config.excluded_mounts.is_empty() {
        lines.push("All-local mode excludes these virtual/network mounts:".into());
        for p in &config.excluded_mounts {
            lines.push(format!("  {}", crate::os::paths::display(p)));
        }
    }
    if !index.samples.is_empty() {
        lines.push("First scan errors:".into());
        lines.extend(index.samples.iter().cloned());
    }
    lines.push(
        "PC / Ctrl+Shift+O selects local drives; Ctrl+Shift+F clears search restrictions.".into(),
    );
    lines.push(
        "CLI: --diagnose PATH --query localsend checks scope and matching without a full scan."
            .into(),
    );
    lines
}

// Diagnose a known missing item without an expensive full-drive crawl. The
// lexical path is retained for name/path matching; canonicalization is used for
// scope comparisons. This does not resolve Windows .lnk shortcut targets.
pub fn diagnose(config: &Config, target: &Path) -> Result<(String, bool), String> {
    let absolute = std::path::absolute(target).map_err(|e| e.to_string())?;
    let entry = Entry::read(absolute.clone())
        .map_err(|e| format!("{}: {e}", crate::os::paths::display(target)))?;
    let resolved = absolute.canonicalize().map_err(|e| e.to_string())?;
    let inside = config.roots.iter().any(|p| resolved.starts_with(p));
    let owner = config
        .roots
        .iter()
        .filter(|p| resolved.starts_with(p))
        .max_by_key(|p| p.components().count());
    let excluded = owner.is_some_and(|root| {
        config
            .excluded_mounts
            .iter()
            .any(|p| p != root && p.starts_with(root) && resolved.starts_with(p))
    });
    let query = Query::compile(&config.query, config.options)?;
    let current = || true;
    let ctx = Evaluation::new(&entry, config.content_limit, &current);
    let matched = query
        .evaluate(&ctx)
        .map_err(|e| format!("Query evaluation: {e}"))?;
    let filter = match &config.filter {
        Some(f) => Query::compile(&f.query, f.options)?
            .evaluate(&ctx)
            .map_err(|e| format!("Filter evaluation: {e}"))?,
        None => true,
    };
    let mut parent_blocked: Option<PathBuf> = None;
    let mut unreadable_parent: Option<(PathBuf, String)> = None;
    let exact_root = config.roots.contains(&resolved);
    for ancestor in absolute.ancestors().skip(1) {
        if exact_root {
            break;
        }
        if inside && unreadable_parent.is_none() {
            if let Err(error) = std::fs::read_dir(ancestor).and_then(|mut it| it.next().transpose())
            {
                unreadable_parent = Some((ancestor.to_owned(), error.to_string()));
            }
        }
        // Explicitly selected roots are canonicalized, so a link above the
        // selected root does not stop the scanner from visiting that root.
        if config
            .roots
            .iter()
            .any(|p| ancestor.canonicalize().is_ok_and(|a| a == *p))
        {
            break;
        }
        if std::fs::symlink_metadata(ancestor)
            .is_ok_and(|m| crate::os::metadata::attributes(&m, ancestor) & 0x400 != 0)
        {
            parent_blocked = Some(ancestor.to_owned());
            break;
        }
    }
    let mut lines = vec![
        format!("Target: {}", crate::os::paths::display(&absolute)),
        format!("Resolved: {}", crate::os::paths::display(&resolved)),
        format!(
            "Scope: {}",
            if config.all_drives {
                "all local drives"
            } else {
                "selected roots"
            }
        ),
    ];
    for root in &config.roots {
        lines.push(format!("Root: {}", crate::os::paths::display(root)));
    }
    lines.push(format!(
        "Inside configured roots: {}",
        if inside {
            "yes"
        } else {
            "NO — not indexed in this scope"
        }
    ));
    lines.push(format!(
        "Excluded mount: {}",
        if excluded { "YES" } else { "no" }
    ));
    lines.push(format!(
        "Query: {:?} | name/path mode: {} | type: {:?} | case: {} | regex: {}",
        config.query,
        if config.options.path { "PATH" } else { "NAME" },
        config.options.kind,
        config.options.case,
        config.options.regex
    ));
    lines.push(format!(
        "Query matches target: {}",
        if matched { "yes" } else { "NO" }
    ));
    lines.push(format!(
        "Active filter: {} | matches: {}",
        config
            .filter
            .as_ref()
            .map_or("Everything", |f| f.name.as_str()),
        if filter { "yes" } else { "NO" }
    ));
    if let Some(parent) = &parent_blocked {
        lines.push(format!(
            "Traversal blocked by symlink/junction ancestor: {}",
            crate::os::paths::display(parent)
        ));
    }
    if let Some((path, error)) = &unreadable_parent {
        lines.push(format!(
            "Parent cannot be enumerated: {}: {error}",
            crate::os::paths::display(path)
        ));
        lines.push("HINT: Everything may have elevated/service access that this portable process does not have.".into());
    }
    if !matched && !config.options.path {
        let opts = super::query::Options {
            path: true,
            ..config.options
        };
        if Query::compile(&config.query, opts)?
            .evaluate(&ctx)
            .unwrap_or(false)
        {
            lines.push("HINT: This matches with Path enabled, but not in name-only mode.".into());
        }
    }
    if !inside {
        lines.push("HINT: Click PC / Ctrl+Shift+O, use --all-drives, or add the installation folder as --root.".into());
    }
    if !filter
        || config.options.kind != super::query::Kind::All
        || config.options.regex
        || config.options.case
    {
        lines.push("HINT: Ctrl+Shift+F / --reset-search clears filters, case/regex/path and file/folder restrictions.".into());
    }
    lines.push(format!(
        "Entry safety cap: {}. Ctrl+I in the GUI shows actual cap/errors for the current snapshot.",
        config.max_entries
    ));
    lines.push("This probe checks the filesystem and predicates, not actual index membership or result-level dupe/distinct/unique transforms.".into());
    Ok((
        lines.join("\n") + "\n",
        inside
            && !excluded
            && matched
            && filter
            && parent_blocked.is_none()
            && unreadable_parent.is_none(),
    ))
}
