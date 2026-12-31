//! Live configuration hot-reloader using `notify`.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use notify::{EventKind, RecursiveMode, Watcher};

use crate::events::{AppEvent, EventSender};

pub struct ConfigWatcher {
    _watcher: notify::RecommendedWatcher,
}

impl ConfigWatcher {
    pub fn start(path: PathBuf, tx: EventSender) -> Option<Self> {
        Self::watch(path, tx, AppEvent::ConfigReloaded)
    }

    pub fn watch(path: PathBuf, tx: EventSender, event: AppEvent) -> Option<Self> {
        let parent = path.parent()?.to_path_buf();
        let file_name = path.file_name()?.to_os_string();
        let (raw_tx, raw_rx) = mpsc::channel();

        let mut watcher = notify::recommended_watcher(move |res| {
            if let Ok(ev) = res {
                let _ = raw_tx.send(ev);
            }
        })
        .ok()?;

        if watcher.watch(&parent, RecursiveMode::NonRecursive).is_err() {
            return None;
        }

        std::thread::Builder::new()
            .name("config-watch".to_string())
            .spawn(move || {
                while let Ok(ev) = raw_rx.recv() {
                    if matches!(ev.kind, EventKind::Modify(_) | EventKind::Create(_))
                        && ev
                            .paths
                            .iter()
                            .any(|p| p.file_name() == Some(file_name.as_os_str()))
                    {
                        // Read after the last write in an atomic-save burst.
                        std::thread::sleep(Duration::from_millis(60));
                        while raw_rx.try_recv().is_ok() {}
                        tx.send(event.clone());
                    }
                }
            })
            .ok()?;

        Some(Self { _watcher: watcher })
    }
}
