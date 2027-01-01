//! Central App state machine coordinating the Dynamic Island, panels, popups, and Glass Dock.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use chrono::{Datelike, Local};

use crate::animation::Spring;
use crate::compact::Readings;
use crate::config::{
    self, Config, DockCfg, DockEdge, DockHide, DodgeMode, IdleMode, Rgba, Shape, ThemeColors,
};
use crate::dock::{GlassDock, pin_matches_desktop_app};
use crate::events::{AppEvent, EventSender};
use crate::geometry::{RectF, SizeClass, corner_radius, island_size_dip, shoulder_dip};
use crate::i18n::{self, Lang};
use crate::panels::ai::AiPanel;
use crate::panels::calendar::CalendarPanel;
use crate::panels::clipboard::ClipboardPanel;
use crate::panels::controls::{ControlsPanel, ControlsSnapshot};
use crate::panels::music::MusicPanel;
use crate::panels::notes::NotesPanel;
use crate::panels::notifications::NotificationsPanel;
use crate::panels::screentime::ScreenTimePanel;
use crate::panels::search::SearchPanel;
use crate::panels::settings::SettingsPanel;
use crate::panels::shelf::ShelfPanel;
use crate::panels::taskmgr::{ProcSampler, TaskMgrPanel};
use crate::panels::todo::TodoPanel;
use crate::panels::tools::ToolsPanel;
use crate::panels::wallpapers::WallpapersPanel;
use crate::panels::widgets::WidgetsPanel;
use crate::panels::{Key, Panel, PanelCtx, PanelId, panel_order};
use crate::platform::desktop::{self, DesktopApp};
use crate::platform::{
    DesktopWindowState, DockSurfaceSpec, PlatformHost, PlatformInput, WindowAction, WindowRole,
    dbus, sysbar, sysnotif,
};
use crate::popups::{PopupKind, PopupManager};
use crate::ui::hit::{Action, HitRegion, find_hit};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};

// Each entry owns its panel only while enabled. Reordering keeps live state.
macro_rules! panel_set {
    ($cfg:ident; $($id:ident => $field:ident: $ty:ty = $init:expr,)+) => {
        #[derive(Default)]
        pub struct PanelSet {
            $(pub $field: Option<Box<$ty>>,)+
            pub settings: SettingsPanel,
        }
        impl PanelSet {
            fn sync(&mut self, $cfg: &Config, tabs: &[PanelId]) {
                $(if tabs.contains(&PanelId::$id) {
                    self.$field.get_or_insert_with(|| Box::new($init));
                } else {
                    self.$field = None;
                })+
            }
            pub fn get(&self, id: PanelId) -> Option<&dyn Panel> {
                Some(match id {
                    $(PanelId::$id => self.$field.as_deref()?,)+
                    PanelId::Settings => &self.settings,
                })
            }
            pub fn get_mut(&mut self, id: PanelId) -> Option<&mut dyn Panel> {
                Some(match id {
                    $(PanelId::$id => self.$field.as_deref_mut()?,)+
                    PanelId::Settings => &mut self.settings,
                })
            }
        }
    }
}

panel_set! { cfg;
    Music => music: MusicPanel = MusicPanel::new(),
    Search => search: SearchPanel = SearchPanel::new(),
    Ai => ai: AiPanel = AiPanel::new(cfg.ai.providers.clone()),
    Calendar => calendar: CalendarPanel = CalendarPanel::new(),
    Todo => todo: TodoPanel = TodoPanel::new(),
    Notes => notes: NotesPanel = NotesPanel::new(),
    Widgets => widgets: WidgetsPanel = WidgetsPanel::new(),
    Wallpapers => wallpapers: WallpapersPanel = WallpapersPanel::new(),
    Tools => tools: ToolsPanel = ToolsPanel::default(),
    Shelf => shelf: ShelfPanel = ShelfPanel::new(),
    TaskMgr => taskmgr: TaskMgrPanel = TaskMgrPanel::new(),
    ScreenTime => screentime: ScreenTimePanel = ScreenTimePanel::new(),
    Clipboard => clipboard: ClipboardPanel = ClipboardPanel::new(),
    Notifications => notifications: NotificationsPanel = NotificationsPanel::new(),
    Controls => controls: ControlsPanel = ControlsPanel::new(),
}

impl PanelSet {
    fn active(&self, id: PanelId) -> &dyn Panel {
        self.get(id).expect("active panel is loaded")
    }
    fn active_mut(&mut self, id: PanelId) -> &mut dyn Panel {
        self.get_mut(id).expect("active panel is loaded")
    }
}

#[derive(Default)]
struct Workers {
    music: Poller,
    controls: Poller,
    dock: Poller,
    compact: Poller,
    taskmgr: Poller,
    clipboard: Poller,
    notifications: Option<Arc<dbus::NotificationMonitor>>,
}

// Dropping the only sender interrupts the sleep, including on application exit.
#[derive(Default)]
struct Poller(Option<std::sync::mpsc::Sender<()>>);

fn stopped(stop: &Receiver<()>, ms: u64) -> bool {
    !matches!(
        stop.recv_timeout(Duration::from_millis(ms)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    )
}

impl Poller {
    fn sync(&mut self, enabled: bool, name: &str, run: impl FnOnce(Receiver<()>) + Send + 'static) {
        if !enabled {
            self.0 = None;
        } else if self.0.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            match std::thread::Builder::new()
                .name(name.into())
                .spawn(move || run(rx))
            {
                Ok(_) => self.0 = Some(tx),
                Err(e) => log::warn!("Cannot start {name}: {e}"),
            }
        }
    }
}

pub struct App {
    pub cfg: Config,
    pub tx: EventSender,
    rx: Receiver<AppEvent>,
    pub panels: PanelSet,
    pub popups: PopupManager,
    pub dock: GlassDock,
    pub desktop_apps: Vec<DesktopApp>,
    pub active_panel: PanelId,
    pub open: bool,
    pub opened_by_click: bool,
    keyboard_modules: bool,
    pub hovered: bool,
    hover_enter_at: Option<Instant>,
    hover_leave_at: Option<Instant>,
    dragging_slider: Option<Action>,
    last_island_input_rect: Option<RectF>,
    pub desktop_state: DesktopWindowState,
    pub island_hits: Vec<HitRegion>,
    island_painter: Painter,
    dock_painter: Painter,
    pub keep_notifications: bool,
    pub no_dock: bool,
    pub keep_bar: bool,
    active_palette: Option<ThemeColors>,
    theme_watcher: Option<config::watch::ConfigWatcher>,
    menu: Option<crate::menu::Menu>,
    menu_generation: u64,
    picked_window: Option<(u64, usize)>,
    tray: crate::tray::Tray,
    wifi: crate::connections::Wifi,
    nord_busy: bool,
    nord_guard: Option<Instant>,
    cue_error: Option<(&'static str, Instant)>,
    compact_override: bool,
    preview_start: Option<Instant>,
    workers: Option<Workers>,
    server: Option<crate::notify::Server>,
    notice_rect: Option<RectF>,
    tray_strip: RectF,
    daylight: bool,
    readings: Readings,
    tailscale: crate::connections::Change,
    nordvpn: crate::connections::Change,
    focus_id: Option<String>,
    focus_icon: Option<(Vec<u8>, u32, u32)>,
    offset_spring: Spring,
    pub width_spring: Spring,
    pub height_spring: Spring,
    pub tab_spring: Spring,
    pub island_dirty: bool,
    pub quit: bool,
    last_minute_drawn: i64,
    last_panel_tick: Instant,
    last_screentime_tick: Instant,
    pending_window_action: Option<WindowAction>,
    taskmgr_active: Arc<AtomicBool>,
    controls_baseline_seen: bool,
    prev_snap: ControlsSnapshot,
    _watcher: Option<config::watch::ConfigWatcher>,
}

impl App {
    pub fn new(cfg: Config, tx: EventSender, rx: Receiver<AppEvent>, start_settings: bool) -> Self {
        Self::with_options(cfg, tx, rx, start_settings, false, false)
    }

    pub fn with_options(
        mut cfg: Config,
        tx: EventSender,
        rx: Receiver<AppEvent>,
        start_settings: bool,
        compact_override: bool,
        daylight: bool,
    ) -> Self {
        let desktop_apps = desktop::scan_desktop_apps();
        if !cfg.dock.pins_customized && cfg.dock.pins == DockCfg::default().pins {
            let detected = desktop::detect_system_panel_pins();
            if !detected.is_empty() {
                cfg.dock.pins = detected;
            }
        }
        let mut panels = PanelSet::default();
        panels.settings.sync_from_config(&cfg);

        let mut dock = GlassDock::new();
        dock.sync_pins_and_running(&cfg.dock, &desktop_apps, &[], None);

        let (cw, ch) = island_size_dip(&cfg.island, SizeClass::Collapsed);
        let active_panel = if start_settings {
            PanelId::Settings
        } else {
            panel_order(&cfg.panels, compact_override || cfg.island.compact)
                .first()
                .copied()
                .unwrap_or(PanelId::Settings)
        };
        let watcher = config::watch::ConfigWatcher::start(config::config_path(), tx.clone());
        let now = Instant::now();

        let mut app = Self {
            keep_notifications: false,
            no_dock: false,
            keep_bar: false,
            active_palette: None,
            theme_watcher: None,
            menu: None,
            menu_generation: 0,
            picked_window: None,
            tray: Default::default(),
            wifi: Default::default(),
            nord_busy: false,
            nord_guard: None,
            cue_error: None,
            compact_override,
            preview_start: None,
            workers: None,
            server: None,
            notice_rect: None,
            tray_strip: RectF::default(),
            daylight,
            readings: Readings::default(),
            tailscale: Default::default(),
            nordvpn: Default::default(),
            focus_id: None,
            focus_icon: None,
            offset_spring: Spring::island(0.0),
            cfg,
            tx,
            rx,
            panels,
            popups: PopupManager::new(),
            dock,
            desktop_apps,
            active_panel,
            open: start_settings,
            opened_by_click: start_settings,
            keyboard_modules: false,
            hovered: false,
            hover_enter_at: None,
            hover_leave_at: None,
            dragging_slider: None,
            last_island_input_rect: None,
            desktop_state: DesktopWindowState::default(),
            island_hits: Vec::new(),
            island_painter: Painter::new(600, 300, 1.0),
            dock_painter: Painter::new(720, 96, 1.0),
            width_spring: Spring::island(cw),
            height_spring: Spring::island(ch),
            tab_spring: Spring::snappy(0.0),
            island_dirty: true,
            quit: false,
            last_minute_drawn: -1,
            last_panel_tick: now,
            last_screentime_tick: now,
            pending_window_action: None,
            taskmgr_active: Arc::new(AtomicBool::new(false)),
            controls_baseline_seen: false,
            prev_snap: ControlsSnapshot::default(),
            _watcher: watcher,
        };
        if start_settings {
            let (ew, eh) = island_size_dip(&app.cfg.island, SizeClass::Expanded);
            app.width_spring.snap(ew);
            app.height_spring.snap(eh);
        }
        app.sync_modules();
        app.sync_palette();
        app.sync_fonts();
        app
    }

    fn sync_fonts(&mut self) {
        let g = &self.cfg.general;
        for painter in [&mut self.island_painter, &mut self.dock_painter] {
            painter.configure_font(&g.font_family, g.font_scale);
        }
    }

