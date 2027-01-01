//! Cross-thread application events and waker channel.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

/// Background subsystem events delivered to the UI loop.
#[derive(Clone, Debug)]
pub enum AppEvent {
    ConfigReloaded,
    PaletteChanged,
    Tray(system_tray::client::Event),
    TrayReset,
    Daylight(crate::panels::daylight::Reply),
    ServiceStates {
        generation: u64,
        states: Vec<Option<bool>>,
        failed: bool,
    },
    Shortcut(crate::ipc::Action),
    Inspect(crate::ipc::Query, Sender<String>),
    NordResult(Result<bool, &'static str>),
    WifiState(Option<String>),
    CompactError(&'static str),
    ConnectionSample {
        tailscale: Option<bool>,
        nordvpn: Option<bool>,
    },
    DockStatus {
        mic_muted: Option<bool>,
        battery: Option<crate::platform::dbus::BatteryInfo>,
    },
    CompactSample {
        ram: Option<u8>,
        swap: Option<u8>,
        battery: Option<u8>,
    },
    MprisUpdated,
    MprisLoaded {
        state: crate::platform::dbus::MprisState,
        art: Option<(String, Vec<u8>, u32, u32, crate::config::Rgba)>,
    },
    LyricsFetched {
        track_key: String,
        lines: Vec<(u64, String)>,
    },
    WeatherLoaded {
        city: String,
        temp_c: f32,
        wind_kmh: f32,
        code: u32,
        hi_c: f32,
        lo_c: f32,
    },
    WeatherFailed(String),
    CalendarSynced,
    CalendarEventsLoaded(Vec<crate::panels::calendar::CalendarEvent>),
    WallpapersFetched {
        section: String,
        paths: Vec<(String, PathBuf)>,
    },
    ClipboardUpdated(String),
    NativeNotice(crate::notify::Notice),
    NotificationAdded {
        app: String,
        title: String,
        body: String,
    },
    ControlsRefreshed,
    ControlsLoaded(crate::panels::controls::ControlsSnapshot),
    WifiNetworksLoaded(Vec<(String, bool)>),
    BtDevicesLoaded(Vec<(String, String, bool)>),
    TaskMgrTick,
    TaskMgrSampled {
        cpu_frac: f32,
        mem_frac: f32,
        procs: Vec<crate::panels::taskmgr::ProcEntry>,
    },
    DrivesLoaded(Vec<crate::panels::widgets::DriveInfo>),
    ToolsStatus(String),
    ToolsFilePicked(PathBuf),
    ShelfFilesPicked(Vec<PathBuf>),
    SyncSystemBar(bool),
    SyncSystemNotifications(bool),
    ScreenTimeTick {
        active_app: String,
    },
    ReminderFired {
        title: String,
    },
    FileDropped(Vec<PathBuf>),
    Redraw,
    Quit,
}

#[derive(Clone)]
pub struct EventSender {
    tx: Sender<AppEvent>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl EventSender {
    pub fn channel() -> (Self, Receiver<AppEvent>) {
        let (tx, rx) = mpsc::channel();
        (Self { tx, wake: None }, rx)
    }

    pub fn with_wake(&self, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            tx: self.tx.clone(),
            wake: Some(wake),
        }
    }

    pub fn send(&self, event: AppEvent) {
        let _ = self.tx.send(event);
        if let Some(w) = &self.wake {
            w();
        }
    }
}
