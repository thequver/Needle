use notify::{RecursiveMode, Watcher};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

pub enum Event {
    Dirty,
    Error(String),
}
pub struct Watch {
    _native: notify::RecommendedWatcher,
}
pub fn start(
    roots: &[PathBuf],
    dirty: Arc<AtomicBool>,
    send: impl Fn(Event) + Send + 'static,
) -> Result<(Watch, Vec<String>), String> {
    let directory = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().and_then(|p| p.canonicalize().ok()));
    let mut native =
        notify::recommended_watcher(move |event: notify::Result<notify::Event>| match event {
            Ok(e) if !matches!(e.kind, notify::EventKind::Access(_)) => {
                if !e.paths.is_empty()
                    && directory.as_ref().is_some_and(|dir| {
                        e.paths
                            .iter()
                            .all(|p| super::portable::managed_path(p, dir))
                    })
                {
                    return;
                }

                if !dirty.swap(true, Ordering::Relaxed) {
                    send(Event::Dirty);
                }
            }
            Err(e) => send(Event::Error(e.to_string())),
            _ => {}
        })
        .map_err(|e| e.to_string())?;
    let mut errors = Vec::new();
    for root in roots {
        if let Err(e) = native.watch(root, RecursiveMode::Recursive) {
            errors.push(e.to_string());
        }
    }
    Ok((Watch { _native: native }, errors))
}