    fn sync_palette(&mut self) {
        if !self.compact() || !self.cfg.island.follow_theme {
            self.active_palette = None;
            self.theme_watcher = None;
            return;
        }
        if self.theme_watcher.is_none()
            && let Some(path) = config::active::path()
        {
            self.theme_watcher = config::watch::ConfigWatcher::watch(
                path,
                self.tx.clone(),
                AppEvent::PaletteChanged,
            );
        }
        if let Some(theme) = config::active::read() {
            log::debug!("Compact theme {}", theme.tint.to_hex());
            self.active_palette = Some(theme);
        }
    }

    fn palette(&self) -> ThemeColors {
        self.active_palette
            .clone()
            .unwrap_or_else(|| self.cfg.theme_colors())
    }

    pub fn enable_compact(&mut self, preview: bool) {
        self.compact_override = true;
        self.sync_modules();
        self.sync_palette();

        if preview {
            self.preview_start = Some(Instant::now());
            self.readings = Readings::preview(0);
            self._watcher = None;
        }
        self.sync_spring_targets();
    }

    fn sync_modules(&mut self) {
        let compact = self.compact();
        let tabs = panel_order(&self.cfg.panels, compact);
        if self.active_panel != PanelId::Settings && !tabs.contains(&self.active_panel) {
            self.set_open(false);
            self.active_panel = tabs.first().copied().unwrap_or(PanelId::Settings);
            self.dragging_slider = None;
            self.island_hits.clear();
        }
        if !tabs.contains(&PanelId::Notes)
            && let Some(p) = &mut self.panels.notes
        {
            p.flush_if_due(true);
        }
        if !tabs.contains(&PanelId::ScreenTime)
            && let Some(p) = &mut self.panels.screentime
        {
            p.flush_if_due(true);
        }
        let new_search = self.panels.search.is_none();
        let new_todo = self.panels.todo.is_none();
        let new_widgets = self.panels.widgets.is_none();
        self.panels.sync(&self.cfg, &tabs);
        if let Some(search) = &mut self.panels.search {
            if new_search {
                search.set_apps(self.desktop_apps.clone());
            }
            search.set_pinned_keys(&self.cfg.dock.pins);
        }
        if new_todo
            && self.daylight
            && let Some(todo) = &mut self.panels.todo
        {
            todo.enable_daylight();
        }
        if let Some(tools) = &mut self.panels.tools {
            tools.hide_screenshots = compact;
        }
        if self.panels.controls.is_none() {
            self.controls_baseline_seen = false;
        }
        self.panels.settings.compact = compact;
        if self.workers.is_some() {
            self.sync_workers(new_widgets);
        }
        log::debug!("Loaded panels {tabs:?}");
    }

    fn compact(&self) -> bool {
        self.compact_override || self.cfg.island.compact
    }

    fn update_focus(&mut self, id: Option<String>) {
        if self.focus_id == id {
            return;
        }
        self.focus_id = id;
        self.refresh_focus_icon();
    }

    fn app_icon(&mut self, id: &str) -> Option<crate::compact::AppIcon> {
        let app = self
            .desktop_apps
            .iter()
            .find(|a| a.id.eq_ignore_ascii_case(id) || a.startup_wm_class.eq_ignore_ascii_case(id))
            .or_else(|| {
                self.desktop_apps
                    .iter()
                    .find(|a| pin_matches_desktop_app(id, a))
            });
        let names = [
            app.map_or("", |a| a.icon_name.as_str()),
            app.map_or("", |a| a.id.as_str()),
            id,
        ];
        if let Some(icon) =
            self.dock
                .themed_icon(&self.cfg.general.icon_theme, &names, self.palette().text)
        {
            return Some(icon);
        }
        let path = match app.and_then(|a| a.icon_path.as_ref()) {
            Some(path) => path.clone(),
            None if !id.contains('/') => desktop::resolve_icon_path(id)?,
            None => return None,
        };
        self.dock.load_cached_icon(&path)
    }

    fn refresh_compact_icons(&mut self) {
        self.refresh_focus_icon();
        let ink = self.palette().text;
        self.tray
            .refresh_icons(&mut self.dock, &self.cfg.general.icon_theme, ink);
    }

    fn refresh_focus_icon(&mut self) {
        if !self.compact() {
            return;
        }
        self.focus_icon = self.focus_id.clone().and_then(|id| self.app_icon(&id));
        log::debug!(
            "Compact focus {:?}, icon loaded: {}",
            self.focus_id,
            self.focus_icon.is_some()
        );
        self.island_dirty = true;
    }

    pub fn spawn_background_workers(&mut self) {
        if self.compact() {
            self.tray.start(self.tx.clone());
        }
        self.workers = Some(Workers::default());
        self.sync_workers(true);
    }

    fn sync_workers(&mut self, refresh_drives: bool) {
        let compact = self.compact();
        let Some(workers) = &mut self.workers else {
            return;
        };
        if refresh_drives && let Some(widgets) = &self.panels.widgets {
            widgets.spawn_drives_refresh(self.tx.clone());
        }
        if self.panels.notifications.is_none() {
            self.readings.paused = false;
        }
        let claim =
            compact && self.cfg.notifications.claim_daemon && self.panels.notifications.is_some();
        if claim && self.server.is_none() {
            workers.notifications = None;
            match crate::notify::Server::start(self.tx.clone()) {
                Ok(server) => self.server = Some(server),
                Err(e) => log::warn!("Notification service unavailable, monitoring only: {e}"),
            }
        } else if !claim {
            self.server = None;
        }
        if self.panels.notifications.is_some() && self.server.is_none() {
            workers
                .notifications
                .get_or_insert_with(|| dbus::spawn_notification_monitor(self.tx.clone()));
        } else {
            workers.notifications = None;
        }

        let tx_mpris = self.tx.clone();
        workers
            .music
            .sync(self.panels.music.is_some(), "mpris-poll", move |stop| {
                let mut conn = None;
                let mut last_state = None::<dbus::MprisState>;
                let mut last_art_url = String::new();
                loop {
                    let st = dbus::read_mpris_state_with_conn(&mut conn);
                    let changed = last_state.as_ref() != Some(&st);
                    if changed {
                        let art = if !st.art_url.is_empty() && st.art_url != last_art_url {
                            last_art_url = st.art_url.clone();
                            crate::panels::music::load_art_from_url(&st.art_url).map(
                                |(rgba, w, h, accent)| (st.art_url.clone(), rgba, w, h, accent),
                            )
                        } else {
                            None
                        };
                        last_state = Some(st.clone());
                        tx_mpris.send(AppEvent::MprisLoaded { state: st, art });
                    }
                    if stopped(&stop, 1200) {
                        return;
                    }
                }
            });

        // The compact bar owns its warnings and connection cues independently of Controls.
        let tx_sys = self.tx.clone();
        workers.compact.sync(compact, "compact-poll", move |stop| {
            loop {
                if let Ok(text) = std::fs::read_to_string("/proc/meminfo") {
                    let (ram, swap) = crate::compact::memory(&text);
                    let battery = std::fs::read_to_string("/sys/class/power_supply/BAT0/capacity")
                        .ok()
                        .and_then(|s| s.trim().parse::<u8>().ok())
                        .filter(|n| *n <= 100);
                    tx_sys.send(AppEvent::CompactSample { ram, swap, battery });
                }
                if let Some(ssid) = crate::connections::wifi() {
                    tx_sys.send(AppEvent::WifiState(ssid));
                }
                tx_sys.send(AppEvent::ConnectionSample {
                    tailscale: crate::connections::tailscale(),
                    nordvpn: crate::connections::nordvpn(),
                });
                if stopped(&stop, 2500) {
                    return;
                }
            }
        });

        // With Controls absent, the dock only needs the microphone and battery.
        let tx_dock = self.tx.clone();
        workers.dock.sync(
            self.cfg.dock.enabled && self.panels.controls.is_none(),
            "dock-poll",
            move |stop| {
                let mut conn = None;
                let mut check_upower = true;
                loop {
                    tx_dock.send(AppEvent::DockStatus {
                        mic_muted: crate::panels::controls::read_mic_muted(),
                        battery: dbus::read_battery_cached(&mut conn, &mut check_upower),
                    });
                    if stopped(&stop, 2500) {
                        return;
                    }
                }
            },
        );
        let tx_sys = self.tx.clone();
        workers
            .controls
            .sync(self.panels.controls.is_some(), "sys-poll", move |stop| {
                let mut upower_conn = None;
                let mut check_upower = true;
                let mut last_snap = None::<ControlsSnapshot>;
                loop {
                    let snap = crate::panels::controls::collect_controls_snapshot(
                        &mut upower_conn,
                        &mut check_upower,
                    );
                    if last_snap.as_ref() != Some(&snap) {
                        last_snap = Some(snap.clone());
                        tx_sys.send(AppEvent::ControlsLoaded(snap));
                    }
                    if stopped(&stop, 2500) {
                        return;
                    }
                }
            });

        let tx_tm = self.tx.clone();
        let tm_active = Arc::clone(&self.taskmgr_active);
        workers
            .taskmgr
            .sync(self.panels.taskmgr.is_some(), "taskmgr-poll", move |stop| {
                let mut sampler = ProcSampler::new();
                let _ = sampler.sample(); // prime baseline
                if stopped(&stop, 1200) {
                    return;
                }
                let (cpu_frac, mem_frac, procs) = sampler.sample();
                tx_tm.send(AppEvent::TaskMgrSampled {
                    cpu_frac,
                    mem_frac,
                    procs,
                });
                loop {
                    if stopped(&stop, 2400) {
                        return;
                    }
                    if tm_active.load(Ordering::Relaxed) {
                        let (cpu_frac, mem_frac, procs) = sampler.sample();
                        tx_tm.send(AppEvent::TaskMgrSampled {
                            cpu_frac,
                            mem_frac,
                            procs,
                        });
                    }
                }
            });

        let tx_clip = self.tx.clone();
        workers
            .clipboard
            .sync(self.panels.clipboard.is_some(), "clip-poll", move |stop| {
                let mut last_clip = String::new();
                loop {
                    if stopped(&stop, 3000) {
                        return;
                    }
                    if let Some(cur) = crate::panels::clipboard::read_system_clipboard()
                        && !cur.is_empty()
                        && cur != last_clip
                    {
                        last_clip = cur.clone();
                        tx_clip.send(AppEvent::ClipboardUpdated(cur));
                    }
                }
            });
    }

    pub fn current_size_class(&self) -> SizeClass {
        if self.open || self.menu.is_some() {
            return SizeClass::Expanded;
        }
        if self.compact() {
            return SizeClass::Collapsed;
        }
        if let Some((kind, _)) = &self.popups.active {
            return kind.size_class();
        }
        if self.cfg.island.hide_in_fullscreen && self.desktop_state.has_fullscreen && !self.hovered
        {
            return SizeClass::Slim;
        }
        if self.desktop_state.has_maximized
            && self.cfg.island.dodge == DodgeMode::Slim
            && !self.hovered
        {
            return SizeClass::Slim;
        }
        let theme = self.palette();
        let has_music = self
            .panels
            .music
            .as_ref()
            .and_then(|p| p.live_music(&theme))
            .is_some();
        if has_music && !self.cfg.island.music_line {
            if self.cfg.island.music_title {
                return SizeClass::Music;
            }
            return SizeClass::Collapsed;
        }
        match self.cfg.island.idle {
            IdleMode::Line | IdleMode::Hidden => SizeClass::Slim,
            IdleMode::Clock => SizeClass::Idle,
            IdleMode::Pill => SizeClass::Collapsed,
        }
    }

    fn update_taskmgr_flag(&self) {
        self.taskmgr_active.store(
            self.open && self.active_panel == PanelId::TaskMgr,
            Ordering::Relaxed,
        );
    }

    fn sync_spring_targets(&mut self) {
        let sc = self.current_size_class();
        let (tw, th) = island_size_dip(&self.cfg.island, sc);
        let (tw, offset) = if self.compact() && sc == SizeClass::Collapsed {
            self.readings.layout(&self.cfg.island)
        } else {
            (tw, 0.0)
        };
        self.offset_spring.set_target(offset);
        self.width_spring.set_target(tw);
        self.height_spring.set_target(th);
    }

    pub fn set_open(&mut self, next_open: bool) {
        if self.open == next_open {
            return;
        }
        self.open = next_open;
        self.hover_enter_at = None;
        self.hover_leave_at = None;
        if !next_open {
            self.keyboard_modules = false;
            self.opened_by_click = false;
            self.dragging_slider = None;
        }
        let theme = self.palette();
        let lang = self.cfg.lang();
        let mut ctx = PanelCtx {
            cfg: &mut self.cfg,
            tx: &self.tx,
            theme: &theme,
            lang,
        };
        if next_open {
            self.panels.active_mut(self.active_panel).on_open(&mut ctx);
        } else {
            self.panels.active_mut(self.active_panel).on_close(&mut ctx);
        }
        self.sync_spring_targets();
        self.update_taskmgr_flag();
        self.island_dirty = true;
    }

    pub fn switch_panel(&mut self, next: PanelId) {
        if self.panels.get(next).is_none() {
            return;
        }
        self.hover_enter_at = None;
        self.hover_leave_at = None;
        if self.active_panel == next && self.open {
            self.island_dirty = true;
            return;
        }
        let theme = self.palette();
        let lang = self.cfg.lang();
        let mut ctx = PanelCtx {
            cfg: &mut self.cfg,
            tx: &self.tx,
            theme: &theme,
            lang,
        };
        if self.open {
            self.panels.active_mut(self.active_panel).on_close(&mut ctx);
        }
        self.active_panel = next;
        self.open = true;
        self.panels.active_mut(self.active_panel).on_open(&mut ctx);
        self.sync_spring_targets();
        self.update_taskmgr_flag();
        self.island_dirty = true;
    }

    fn open_panel_from_dock(&mut self, next: PanelId) {
        if self.panels.get(next).is_none() {
            return;
        }
        self.opened_by_click = true;
        self.hover_enter_at = None;
        self.hover_leave_at = None;
        self.switch_panel(next);
    }

    pub fn surface_dims_dip(&self) -> (f32, f32) {
        let (ew, eh) = island_size_dip(&self.cfg.island, SizeClass::Expanded);
        (ew + 24.0, eh + 20.0)
    }

    fn error_cue(&mut self, message: &'static str) {
        log::warn!("{message}");
        self.cue_error = Some((message, Instant::now() + Duration::from_secs(3)));
        self.island_dirty = true;
    }
    fn shortcut(&mut self, action: crate::ipc::Action) {
        use crate::ipc::Action as Cmd;
        log::debug!("Shortcut {action:?}");
        let target = match action {
            Cmd::Dismiss | Cmd::PauseNotifications | Cmd::Notifications => {
                Some(PanelId::Notifications)
            }
            Cmd::Append | Cmd::Scratchpad => Some(PanelId::Notes),
            Cmd::Search => Some(PanelId::Search),
            Cmd::TaskAdd => Some(PanelId::Todo),
            _ => None,
        };
        if let Some(id) = target
            && self.panels.get(id).is_none()
        {
            log::debug!("Disabled panel {id:?}");
            return;
        }
        self.island_dirty = true;
        let previous = if !matches!(action, Cmd::Dismiss | Cmd::PauseNotifications) {
            self.hover_enter_at = None;
            self.hover_leave_at = None;
            self.menu.take()
        } else {
            None
        };
        match action {
            Cmd::Dismiss | Cmd::PauseNotifications => {
                if action == Cmd::PauseNotifications {
                    self.readings.paused = !self.readings.paused;
                    log::debug!("Banners paused: {}", self.readings.paused);
                } else {
                    if let Some(server) = &self.server {
                        server.dismiss(None, 2);
                    }
                    self.panels.notifications.as_mut().unwrap().mark_read();
                }
                if matches!(
                    self.popups.active,
                    Some((PopupKind::Notification { .. }, _))
                ) {
                    self.popups.active = None;
                }
                self.popups
                    .queue
                    .retain(|item| !matches!(item, PopupKind::Notification { .. }));
            }
            Cmd::Append => {
                self.panels
                    .notes
                    .as_mut()
                    .unwrap()
                    .append(&self.cfg.general.scratchpad_file);
                self.keyboard_modules = true;
                self.opened_by_click = true;
                self.switch_panel(PanelId::Notes);
            }
            Cmd::Modules if self.open => self.set_open(false),
            Cmd::Reveal | Cmd::Modules => {
                self.keyboard_modules = true;
                self.set_open(true);
                self.opened_by_click = true;
            }
            Cmd::Search | Cmd::TaskAdd | Cmd::Scratchpad | Cmd::Notifications => {
                let panel = match action {
                    Cmd::Notifications => PanelId::Notifications,
                    Cmd::Search => {
                        self.panels.search.as_mut().unwrap().open_search();
                        PanelId::Search
                    }
                    Cmd::TaskAdd => {
                        self.panels.todo.as_mut().unwrap().input.focused = true;
                        PanelId::Todo
                    }
                    _ => {
                        self.panels.notes.as_mut().unwrap().editor.focused = true;
                        PanelId::Notes
                    }
                };
                self.keyboard_modules = true;
                self.opened_by_click = true;
                self.switch_panel(panel);
            }
            Cmd::Quit => self.quit = true,
            Cmd::Power | Cmd::Server | Cmd::Toggle | Cmd::Tray | Cmd::Windows => {
                if action == Cmd::Tray {
                    self.tray.root();
                }
                self.set_open(false);
                if previous.is_some_and(|old| old.kind == action) {
                    return;
                }
                self.menu_generation += 1;
                match crate::menu::Menu::open(
                    action,
                    self.menu_generation,
                    &self.cfg.island,
                    &self.tx,
                ) {
                    Ok(menu) => self.menu = Some(menu),
                    Err(msg) => self.error_cue(msg),
                }
            }
            Cmd::Network => {
                self.set_open(false);
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    if let Err(e) = crate::connections::network_picker() {
                        tx.send(AppEvent::CompactError(e))
                    }
                });
            }
            Cmd::Wg => {
                self.set_open(false);
                if self.nord_busy || self.nord_guard.is_some_and(|until| until > Instant::now()) {
                    return;
                }
                self.nord_busy = true;
                self.cue_error = None;
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    tx.send(AppEvent::NordResult(crate::connections::toggle_nord()))
                });
            }
        }
    }

    fn drain_events(&mut self) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.rx.try_recv() {
            changed = true;
            match &ev {
                AppEvent::Tray(event) => {
                    let ink = self.palette().text;
                    self.tray
                        .update(event, &mut self.dock, &self.cfg.general.icon_theme, ink);
                    self.island_dirty = true;
                }
                AppEvent::TrayReset => {
                    self.tray.reset();
                    self.island_dirty = true;
                }
                AppEvent::Quit => self.quit = true,
                AppEvent::Redraw => self.island_dirty = true,
                AppEvent::Shortcut(action) => self.shortcut(*action),
                AppEvent::ServiceStates {
                    generation,
                    states,
                    failed,
                } => {
                    if let Some(menu) = self.menu.as_mut()
                        && menu.generation == *generation
                    {
                        menu.states = states.clone();
                        menu.busy = false;
                        self.island_dirty = true;
                        if *failed {
                            self.menu = None;
                            self.error_cue("Service failed");
                        }
                    }
                }
                AppEvent::CompactError(message) => self.error_cue(message),
                AppEvent::WifiState(ssid) => self.wifi.observe(ssid.clone(), Instant::now()),
                AppEvent::NordResult(result) => {
                    self.nord_busy = false;
                    let now = Instant::now();
                    self.nord_guard = Some(now + Duration::from_millis(800));
                    match result {
                        Ok(active) => {
                            self.nordvpn.confirm(*active, now);
                            log::debug!("NordVPN confirmed connected={active}");
                        }
                        Err(msg) => self.error_cue(msg),
                    }
                }
                AppEvent::ConnectionSample { tailscale, nordvpn } => {
                    let now = Instant::now();
                    self.tailscale.observe(*tailscale, now);
                    if !self.nord_busy && self.nord_guard.is_none_or(|until| now >= until) {
                        self.nordvpn.observe(*nordvpn, now);
                    }
                }
                AppEvent::CompactSample { ram, swap, battery } => {
                    let next = Readings {
                        ram: *ram,
                        swap: *swap,
                        battery: *battery,
                        ..self.readings
                    };
                    if self.readings != next {
                        log::debug!("Compact readings: {next:?}");
                        self.readings = next;
                        self.island_dirty = true;
                    }
                }
                AppEvent::PaletteChanged => {
                    self.sync_palette();
                    self.refresh_compact_icons();
                    self.island_dirty = true;
                    self.dock.dirty = true;
                }
                AppEvent::ConfigReloaded => {
                    let prev_hide = self.cfg.dock.enabled && self.cfg.dock.hide_system_bar;
                    let prev_suppress = self.cfg.should_suppress_system_notifications();
                    let path = config::config_path();
                    if !path.exists() {
                        continue;
                    }
                    self.cfg = match config::load_config_from(&path) {
                        Ok(cfg) => cfg,
                        Err(e) => {
                            log::warn!("Keeping current configuration: {e}");
                            continue;
                        }
                    };
                    self.sync_fonts();
                    if self.no_dock {
                        self.cfg.dock.enabled = false;
                    }
                    if self.keep_bar {
                        self.cfg.dock.hide_system_bar = false;
                    }
                    if self.keep_notifications {
                        self.cfg.notifications.suppress_system_popups = false;
                    }
                    self.sync_modules();
                    self.sync_palette();
                    self.refresh_compact_icons();
                    self.panels.settings.sync_from_config(&self.cfg);

                    self.dock.sync_pins_and_running(
                        &self.cfg.dock,
                        &self.desktop_apps,
                        &self.desktop_state.running_classes,
                        self.desktop_state.active_app.as_deref(),
                    );
                    let next_hide = self.cfg.dock.enabled && self.cfg.dock.hide_system_bar;
                    if prev_hide != next_hide {
                        spawn_sysbar_sync(next_hide);
                    }
                    let next_suppress = self.cfg.should_suppress_system_notifications();
                    if prev_suppress != next_suppress {
                        spawn_sysnotif_sync(next_suppress);
                    }
                    self.island_dirty = true;
                    self.dock.dirty = true;
                }
                AppEvent::SyncSystemBar(hide) => {
                    spawn_sysbar_sync(*hide);
                    self.dock.dirty = true;
                }
                AppEvent::SyncSystemNotifications(suppress) => {
                    spawn_sysnotif_sync(*suppress);
                }
                AppEvent::ReminderFired { title } => {
                    if self.cfg.popups.reminders
                        && !self.panels.controls.as_ref().is_some_and(|p| p.state.dnd)
                    {
                        self.popups.push(
                            PopupKind::Reminder {
                                title: title.clone(),
                            },
                            self.open,
                        );
                        self.island_dirty = true;
                    }
                }
                AppEvent::NativeNotice(n) => {
                    if let Some(server) = &self.server {
                        if !self.cfg.popups.notifications
                            || self.panels.controls.as_ref().is_some_and(|p| p.state.dnd)
                        {
                            server.dismiss(Some(n.id), 1);
                        }
                        log::debug!("Notification {} received", n.id);
                        self.island_dirty = true;
                    }
                }
                AppEvent::NotificationAdded { app, title, body } => {
                    if self.panels.notifications.is_none() {
                        continue;
                    }
                    if !self.readings.paused
                        && self.cfg.popups.notifications
                        && !self.panels.controls.as_ref().is_some_and(|p| p.state.dnd)
                    {
                        self.popups.push(
                            PopupKind::Notification {
                                app: app.clone(),
                                title: title.clone(),
                                body: body.clone(),
                            },
                            self.open,
                        );
                    }
                    self.island_dirty = true;
                }
                AppEvent::DockStatus { mic_muted, battery }
                    if self.cfg.dock.enabled && self.panels.controls.is_none() =>
                {
                    let muted = mic_muted.unwrap_or(self.dock.mic_muted);
                    if self.dock.battery != *battery || self.dock.mic_muted != muted {
                        self.dock.battery = *battery;
                        self.dock.mic_muted = muted;
                        self.dock.dirty = true;
                    }
                }
                AppEvent::ControlsLoaded(snap) => {
                    if self.panels.controls.is_none() {
                        continue;
                    }
                    if self.dock.battery != snap.battery || self.dock.mic_muted != snap.mic_muted {
                        self.dock.battery = snap.battery;
                        self.dock.mic_muted = snap.mic_muted;
                        self.dock.dirty = true;
                    }
                    if self.controls_baseline_seen && !self.open {
                        if ((snap.volume - self.prev_snap.volume).abs() > 0.015
                            || snap.muted != self.prev_snap.muted)
                            && self.cfg.popups.volume
                        {
                            self.popups.push(
                                PopupKind::Volume {
                                    level: snap.volume,
                                    muted: snap.muted,
                                },
                                false,
                            );
                            self.island_dirty = true;
                        } else if snap.has_brightness
                            && (snap.brightness - self.prev_snap.brightness).abs() > 0.015
                            && self.cfg.popups.brightness
                        {
                            self.popups.push(
                                PopupKind::Brightness {
                                    level: snap.brightness,
                                },
                                false,
                            );
                            self.island_dirty = true;
                        } else if snap.mic_muted != self.prev_snap.mic_muted && self.cfg.popups.mic
                        {
                            self.popups.push(
                                PopupKind::Mic {
                                    muted: snap.mic_muted,
                                },
                                false,
                            );
                            self.island_dirty = true;
                        } else if let Some(bat) = snap.battery
                            && self
                                .prev_snap
                                .battery
                                .is_some_and(|p| p.charging != bat.charging)
                            && self.cfg.popups.battery
                        {
                            self.popups.push(
                                PopupKind::Battery {
                                    percent: bat.percent,
                                    charging: bat.charging,
                                },
                                false,
                            );
                            self.island_dirty = true;
                        }
                    }
                    self.prev_snap = snap.clone();
                    self.controls_baseline_seen = true;
                }
                AppEvent::FileDropped(paths) => {
                    if let Some(p) = &mut self.panels.shelf {
                        p.add_paths(paths.clone());
                    }
                    if let Some(first) = paths.first()
                        && let Some(p) = &mut self.panels.tools
                    {
                        p.set_staged_file(first.clone());
                    }
                    self.open_panel_from_dock(PanelId::Shelf);
                }
                _ => {}
            }

            let target_panel: Option<PanelId> = match &ev {
                AppEvent::MprisUpdated
                | AppEvent::MprisLoaded { .. }
                | AppEvent::LyricsFetched { .. } => Some(PanelId::Music),
                AppEvent::WeatherLoaded { .. }
                | AppEvent::WeatherFailed(_)
                | AppEvent::DrivesLoaded(_) => Some(PanelId::Widgets),
                AppEvent::CalendarSynced | AppEvent::CalendarEventsLoaded(_) => {
                    Some(PanelId::Calendar)
                }
                AppEvent::WallpapersFetched { .. } => Some(PanelId::Wallpapers),
                AppEvent::ClipboardUpdated(_) => Some(PanelId::Clipboard),
                AppEvent::Daylight(_) => Some(PanelId::Todo),
                AppEvent::NotificationAdded { .. } | AppEvent::NativeNotice(_) => {
                    Some(PanelId::Notifications)
                }
                AppEvent::ControlsRefreshed
                | AppEvent::ControlsLoaded(_)
                | AppEvent::WifiNetworksLoaded(_)
                | AppEvent::BtDevicesLoaded(_) => Some(PanelId::Controls),
                AppEvent::TaskMgrTick | AppEvent::TaskMgrSampled { .. } => Some(PanelId::TaskMgr),
                AppEvent::ToolsStatus(_) | AppEvent::ToolsFilePicked(_) => Some(PanelId::Tools),
                AppEvent::ShelfFilesPicked(_) => Some(PanelId::Shelf),
                AppEvent::ScreenTimeTick { .. } => Some(PanelId::ScreenTime),
                _ => None,
            };

            if let Some(pid) = target_panel {
                let theme = self.palette();
                let lang = self.cfg.lang();
                let mut ctx = PanelCtx {
                    cfg: &mut self.cfg,
                    tx: &self.tx,
                    theme: &theme,
                    lang,
                };
                if let Some(panel) = self.panels.get_mut(pid)
                    && panel.on_event(&ev, &mut ctx)
                    && (self.active_panel == pid
                        || matches!(pid, PanelId::Music | PanelId::Notifications))
                {
                    self.island_dirty = true;
                }
            }
        }
        changed
    }

    fn handle_island_action(&mut self, action: Action, click_x: f32) {
        match action {
            Action::SwitchPanel(id) => self.switch_panel(id),
            Action::OpenSettings => self.switch_panel(PanelId::Settings),
            Action::CollapseIsland => self.set_open(false),
            Action::MusicSeek(_) => {
                if let Some(t) = self
                    .panels
                    .music
                    .as_ref()
                    .and_then(|p| p.seek_fraction_at(click_x))
                {
                    let act = Action::MusicSeek(t);
                    self.dispatch_panel_action(&act);
                    self.dragging_slider = Some(act);
                }
            }
            Action::MusicVolume(_) => {
                if let Some(t) = self
                    .panels
                    .music
                    .as_ref()
                    .and_then(|p| p.volume_fraction_at(click_x))
                {
                    let act = Action::MusicVolume(t);
                    self.dispatch_panel_action(&act);
                    self.dragging_slider = Some(act);
                }
            }
            Action::CtrlSetVolume(_) => {
                if let Some(t) = self
                    .panels
                    .controls
                    .as_ref()
                    .and_then(|p| p.volume_fraction_at(click_x))
                {
                    let act = Action::CtrlSetVolume(t);
                    self.dispatch_panel_action(&act);
                    self.dragging_slider = Some(act);
                }
            }
            Action::CtrlSetBrightness(_) => {
                if let Some(t) = self
                    .panels
                    .controls
                    .as_ref()
                    .and_then(|p| p.brightness_fraction_at(click_x))
                {
                    let act = Action::CtrlSetBrightness(t);
                    self.dispatch_panel_action(&act);
                    self.dragging_slider = Some(act);
                }
            }
            Action::ToolsScreenshotArea
            | Action::ToolsScreenshotWindow
            | Action::ToolsScreenshotFull => {
                self.dispatch_panel_action(&action);
                self.set_open(false);
            }
            Action::SearchToggleDockPin(idx) => {
                self.toggle_desktop_app_pin(idx);
            }
            Action::SettingsImportSystemPins => {
                self.import_system_panel_pins();
            }
            other => {
                self.dispatch_panel_action(&other);
                if matches!(
                    other,
                    Action::SettingsTogglePanel(_) | Action::SettingsToggleDock
                ) {
                    self.sync_modules();
                }
                if matches!(
                    other,
                    Action::SettingsToggleDock
                        | Action::SettingsSetDockEdge(_)
                        | Action::SettingsToggleDockFloating
                        | Action::SettingsToggleHideSystemBar
                        | Action::SettingsSetDockHide(_)
                ) {
                    if matches!(other, Action::SettingsToggleDock) && self.cfg.dock.enabled {
                        self.dock.sync_pins_and_running(
                            &self.cfg.dock,
                            &self.desktop_apps,
                            &self.desktop_state.running_classes,
                            self.desktop_state.active_app.as_deref(),
                        );
                    }
                    self.dock.dirty = true;
                }
            }
        }
    }

    pub fn sync_dock_and_search_pins(&mut self) {
        if let Some(p) = &mut self.panels.search {
            p.set_pinned_keys(&self.cfg.dock.pins);
        }
        self.dock.sync_pins_and_running(
            &self.cfg.dock,
            &self.desktop_apps,
            &self.desktop_state.running_classes,
            self.desktop_state.active_app.as_deref(),
        );
        self.dock.dirty = true;
        self.island_dirty = true;
    }

    pub fn toggle_desktop_app_pin(&mut self, app_idx: usize) {
        let apps = if let Some(search) = &self.panels.search
            && !search.apps.is_empty()
        {
            &search.apps
        } else {
            &self.desktop_apps
        };
        let Some(app) = apps.get(app_idx).cloned() else {
            return;
        };
        let resolved = crate::dock::resolve_pin_indices(&self.cfg.dock.pins, apps);
        let was_pinned = resolved.contains(&Some(app_idx))
            || self
                .cfg
                .dock
                .pins
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&app.id));
        if was_pinned {
            let mut idx = 0usize;
            self.cfg.dock.pins.retain(|p| {
                let matched_here = resolved.get(idx).copied().flatten() == Some(app_idx)
                    || p.eq_ignore_ascii_case(&app.id);
                idx += 1;
                !matched_here
            });
        } else {
            self.cfg.dock.pins.push(app.id.clone());
        }
        self.cfg.dock.pins_customized = true;
        let _ = config::save_config(&self.cfg);
        self.sync_dock_and_search_pins();
    }

    fn pin_dock_item(&mut self, idx: usize) {
        let Some(item) = self.dock.items.get(idx).cloned() else {
            return;
        };
        let key = if let Some(d_idx) = item.desktop_idx
            && let Some(app) = self.dock.desktop_apps.get(d_idx)
        {
            app.id.clone()
        } else if let Some(cls) = item.wm_class.as_ref().filter(|s| !s.is_empty()) {
            cls.to_ascii_lowercase()
        } else {
            item.id.clone()
        };
        if !key.is_empty()
            && !self
                .cfg
                .dock
                .pins
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&key))
        {
            self.cfg.dock.pins.push(key);
            self.cfg.dock.pins_customized = true;
            let _ = config::save_config(&self.cfg);
            self.sync_dock_and_search_pins();
        }
    }

    fn unpin_dock_item(&mut self, idx: usize) {
        let Some(item) = self.dock.items.get(idx).cloned() else {
            return;
        };
        let desktop_app = item
            .desktop_idx
            .and_then(|d| self.dock.desktop_apps.get(d))
            .cloned();
        let before = self.cfg.dock.pins.len();
        self.cfg.dock.pins.retain(|p| {
            if let Some(pk) = &item.pin_key
                && p.eq_ignore_ascii_case(pk)
            {
                return false;
            }
            if let Some(app) = &desktop_app
                && pin_matches_desktop_app(p, app)
            {
                return false;
            }
            !p.eq_ignore_ascii_case(&item.id)
        });
        if self.cfg.dock.pins.len() != before || !self.cfg.dock.pins_customized {
            self.cfg.dock.pins_customized = true;
            let _ = config::save_config(&self.cfg);
            self.sync_dock_and_search_pins();
        }
    }

    fn move_dock_pin(&mut self, idx: usize, delta: isize) {
        let Some(pin_key) = self.dock.items.get(idx).and_then(|it| it.pin_key.clone()) else {
            return;
        };
        let Some(pos) = self
            .cfg
            .dock
            .pins
            .iter()
            .position(|p| p.eq_ignore_ascii_case(&pin_key))
        else {
            return;
        };
        let target_idx = if delta < 0 {
            self.dock
                .items
                .get(idx.saturating_sub(1))
                .and_then(|it| it.pin_key.as_deref())
                .and_then(|prev_key| {
                    self.cfg
                        .dock
                        .pins
                        .iter()
                        .position(|p| p.eq_ignore_ascii_case(prev_key))
                })
        } else {
            self.dock
                .items
                .get(idx + 1)
                .filter(|it| it.pinned)
                .and_then(|it| it.pin_key.as_deref())
                .and_then(|next_key| {
                    self.cfg
                        .dock
                        .pins
                        .iter()
                        .position(|p| p.eq_ignore_ascii_case(next_key))
                })
        };
        let other_pos = target_idx.unwrap_or_else(|| {
            (pos as isize + delta).clamp(0, self.cfg.dock.pins.len() as isize - 1) as usize
        });
        if other_pos != pos {
            self.cfg.dock.pins.swap(pos, other_pos);
            self.cfg.dock.pins_customized = true;
            let _ = config::save_config(&self.cfg);
            self.sync_dock_and_search_pins();
        }
    }

    pub fn import_system_panel_pins(&mut self) {
        let detected = desktop::detect_system_panel_pins();
        if !detected.is_empty() {
            self.cfg.dock.pins = detected;
            self.cfg.dock.pins_customized = false;
            let _ = config::save_config(&self.cfg);
            self.sync_dock_and_search_pins();
        }
    }

    fn handle_dock_context_action(&mut self, action: Action) {
        match action {
            Action::DockCtxActivate(idx) => {
                if let Some(cls) = self.dock.items.get(idx).and_then(|it| it.wm_class.clone()) {
                    self.pending_window_action = Some(WindowAction::Activate(cls));
                    for (i, it) in self.dock.items.iter_mut().enumerate() {
                        it.active = i == idx;
                    }
                    self.dock.dirty = true;
                }
            }
            Action::DockCtxMinimize(idx) => {
                if let Some(cls) = self.dock.items.get(idx).and_then(|it| it.wm_class.clone()) {
                    self.pending_window_action = Some(WindowAction::Minimize(cls));
                    if let Some(it) = self.dock.items.get_mut(idx) {
                        it.active = false;
                    }
                    self.dock.dirty = true;
                }
            }
            Action::DockCtxNewWindow(idx) => {
                self.dock.launch_item(idx);
            }
            Action::DockCtxPin(idx) => {
                self.pin_dock_item(idx);
            }
            Action::DockCtxUnpin(idx) => {
                self.unpin_dock_item(idx);
            }
            Action::DockCtxMovePrev(idx) => {
                self.move_dock_pin(idx, -1);
            }
            Action::DockCtxMoveNext(idx) => {
                self.move_dock_pin(idx, 1);
            }
            Action::DockCtxCloseWindow(idx) => {
                if let Some(cls) = self.dock.items.get(idx).and_then(|it| it.wm_class.clone()) {
                    self.pending_window_action = Some(WindowAction::Close(cls));
                }
            }
            Action::DockLauncher => {
                if let Some(p) = &mut self.panels.search {
                    p.open_launcher();
                }
                self.open_panel_from_dock(PanelId::Search);
            }
            Action::DockCtxImportSystemPins => {
                self.import_system_panel_pins();
            }
            Action::DockCtxOpenSettings => {
                self.panels.settings.section = 3;
                self.panels.settings.sync_from_config(&self.cfg);
                self.open_panel_from_dock(PanelId::Settings);
            }
            Action::SettingsToggleDockFloating => {
                self.cfg.dock.floating = !self.cfg.dock.floating;
                self.panels.settings.sync_from_config(&self.cfg);
                let _ = config::save_config(&self.cfg);
                self.dock.dirty = true;
                self.island_dirty = true;
            }
            Action::SettingsToggleDock => {
                self.cfg.dock.enabled = !self.cfg.dock.enabled;
                self.panels.settings.sync_from_config(&self.cfg);
                let _ = config::save_config(&self.cfg);
                self.tx.send(AppEvent::SyncSystemBar(
                    self.cfg.dock.enabled && self.cfg.dock.hide_system_bar,
                ));
                self.dock.dirty = true;
                self.island_dirty = true;
            }
            _ => {}
        }
    }

    fn dispatch_panel_action(&mut self, action: &Action) {
        let theme = self.palette();
        let lang = self.cfg.lang();
        let mut ctx = PanelCtx {
            cfg: &mut self.cfg,
            tx: &self.tx,
            theme: &theme,
            lang,
        };
        if self
            .panels
            .active_mut(self.active_panel)
            .on_action(action, &mut ctx)
        {
            self.island_dirty = true;
        }
    }

    /// Compact mode follows the animated edges. Other modes use a generous target
    /// rectangle so hover stays stable while transitioning between panels.
    pub fn target_input_rect_dip(&self, sc: SizeClass, hidden_oled: bool) -> RectF {
        let (surf_w, surf_h) = self.surface_dims_dip();
        if self.compact() && sc == SizeClass::Collapsed {
            return self.animated_rect(sc);
        }
        if self.is_island_hidden_fullscreen() {
            return RectF::new((surf_w - 160.0) * 0.5, 0.0, 160.0, 8.0);
        }
        if hidden_oled {
            return RectF::new((surf_w - 172.0) * 0.5, 0.0, 172.0, 14.0);
        }
        let (tw, th) = island_size_dip(&self.cfg.island, sc);
        let top_y = match (self.cfg.island.shape, sc) {
            (_, SizeClass::Slim) | (Shape::Hanging, _) => 0.0,
            (Shape::Floating, _) => self.cfg.island.top_offset,
        };
        if sc == SizeClass::Expanded {
            let x = ((surf_w - tw) * 0.5 - 6.0).max(0.0);
            let w = (tw + 12.0).min(surf_w - x);
            let h = (top_y + th + 8.0).min(surf_h);
            RectF::new(x, 0.0, w, h)
        } else {
            let w = (tw.max(168.0) + 16.0).min(surf_w);
            let x = ((surf_w - w) * 0.5).max(0.0);
            let h = (top_y + th + 8.0).max(34.0).min(surf_h);
            RectF::new(x, 0.0, w, h)
        }
    }

    fn animated_rect(&self, sc: SizeClass) -> RectF {
        let (surf_w, _) = self.surface_dims_dip();
        let y = match (self.cfg.island.shape, sc) {
            (_, SizeClass::Slim) | (Shape::Hanging, _) => 0.0,
            (Shape::Floating, _) => self.cfg.island.top_offset,
        };
        let w = self.width_spring.value;
        RectF::new(
            (surf_w - w) * 0.5 + self.offset_spring.value,
            y,
            w,
            self.height_spring.value,
        )
    }

    /// Renders the island into `self.island_painter` and returns `(w_px, h_px, input_rect_dip, want_kb, bgra)`.
    pub fn draw_island_frame(
        &mut self,
        scale: f32,
        override_size: Option<SizeClass>,
        demo_clock: Option<(&str, &str)>,
    ) -> (u32, u32, Option<RectF>, bool, Vec<u8>) {
        self.island_dirty = false;
        self.island_hits.clear();
        self.notice_rect = None;
        self.tray_strip = RectF::default();

        let (surf_w, surf_h) = self.surface_dims_dip();
        let w_px = (surf_w * scale).round() as u32;
        let h_px = (surf_h * scale).round() as u32;
        self.island_painter.begin_frame(w_px, h_px, scale);

        let sc = override_size.unwrap_or_else(|| self.current_size_class());
        let mut rect = self.animated_rect(sc);
        if let Some(ov) = override_size {
            let (w, h) = island_size_dip(&self.cfg.island, ov);
            rect = RectF::new((surf_w - w) * 0.5, rect.y, w, h);
        }
        let sh = shoulder_dip(&self.cfg.island, sc);
        let rad = corner_radius(&self.cfg.island, sc, 1.0);
        let theme = self.palette();
        let lang = self.cfg.lang();

        let hidden_oled = !self.compact()
            && !self.open
            && self.popups.active.is_none()
            && !self.hovered
            && self.cfg.island.idle == IdleMode::Hidden
            && override_size.is_none();

        if !hidden_oled {
            self.island_painter
                .draw_island_shell(rect, self.cfg.island.shape, rad, sh, &theme);

            if let Some(menu) = &self.menu {
                menu.draw(&mut self.island_painter, rect, &theme, &self.tray);
            } else if sc == SizeClass::Expanded {
                self.draw_expanded_contents(rect, sh, &theme, lang);
            } else if sc.is_popup() {
                self.popups
                    .draw(&mut self.island_painter, rect, &theme, lang);
            } else if sc == SizeClass::Collapsed && self.compact() {
                self.readings.draw(
                    &mut self.island_painter,
                    rect,
                    &self.cfg.island,
                    &theme,
                    self.focus_icon.as_ref(),
                    self.preview_start.is_some(),
                );
                self.tray_strip = self.readings.tray_strip(surf_w, rect, &self.cfg.island);
                self.tray
                    .draw_strip(&mut self.island_painter, self.tray_strip, &theme);
                if !self.readings.paused
                    && let Some(server) = &mut self.server
                {
                    self.notice_rect = server.draw(&mut self.island_painter, rect, &theme);
                }
            } else if sc != SizeClass::Slim {
                self.draw_collapsed_contents(rect, sh, &theme, lang, demo_clock);
            }
        }

        let input_rect = self.target_input_rect_dip(sc, hidden_oled);
        self.last_island_input_rect = Some(input_rect);
        let want_kb = self.menu.is_some() || self.open;
        let bgra = self.island_painter.to_bgra_premul();
        (w_px, h_px, Some(input_rect), want_kb, bgra)
    }

    fn draw_collapsed_contents(
        &mut self,
        rect: RectF,
        sh: f32,
        theme: &ThemeColors,
        lang: Lang,
        demo_clock: Option<(&str, &str)>,
    ) {
        let inner = RectF::new(
            rect.x + sh + 10.0,
            rect.y + 3.0,
            rect.w - 2.0 * sh - 20.0,
            rect.h - 6.0,
        );
        if let Some(live) = self.panels.music.as_ref().and_then(|p| p.live_music(theme)) {
            let art_s = (inner.h - 2.0).max(16.0);
            let art_r = RectF::new(inner.x, inner.cy() - art_s * 0.5, art_s, art_s);
            if let Some((rgba, aw, ah)) = &live.art_rgba {
                self.island_painter
                    .draw_image_rounded(art_r, 6.0, rgba, *aw, *ah);
            } else {
                self.island_painter
                    .fill_rounded_rect(art_r, 6.0, live.color.scale_alpha(0.3));
                icons::draw_icon(
                    &mut self.island_painter,
                    Icon::Music,
                    art_r.inset(3.0),
                    live.color,
                );
            }
            let title_x = art_r.right() + 8.0;
            let right_w = 56.0;
            let text_w = (inner.right() - right_w - title_x - 4.0).max(20.0);
            self.island_painter.draw_text(
                RectF::new(title_x, inner.y, text_w, inner.h),
                &format!("{} — {}", live.title, live.artist),
                11.0,
                FontWeight::SemiBold,
                theme.text,
                TextAlign::Left,
            );
            let now = Local::now();
            let t_str = demo_clock
                .map(|(t, _)| t.to_string())
                .unwrap_or_else(|| now.format("%H:%M").to_string());
            self.island_painter.draw_text(
                RectF::new(inner.right() - right_w, inner.y, right_w, inner.h),
                &t_str,
                11.0,
                FontWeight::Bold,
                live.color,
                TextAlign::Right,
            );
            return;
        }

        if let Some(cd) = self.panels.widgets.as_ref().and_then(|p| p.countdown()) {
            icons::draw_icon(
                &mut self.island_painter,
                Icon::Timer,
                RectF::new(inner.x + 2.0, inner.cy() - 7.0, 14.0, 14.0),
                theme.accent,
            );
            self.island_painter.draw_text(
                RectF::new(inner.x + 20.0, inner.y, inner.w - 24.0, inner.h),
                &cd,
                11.5,
                FontWeight::Bold,
                theme.text,
                TextAlign::Center,
            );
            return;
        }

        let now = Local::now();
        let (time_s, date_s) = match demo_clock {
            Some((t, d)) => (t.to_string(), d.to_string()),
            None => (
                now.format("%H:%M").to_string(),
                format!(
                    "{} {} {}",
                    i18n::weekday_short(lang, now.weekday()),
                    now.format("%d"),
                    i18n::month_name(lang, now.month())
                        .chars()
                        .take(3)
                        .collect::<String>()
                ),
            ),
        };
        let badge = self
            .panels
            .notifications
            .as_ref()
            .and_then(|p| p.strip_indicator(theme));
        let right_pad = if badge.is_some() { 26.0 } else { 0.0 };
        let avail_w = inner.w - right_pad;
        let time_w = avail_w * 0.40;
        let date_w = avail_w - time_w - 6.0;
        self.island_painter.draw_text(
            RectF::new(inner.x, inner.y, time_w, inner.h),
            &time_s,
            11.5,
            FontWeight::Bold,
            theme.text,
            TextAlign::Right,
        );
        self.island_painter.draw_text(
            RectF::new(inner.x + time_w + 6.0, inner.y, date_w, inner.h),
            &date_s,
            11.0,
            FontWeight::Regular,
            theme.subtext,
            TextAlign::Left,
        );
        if let Some(ind) = badge
            && let Some(cnt) = ind.badge
        {
            let br = RectF::new(inner.right() - 18.0, inner.cy() - 8.0, 18.0, 16.0);
            self.island_painter.fill_rounded_rect(br, 8.0, theme.accent);
            self.island_painter.draw_text(
                br,
                &cnt,
                9.5,
                FontWeight::Bold,
                Rgba(16, 18, 24, 255),
                TextAlign::Center,
            );
        }
    }

    fn draw_expanded_contents(&mut self, rect: RectF, sh: f32, theme: &ThemeColors, lang: Lang) {
        if rect.h < 42.0 || rect.w < 220.0 {
            return;
        }
        if self.active_panel == PanelId::Settings {
            self.panels.settings.sync_from_config(&self.cfg);
        }
        let tabs = panel_order(&self.cfg.panels, self.compact());
        let body_x = rect.x + sh + 12.0;
        let body_w = (rect.w - 2.0 * sh - 24.0).max(200.0);

        // Top tab bar (centered icons + settings gear on right)
        let tab_count = tabs.len() + 1; // + Settings
        let slot_w = (body_w / tab_count as f32).min(31.0);
        let row_w = slot_w * tab_count as f32;
        let start_x = body_x + (body_w - row_w) * 0.5;
        let tab_y = rect.y + 8.0;

        for (i, id) in tabs.iter().enumerate() {
            let r = RectF::new(start_x + i as f32 * slot_w, tab_y, slot_w, 26.0);
            let active = *id == self.active_panel;
            icons::draw_icon(
                &mut self.island_painter,
                id.icon(),
                RectF::new(r.cx() - 8.0, r.y + 3.0, 16.0, 16.0),
                if active { theme.text } else { theme.subtext },
            );
            if active {
                self.island_painter
                    .fill_circle(r.cx(), r.bottom() - 1.5, 2.2, theme.text);
            }
            self.island_hits
                .push(HitRegion::new(r, Action::SwitchPanel(*id)));
        }

        // Settings icon at end of tab strip
        let set_r = RectF::new(start_x + tabs.len() as f32 * slot_w, tab_y, slot_w, 26.0);
        let set_active = self.active_panel == PanelId::Settings;
        icons::draw_icon(
            &mut self.island_painter,
            Icon::Settings,
            RectF::new(set_r.cx() - 8.0, set_r.y + 3.0, 16.0, 16.0),
            if set_active {
                theme.text
            } else {
                theme.subtext
            },
        );
        if set_active {
            self.island_painter
                .fill_circle(set_r.cx(), set_r.bottom() - 1.5, 2.2, theme.text);
        }
        self.island_hits
            .push(HitRegion::new(set_r, Action::OpenSettings));

        // Panel content area (wait until shell height is large enough to avoid painting past border)
        let content_h = rect.bottom() - rect.y - 54.0;
        if content_h < 108.0 {
            return;
        }
        let content_area = RectF::new(body_x + 4.0, rect.y + 42.0, body_w - 8.0, content_h);
        self.panels.active_mut(self.active_panel).draw(
            &mut self.island_painter,
            content_area,
            theme,
            lang,
            &mut self.island_hits,
        );
    }
}

fn spawn_sysbar_sync(hide: bool) {
    std::thread::Builder::new()
        .name("sysbar-sync".into())
        .spawn(move || {
            if hide {
                let _ = sysbar::hide_system_bar();
            } else {
                let _ = sysbar::restore_system_bar();
            }
        })
        .ok();
}

fn spawn_sysnotif_sync(suppress: bool) {
    std::thread::Builder::new()
        .name("sysnotif-sync".into())
        .spawn(move || {
            if suppress {
                let _ = sysnotif::suppress_system_notifications();
            } else {
                let _ = sysnotif::restore_system_notifications();
            }
        })
        .ok();
}

impl PlatformHost for App {
    fn exclusive_keyboard(&self) -> bool {
        self.menu.is_some() || self.keyboard_modules
    }

    fn handle_input(&mut self, input: PlatformInput) {
        if let Some(menu) = self.menu.as_mut() {
            match &input {
                PlatformInput::Key(_) | PlatformInput::Char(_) => {
                    let close = if menu.kind == crate::ipc::Action::Tray {
                        self.tray.input(&input, &self.tx)
                    } else {
                        menu.input(&input, &mut self.cfg.island, &self.tx)
                    };
                    if close {
                        if let Some(index) = menu.picked {
                            self.picked_window = Some((menu.generation, index));
                        }
                        self.menu = None;
                    }
                    self.island_dirty = true;
                    return;
                }
                PlatformInput::FocusedApp(_)
                | PlatformInput::DesktopState(_)
                | PlatformInput::MonitorChanged(_) => {}
                _ => return,
            }
        }
        match input {
            PlatformInput::PointerEnter { role, x, y } => match role {
                WindowRole::Island => {
                    if self.tray_strip.contains(x, y)
                        || self.notice_rect.is_some_and(|r| r.contains(x, y))
                    {
                        return;
                    }
                    let was_hovered = self.hovered;
                    self.hovered = true;
                    self.hover_leave_at = None;
                    if !self.open {
                        if self.hover_enter_at.is_none() {
                            self.hover_enter_at = Some(Instant::now());
                        }
                        if !was_hovered {
                            self.island_dirty = true;
                        }
                    }
                    let _ = (x, y);
                }
                WindowRole::Dock => {
                    self.dock.hover_pos = Some((x, y));
                    self.dock.dirty = true;
                }
            },
            PlatformInput::PointerLeave { role } => match role {
                WindowRole::Island => {
                    let was_hovered = self.hovered;
                    self.hovered = false;
                    self.hover_enter_at = None;
                    self.dragging_slider = None;
                    if self.open {
                        self.hover_leave_at = Some(Instant::now());
                    } else {
                        self.hover_leave_at = None;
                        if was_hovered {
                            self.island_dirty = true;
                        }
                    }
                }
                WindowRole::Dock => {
                    self.dock.hover_pos = None;
                    self.dock.dirty = true;
                }
            },
            PlatformInput::PointerMove { role, x, y } => match role {
                WindowRole::Island => {
                    if self.tray_strip.contains(x, y)
                        || self.notice_rect.is_some_and(|r| r.contains(x, y))
                    {
                        self.hover_enter_at = None;
                        self.hovered = false;
                        return;
                    }
                    let inside = self.last_island_input_rect.is_none_or(|r| r.contains(x, y));
                    if inside && !self.hovered {
                        self.hovered = true;
                        self.hover_leave_at = None;
                        if !self.open && self.hover_enter_at.is_none() {
                            self.hover_enter_at = Some(Instant::now());
                            self.island_dirty = true;
                        }
                    }
                    if let Some(drag) = &self.dragging_slider {
                        let next_act = match drag {
                            Action::MusicSeek(_) => self
                                .panels
                                .music
                                .as_ref()
                                .and_then(|p| p.seek_fraction_at(x))
                                .map(Action::MusicSeek),
                            Action::MusicVolume(_) => self
                                .panels
                                .music
                                .as_ref()
                                .and_then(|p| p.volume_fraction_at(x))
                                .map(Action::MusicVolume),
                            Action::CtrlSetVolume(_) => self
                                .panels
                                .controls
                                .as_ref()
                                .and_then(|p| p.volume_fraction_at(x))
                                .map(Action::CtrlSetVolume),
                            Action::CtrlSetBrightness(_) => self
                                .panels
                                .controls
                                .as_ref()
                                .and_then(|p| p.brightness_fraction_at(x))
                                .map(Action::CtrlSetBrightness),
                            _ => None,
                        };
                        if let Some(a) = next_act {
                            self.dispatch_panel_action(&a);
                        }
                    }
                }
                WindowRole::Dock => {
                    self.dock.hover_pos = Some((x, y));
                    self.dock.dirty = true;
                }
            },
            PlatformInput::ButtonPress { role, x, y, button } => match role {
                WindowRole::Island => {
                    if self.tray_strip.contains(x, y) && matches!(button, 1 | 3) {
                        let index = ((x - self.tray_strip.x) / 24.) as usize;
                        self.shortcut(crate::ipc::Action::Tray);
                        if self.tray.click_slot(index, button, &self.tx) {
                            self.menu = None;
                        }
                        self.island_dirty = true;
                        return;
                    }
                    if self.notice_rect.is_some_and(|r| r.contains(x, y)) {
                        if let Some(server) = &self.server {
                            server.click(x, y, button);
                        }
                        self.island_dirty = true;
                        return;
                    }
                    self.dock.close_context_menu();
                    if button == 1 {
                        self.hovered = true;
                        self.hover_enter_at = None;
                        self.hover_leave_at = None;
                        if !self.open {
                            self.opened_by_click = true;
                            self.set_open(true);
                        } else if let Some(hit) = find_hit(&self.island_hits, x, y).cloned() {
                            self.handle_island_action(hit.action, x);
                        }
                    } else if button == 3 && self.open {
                        self.set_open(false);
                    }
                }
                WindowRole::Dock => {
                    if button == 3 {
                        self.dock
                            .open_context_menu(x, y, &self.cfg.dock, self.cfg.lang());
                        return;
                    }
                    if button == 1 && self.dock.context_menu.is_some() {
                        let menu_hit = find_hit(&self.dock.menu_hits, x, y).cloned();
                        self.dock.close_context_menu();
                        if let Some(hit) = menu_hit {
                            self.handle_dock_context_action(hit.action);
                        }
                        return;
                    }
                    if button == 1
                        && let Some(hit) = find_hit(&self.dock.hits, x, y).cloned()
                    {
                        match hit.action {
                            Action::DockLauncher => {
                                if let Some(p) = &mut self.panels.search {
                                    p.open_launcher();
                                }
                                self.open_panel_from_dock(PanelId::Search);
                            }
                            Action::DockSearch => {
                                if let Some(p) = &mut self.panels.search {
                                    p.open_search();
                                }
                                self.open_panel_from_dock(PanelId::Search);
                            }
                            Action::DockClock => {
                                self.open_panel_from_dock(PanelId::Calendar);
                            }
                            Action::DockOpenControls => {
                                self.open_panel_from_dock(PanelId::Controls);
                            }
                            Action::DockToggleMic => {
                                self.dock.mic_muted = !self.dock.mic_muted;
                                if let Some(p) = &mut self.panels.controls {
                                    p.state.mic_muted = self.dock.mic_muted;
                                }
                                crate::panels::controls::set_mic_mute(self.dock.mic_muted);
                                self.dock.dirty = true;
                                if !self.open && self.cfg.popups.mic {
                                    self.popups.push(
                                        PopupKind::Mic {
                                            muted: self.dock.mic_muted,
                                        },
                                        false,
                                    );
                                    self.island_dirty = true;
                                }
                            }
                            Action::DockLaunchApp(idx) => {
                                if let Some(item) = self.dock.items.get(idx)
                                    && item.running
                                    && let Some(cls) = item.wm_class.clone()
                                {
                                    if item.active {
                                        self.pending_window_action =
                                            Some(WindowAction::Minimize(cls));
                                        if let Some(it) = self.dock.items.get_mut(idx) {
                                            it.active = false;
                                        }
                                    } else {
                                        self.pending_window_action =
                                            Some(WindowAction::Activate(cls));
                                        for (i, it) in self.dock.items.iter_mut().enumerate() {
                                            it.active = i == idx;
                                        }
                                    }
                                    self.dock.dirty = true;
                                } else {
                                    self.dock.launch_item(idx);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            },
            PlatformInput::ButtonRelease {
                role: WindowRole::Island,
                ..
            } => {
                self.dragging_slider = None;
            }
            PlatformInput::ButtonRelease { .. } => {}
            PlatformInput::Scroll {
                role: WindowRole::Island,
                delta_y,
            } => {
                if self.panels.active_mut(self.active_panel).on_wheel(delta_y) {
                    self.island_dirty = true;
                }
            }
            PlatformInput::Scroll { .. } => {}
            PlatformInput::Char(ch) => {
                let theme = self.palette();
                let lang = self.cfg.lang();
                let mut ctx = PanelCtx {
                    cfg: &mut self.cfg,
                    tx: &self.tx,
                    theme: &theme,
                    lang,
                };
                if self
                    .panels
                    .active_mut(self.active_panel)
                    .on_char(ch, &mut ctx)
                {
                    self.island_dirty = true;
                }
            }
            PlatformInput::Key(key) => {
                if self.open && matches!(key, Key::Tab | Key::BackTab) {
                    let tabs = panel_order(&self.cfg.panels, self.compact());
                    let n = tabs.len();
                    if n == 0 {
                        return;
                    }
                    let index = match (tabs.iter().position(|id| *id == self.active_panel), key) {
                        (Some(i), Key::BackTab) => (i + n - 1) % n,
                        (Some(i), _) => (i + 1) % n,
                        (None, Key::BackTab) => n - 1,
                        _ => 0,
                    };
                    log::debug!("Module {:?}", tabs[index]);
                    self.switch_panel(tabs[index]);
                    return;
                }
                if key == Key::Escape && self.dock.close_context_menu() {
                    return;
                }
                if key == Key::Escape
                    && self.open
                    && !self.panels.active(self.active_panel).holds_open()
                {
                    self.set_open(false);
                    return;
                }
                let theme = self.palette();
                let lang = self.cfg.lang();
                let mut ctx = PanelCtx {
                    cfg: &mut self.cfg,
                    tx: &self.tx,
                    theme: &theme,
                    lang,
                };
                if self
                    .panels
                    .active_mut(self.active_panel)
                    .on_key(key, &mut ctx)
                {
                    if self.keyboard_modules
                        && key == Key::Enter
                        && self.active_panel == PanelId::Search
                    {
                        self.set_open(false);
                    }
                    self.island_dirty = true;
                }
            }
            PlatformInput::DropFiles(paths) => {
                if let Some(p) = &mut self.panels.shelf {
                    p.add_paths(paths);
                }
                self.open_panel_from_dock(PanelId::Shelf);
            }
            PlatformInput::FocusedApp(id) => self.update_focus(id),
            PlatformInput::DesktopState(ws) => {
                self.update_focus(ws.active_app.clone());
                let prev_full = self.desktop_state.has_fullscreen;
                let prev_max = self.desktop_state.has_maximized;
                if ws.active_app != self.desktop_state.active_app {
                    self.dock.close_context_menu();
                }
                self.dock.sync_pins_and_running(
                    &self.cfg.dock,
                    &self.desktop_apps,
                    &ws.running_classes,
                    ws.active_app.as_deref(),
                );
                self.desktop_state = ws;
                if prev_full != self.desktop_state.has_fullscreen
                    || prev_max != self.desktop_state.has_maximized
                {
                    self.island_dirty = true;
                    self.dock.dirty = true;
                }
            }
            PlatformInput::MonitorChanged(_) => {
                self.island_dirty = true;
                self.dock.dirty = true;
            }
        }
    }

    fn tick(&mut self, dt_secs: f32) -> bool {
        let mut changed = self.drain_events();
        if self.compact() {
            let now = Instant::now();
            let next = if let Some(start) = self.preview_start {
                Readings::preview(start.elapsed().as_secs())
            } else {
                Readings {
                    tray_slots: self.tray.slots(),
                    dictation: self.tray.visible(now),
                    wifi: self.wifi.visible(now).filter(|_| self.cfg.island.show_wifi),
                    tailscale: self
                        .tailscale
                        .visible(now)
                        .filter(|_| self.cfg.island.show_mesh),
                    nordvpn: self
                        .nordvpn
                        .visible(now)
                        .filter(|_| self.cfg.island.show_privacy && !self.nord_busy),
                    error: self
                        .cue_error
                        .filter(|(_, until)| now < *until)
                        .map(|(msg, _)| msg),
                    ..self.readings
                }
            };
            if next != self.readings {
                if next.wifi != self.readings.wifi {
                    log::debug!("Wi-Fi cue {:?}", next.wifi);
                }
                self.readings = next;
                self.island_dirty = true;
                changed = true;
            }
        }

        // Accurate wall-clock screen time recording + batched disk flushes
        if self.last_screentime_tick.elapsed() >= Duration::from_secs(1) {
            let secs = self.last_screentime_tick.elapsed().as_secs();
            self.last_screentime_tick += Duration::from_secs(secs);
            if let Some(p) = &mut self.panels.screentime {
                if let Some(ref active_app) = self.desktop_state.active_app {
                    p.record_seconds(active_app, secs);
                }
                p.flush_if_due(false);
            }
            if let Some(p) = &mut self.panels.notes {
                p.flush_if_due(false);
            }
        }

        // Interpolate active track progress smoothly between 1.2s MPRIS polls
        if let Some(p) = &mut self.panels.music {
            p.advance_playback(dt_secs);
        }

        // Hover expand / collapse timers
        if !self.open
            && let Some(t0) = self.hover_enter_at
            && t0.elapsed() >= Duration::from_millis(u64::from(self.cfg.island.hover_delay_ms))
        {
            self.hover_enter_at = None;
            self.opened_by_click = false;
            self.set_open(true);
            changed = true;
        }
        if self.open
            && !self.keyboard_modules
            && !self.hovered
            && !self.panels.active(self.active_panel).holds_open()
            && self.dragging_slider.is_none()
            && let Some(t0) = self.hover_leave_at
            && t0.elapsed() >= Duration::from_millis(u64::from(self.cfg.island.collapse_delay_ms))
        {
            self.hover_leave_at = None;
            self.set_open(false);
            changed = true;
        }

        if self.server.as_ref().is_some_and(|s| s.tick()) {
            self.island_dirty = true;
            changed = true;
        }
        if self.popups.tick(self.cfg.popups.duration_ms, self.open) {
            self.island_dirty = true;
            changed = true;
        }
        if self
            .panels
            .widgets
            .as_mut()
            .is_some_and(|p| p.tick_timer(&self.tx))
        {
            self.island_dirty = true;
            changed = true;
        }
        if let Some(p) = &mut self.panels.calendar {
            p.check_due_reminders(&self.tx);
        }

        // Refresh clock every minute
        let min = Local::now().timestamp() / 60;
        if min != self.last_minute_drawn {
            self.last_minute_drawn = min;
            self.island_dirty = true;
            self.dock.dirty = true;
            changed = true;
        }

        self.sync_spring_targets();
        let w_anim = self.width_spring.step(dt_secs);
        let h_anim = self.height_spring.step(dt_secs);
        let offset_anim = self.offset_spring.step(dt_secs);
        if w_anim || h_anim || offset_anim {
            self.island_dirty = true;
            changed = true;
        }
        if self.tab_spring.step(dt_secs) {
            self.island_dirty = true;
            changed = true;
        }
        if self.open
            && let Some(interval_ms) = self.panels.active(self.active_panel).tick_ms()
            && self.last_panel_tick.elapsed() >= Duration::from_millis(u64::from(interval_ms))
        {
            self.last_panel_tick = Instant::now();
            self.island_dirty = true;
            changed = true;
        }
        if self.cfg.dock.enabled && self.dock.tick(dt_secs) {
            changed = true;
        }
        changed
    }

    fn island_needs_redraw(&self) -> bool {
        self.island_dirty
    }

    fn dock_needs_redraw(&self) -> bool {
        self.cfg.dock.enabled && self.dock.dirty
    }

    fn notification_region(&self) -> Option<RectF> {
        self.notice_rect
    }
    fn render_island(&mut self, scale: f32) -> (u32, u32, Option<RectF>, bool, Vec<u8>) {
        self.draw_island_frame(scale, None, None)
    }

    fn render_dock(&mut self, scale: f32) -> Option<(u32, u32, Option<RectF>, Vec<u8>)> {
        if !self.cfg.dock.enabled {
            return None;
        }
        let w_dip = self.dock.surface_width_dip(&self.cfg.dock);
        let h_dip = self.dock.surface_height_dip(&self.cfg.dock);
        let w_px = (w_dip * scale).round() as u32;
        let h_px = (h_dip * scale).round() as u32;
        self.dock_painter.begin_frame(w_px, h_px, scale);
        let theme = self.palette();
        let pill = self.dock.draw(
            &mut self.dock_painter,
            RectF::new(0.0, 0.0, w_dip, h_dip),
            &self.cfg.dock,
            &theme,
            None,
        );
        let bgra = self.dock_painter.to_bgra_premul();
        Some((w_px, h_px, Some(pill), bgra))
    }

    fn should_quit(&self) -> bool {
        self.quit
    }

    fn dock_spec(&self) -> Option<DockSurfaceSpec> {
        if !self.cfg.dock.enabled {
            return None;
        }
        let exclusive_zone_dip = match self.cfg.dock.edge {
            DockEdge::Bottom | DockEdge::Top => self.dock.base_surface_height_dip(&self.cfg.dock),
            DockEdge::Left | DockEdge::Right => self.dock.base_surface_width_dip(&self.cfg.dock),
        };
        Some(DockSurfaceSpec {
            edge: self.cfg.dock.edge,
            width_dip: self.dock.surface_width_dip(&self.cfg.dock),
            height_dip: self.dock.surface_height_dip(&self.cfg.dock),
            exclusive_zone_dip,
            floating: self.cfg.dock.floating,
            reserve_space: self.cfg.dock.hide == DockHide::Never,
            auto_hide: matches!(self.cfg.dock.hide, DockHide::Auto | DockHide::OnMaximize),
        })
    }

    fn dock_visible(&self) -> bool {
        if !self.cfg.dock.enabled || self.desktop_state.has_fullscreen {
            return false;
        }
        match self.cfg.dock.hide {
            DockHide::Never => true,
            DockHide::OnMaximize => !self.desktop_state.has_maximized,
            DockHide::Auto => {
                self.open
                    || self.dock.hover_pos.is_some()
                    || self.dock.context_menu.is_some()
                    || self.desktop_state.active_app.is_none()
            }
        }
    }

    fn window_list_request(&self) -> Option<u64> {
        self.menu
            .as_ref()
            .filter(|m| m.kind == crate::ipc::Action::Windows)
            .map(|m| m.generation)
    }
    fn set_window_list(&mut self, rows: Vec<crate::platform::WindowRow>) {
        let mut icons = std::collections::HashMap::new();
        for row in &rows {
            icons
                .entry(row.app_id.clone())
                .or_insert_with(|| self.app_icon(&row.app_id));
        }
        log::debug!(
            "Switcher icons resolved: {}/{}",
            icons.values().flatten().count(),
            icons.len()
        );
        if let Some(m) = self.menu.as_mut() {
            m.set_windows(rows, icons);
            self.island_dirty = true;
        }
    }
    fn take_window_selection(&mut self) -> Option<(u64, usize)> {
        self.picked_window.take()
    }

    fn take_pending_window_action(&mut self) -> Option<WindowAction> {
        self.pending_window_action.take()
    }

    fn take_pending_activate(&mut self) -> Option<String> {
        match self.pending_window_action.take() {
            Some(WindowAction::Activate(cls)) => Some(cls),
            other => {
                self.pending_window_action = other;
                None
            }
        }
    }

    fn is_island_hidden_fullscreen(&self) -> bool {
        !self.compact()
            && self.menu.is_none()
            && !self.open
            && !self.hovered
            && self.popups.active.is_none()
            && self.cfg.island.hide_in_fullscreen
            && self.desktop_state.has_fullscreen
    }

    fn on_shutdown(&mut self) {
        if let Some(p) = &mut self.panels.screentime {
            p.flush_if_due(true);
        }
        if let Some(p) = &mut self.panels.notes {
            p.flush_if_due(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_modules_are_the_only_loaded_panels() {
        let (tx, rx) = EventSender::channel();
        let cfg: Config =
            toml::from_str(r#"panels = ["notes", "search", "music", "notes", "unknown"]"#).unwrap();
        let mut app = App::with_options(cfg, tx, rx, false, true, false);
        for &id in PanelId::TABS.iter() {
            assert_eq!(
                app.panels.get(id).is_some(),
                matches!(id, PanelId::Search | PanelId::Notes),
                "{id:?}"
            );
        }
        assert!(!app.cfg.should_suppress_system_notifications());
        app.shortcut(crate::ipc::Action::Search);
        app.panels
            .search
            .as_mut()
            .unwrap()
            .query
            .set_text("preserve");
        app.cfg.panels.reverse();
        app.sync_modules();
        assert_eq!(app.panels.search.as_ref().unwrap().query.text, "preserve");
        app.cfg.panels.clear();
        app.sync_modules();
        assert!(!app.open && !app.exclusive_keyboard());
        assert_eq!(app.active_panel, PanelId::Settings);
        assert!(PanelId::TABS.iter().all(|&id| app.panels.get(id).is_none()));
        app.shortcut(crate::ipc::Action::Search);
        app.switch_panel(PanelId::Music);
        assert!(!app.open);
        app.shortcut(crate::ipc::Action::Modules);
        for key in [Key::Tab, Key::BackTab] {
            app.handle_input(PlatformInput::Key(key));
        }
        assert_eq!(app.active_panel, PanelId::Settings);
        app.draw_island_frame(1., Some(SizeClass::Expanded), None);
    }

    #[test]
    fn modules_wrap_in_config_order_and_release_focus() {
        let (tx, rx) = EventSender::channel();
        let cfg = Config {
            panels: vec!["music".into(), "ai".into(), "search".into()],
            ..Config::default()
        };
        let mut app = App::new(cfg, tx, rx, false);
        app.shortcut(crate::ipc::Action::Modules);
        assert!(app.exclusive_keyboard());
        for (key, target) in [
            (Key::BackTab, PanelId::Search),
            (Key::Tab, PanelId::Music),
            (Key::Tab, PanelId::Ai),
        ] {
            app.handle_input(PlatformInput::Key(key));
            assert_eq!(app.active_panel, target);
        }
        app.shortcut(crate::ipc::Action::Modules);
        assert!(!app.open && !app.exclusive_keyboard());
    }

    #[test]
    fn compact_keeps_base_pixels_fixed_and_restores_live_warnings() {
        let (tx, rx) = EventSender::channel();
        let mut app = App::new(Config::default(), tx, rx, false);
        app.enable_compact(true);
        app.handle_input(PlatformInput::FocusedApp(Some("unknown-test-app".into())));
        assert!(app.panels.music.is_none());
        app.panels.widgets.as_mut().unwrap().timer_running = true;
        let mut baseline = None;
        for second in 0..16 {
            app.readings = Readings::preview(second);
            app.sync_spring_targets();
            assert_eq!(app.current_size_class(), SizeClass::Collapsed);
            for _ in 0..90 {
                app.width_spring.step(0.016);
                app.offset_spring.step(0.016);
            }
            let (w, _, input, _, pixels) = app.draw_island_frame(2.0, None, None);
            let (width, offset) = app.readings.layout(&app.cfg.island);
            let bounds = input.unwrap();
            assert_eq!(bounds.w, width);
            assert_eq!(bounds.cx(), app.surface_dims_dip().0 * 0.5 + offset);
            let center: Vec<_> = pixels
                .chunks_exact(w as usize * 4)
                .take(68)
                .flat_map(|row| &row[w as usize * 2 - 328..w as usize * 2 + 328])
                .copied()
                .collect();
            if let Some(previous) = &baseline {
                assert!(previous == &center, "base moved at {second}s");
            } else {
                baseline = Some(center);
            }
        }
        app.preview_start = None;
        app.set_open(true);
        app.tx.send(AppEvent::CompactSample {
            ram: Some(63),
            swap: None,
            battery: Some(72),
        });
        app.drain_events();
        app.set_open(false);
        assert_eq!(app.readings.ram, Some(63));
        assert_eq!(
            app.width_spring.target,
            app.readings.layout(&app.cfg.island).0
        );
    }

    #[test]
    fn click_open_does_not_bounce_shut_after_prior_leave() {
        let mut cfg = Config::default();
        cfg.island.collapse_delay_ms = 0;
        let (tx, rx) = EventSender::channel();
        let mut app = App::new(cfg, tx, rx, false);

        // Simulate prior pointer enter & leave while closed
        app.handle_input(PlatformInput::PointerEnter {
            role: WindowRole::Island,
            x: 300.0,
            y: 12.0,
        });
        app.handle_input(PlatformInput::PointerLeave {
            role: WindowRole::Island,
        });
        assert!(!app.hovered);

        // Click collapsed island directly without another PointerEnter
        app.handle_input(PlatformInput::ButtonPress {
            role: WindowRole::Island,
            x: 300.0,
            y: 12.0,
            button: 1,
        });
        assert!(app.open);
        assert!(app.opened_by_click);

        for _ in 0..10 {
            app.tick(0.016);
        }
        assert!(app.open, "click-opened island must not bounce shut");

        // Moving pointer away after open closes cleanly once collapse_delay_ms elapses
        app.handle_input(PlatformInput::PointerLeave {
            role: WindowRole::Island,
        });
        app.tick(0.016);
        assert!(!app.open);
    }

    #[test]
    fn dock_launcher_keeps_island_open_with_cursor_on_dock() {
        let mut cfg = Config::default();
        cfg.dock.enabled = true;
        cfg.island.collapse_delay_ms = 0;
        let (tx, rx) = EventSender::channel();
        let mut app = App::new(cfg, tx, rx, false);

        // Leave island earlier so any stale timer bug would trigger
        app.handle_input(PlatformInput::PointerLeave {
            role: WindowRole::Island,
        });
        let _ = app.render_dock(1.0);
        let launcher_hit = app
            .dock
            .hits
            .iter()
            .find(|h| h.action == Action::DockLauncher)
            .expect("dock launcher hit")
            .rect;

        app.handle_input(PlatformInput::ButtonPress {
            role: WindowRole::Dock,
            x: launcher_hit.cx(),
            y: launcher_hit.cy(),
            button: 1,
        });
        assert!(app.open);
        assert_eq!(app.active_panel, PanelId::Search);
        assert!(!app.hovered);

        for _ in 0..10 {
            app.tick(0.016);
        }
        assert!(
            app.open,
            "dock-opened island must remain open while cursor is on dock"
        );
    }

    #[test]
    fn dock_click_minimizes_active_window_and_activates_inactive_window() {
        let mut cfg = Config::default();
        cfg.dock.enabled = true;
        let (tx, rx) = EventSender::channel();
        let mut app = App::new(cfg, tx, rx, false);

        app.handle_input(PlatformInput::DesktopState(DesktopWindowState {
            active_app: Some("xterm".into()),
            has_fullscreen: false,
            has_maximized: false,
            running_classes: vec!["xterm".into()],
        }));
        let _ = app.render_dock(1.0);
        let idx = app
            .dock
            .items
            .iter()
            .position(|it| it.running && it.active)
            .expect("active running dock item");
        let hit = app
            .dock
            .hits
            .iter()
            .find(|h| h.action == Action::DockLaunchApp(idx))
            .expect("dock app hit")
            .rect;

        // First click on already-active window -> Minimize
        app.handle_input(PlatformInput::ButtonPress {
            role: WindowRole::Dock,
            x: hit.cx(),
            y: hit.cy(),
            button: 1,
        });
        assert_eq!(
            app.take_pending_window_action(),
            Some(WindowAction::Minimize("xterm".into()))
        );

        // Second click on now-inactive window -> Activate
        app.handle_input(PlatformInput::ButtonPress {
            role: WindowRole::Dock,
            x: hit.cx(),
            y: hit.cy(),
            button: 1,
        });
        assert_eq!(
            app.take_pending_window_action(),
            Some(WindowAction::Activate("xterm".into()))
        );
    }

    #[test]
    fn target_input_rect_is_stable_while_open_and_generous_when_slim() {
        let (tx, rx) = EventSender::channel();
        let mut app = App::new(Config::default(), tx, rx, false);

        let slim_rect = app.target_input_rect_dip(SizeClass::Slim, false);
        assert!(slim_rect.h >= 34.0);

        app.set_open(true);
        let (_, _, first_in, _, _) = app.draw_island_frame(1.0, None, None);
        app.tick(0.016);
        let (_, _, second_in, _, _) = app.draw_island_frame(1.0, None, None);
        assert_eq!(
            first_in, second_in,
            "input_rect must stay constant across expansion frames"
        );
        assert!(first_in.unwrap().h >= app.cfg.island.expanded_h);
    }
}
