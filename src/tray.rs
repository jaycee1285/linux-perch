//! Compact SNI host. Passive icons never request keyboard focus.
use crate::{
    config::ThemeColors,
    dock::GlassDock,
    events::{AppEvent, EventSender},
    geometry::RectF,
    panels::Key,
    platform::{PlatformInput, desktop},
    ui::painter::{FontWeight, Painter, TextAlign},
};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use system_tray::{
    client::{ActivateRequest, Client, Event, UpdateEvent},
    item::{IconPixmap, StatusNotifierItem},
    menu::{MenuDiff, MenuItem, MenuType, ToggleState, ToggleType, TrayMenu},
};
use tokio::sync::{broadcast::error::RecvError, mpsc};

enum Request {
    Show(String, String, i32),
    Activate(ActivateRequest),
}

fn seed(client: &Client, tx: &EventSender) {
    let items = client.items();
    let items = items.lock().unwrap();
    for (address, (item, menu)) in items.iter() {
        tx.send(AppEvent::Tray(Event::Add(
            address.clone(),
            Box::new(item.clone()),
        )));
        if let Some(menu) = menu {
            tx.send(AppEvent::Tray(Event::Update(
                address.clone(),
                UpdateEvent::Menu(menu.clone()),
            )));
        }
    }
}

async fn listen(tx: EventSender, mut requests: mpsc::Receiver<Request>) {
    let client = match Client::new().await {
        Ok(c) => c,
        Err(e) => {
            log::warn!("Tray unavailable: {e}");
            return;
        }
    };
    let mut events = client.subscribe();
    seed(&client, &tx);
    log::debug!("Tray host ready");
    loop {
        tokio::select! {
            event=events.recv()=>match event{
                Ok(event)=>tx.send(AppEvent::Tray(event)),
                Err(RecvError::Lagged(_))=>{tx.send(AppEvent::TrayReset);seed(&client,&tx);}
                Err(RecvError::Closed)=>break,
            },
            request=requests.recv()=>match request{
                None=>break,
                Some(Request::Show(address,path,id))=>{
                    // Static menus need no AboutToShow implementation.
                    let _=tokio::time::timeout(Duration::from_secs(1),client.about_to_show_menuitem(address,path,id)).await;
                }
                Some(Request::Activate(req))=>{
                    if !matches!(tokio::time::timeout(Duration::from_secs(3),client.activate(req)).await,Ok(Ok(()))){
                        tx.send(AppEvent::CompactError("Tray failed"));
                    }
                }
            }
        }
    }
}

type Image = (Vec<u8>, u32, u32);
fn bitmap(pixmaps: &[IconPixmap]) -> Option<Image> {
    let icon = pixmaps
        .iter()
        .filter(|i| {
            (1..=512).contains(&i.width)
                && (1..=512).contains(&i.height)
                && i.pixels.len() == (4 * i.width * i.height) as usize
        })
        .min_by_key(|i| i.width.abs_diff(24))?;
    let mut pixels = icon.pixels.clone();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.rotate_left(1);
    }
    Some((pixels, icon.width as u32, icon.height as u32))
}

struct Item {
    data: Box<StatusNotifierItem>,
    menu: Option<TrayMenu>,
    image: Option<Image>,
}
impl Item {
    fn icon(&mut self, dock: &mut GlassDock, theme: &str, ink: crate::config::Rgba) {
        let name = self.data.icon_name.as_deref().unwrap_or_default();
        self.image = dock
            .themed_icon(theme, &[name], ink)
            .or_else(|| {
                desktop::resolve_icon_path(name).and_then(|path| dock.load_cached_icon(&path))
            })
            .or_else(|| bitmap(self.data.icon_pixmap.as_deref()?));
    }
    fn label(&self) -> &str {
        self.data
            .title
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.data.id)
    }
}

// Engine radios are nested. The crate's cache applies diffs at the root only.
fn patch(items: &mut [MenuItem], diffs: &[MenuDiff]) {
    for item in items {
        for diff in diffs.iter().filter(|d| d.id == item.id) {
            // ksni removes the enabled override when dictation becomes idle.
            for field in &diff.remove {
                match field.as_str() {
                    "enabled" => item.enabled = true,
                    "visible" => item.visible = true,
                    "label" => item.label = None,
                    "toggle-state" => item.toggle_state = ToggleState::Indeterminate,
                    _ => {}
                }
            }
            let u = &diff.update;
            if let Some(label) = &u.label {
                item.label.clone_from(label)
            }
            if let Some(v) = u.enabled {
                item.enabled = v
            }
            if let Some(v) = u.visible {
                item.visible = v
            }
            if let Some(v) = u.toggle_state {
                item.toggle_state = v
            }
        }
        patch(&mut item.submenu, diffs);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Recording,
    Processing,
    Correcting,
    Injecting,
    Complete,
    Error,
}
fn phase(title: &str) -> Option<Phase> {
    use Phase::*;
    match title.strip_prefix("Transcrust: ")? {
        "Recording" => Some(Recording),
        "Processing" => Some(Processing),
        "Correcting" => Some(Correcting),
        "Injecting" => Some(Injecting),
        "Complete" => Some(Complete),
        "Error" => Some(Error),
        _ => None,
    }
}

#[derive(Default)]
pub(crate) struct Tray {
    items: BTreeMap<String, Item>,
    requests: Option<mpsc::Sender<Request>>,
    cue: Option<(Phase, Instant)>,
    address: Option<String>,
    path: Vec<i32>,
    pub selected: usize,
}

pub(crate) struct Row<'a> {
    pub label: String,
    pub status: &'a str,
    pub image: Option<&'a Image>,
    address: &'a str,
    node: Option<&'a MenuItem>,
}
impl Tray {
    pub fn start(&mut self, tx: EventSender) {
        let (send, recv) = mpsc::channel(16);
        self.requests = Some(send);
        std::thread::Builder::new()
            .name("perch-tray".into())
            .spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    rt.block_on(listen(tx, recv));
                }
            })
            .ok();
    }
    pub fn reset(&mut self) {
        self.items.clear();
        self.cue = None;
        self.root();
    }
    pub fn root(&mut self) {
        self.address = None;
        self.path.clear();
        self.selected = 0;
    }
    pub fn visible(&self, now: Instant) -> Option<Phase> {
        self.cue
            .filter(|(p, t)| {
                *p != Phase::Complete || now.duration_since(*t) < Duration::from_secs(3)
            })
            .map(|(p, _)| p)
    }
    pub fn refresh_icons(&mut self, dock: &mut GlassDock, theme: &str, ink: crate::config::Rgba) {
        for item in self.items.values_mut() {
            item.icon(dock, theme, ink);
        }
    }
    pub fn update(
        &mut self,
        event: &Event,
        dock: &mut GlassDock,
        theme: &str,
        ink: crate::config::Rgba,
    ) {
        match event {
            Event::Add(address, data) => {
                let mut item = Item {
                    data: data.clone(),
                    menu: None,
                    image: None,
                };
                item.icon(dock, theme, ink);
                log::debug!("Tray added {}", data.id);
                self.items.insert(address.clone(), item);
            }
            Event::Remove(address) => {
                self.items.remove(address);
                if self.address.as_ref() == Some(address) {
                    self.root()
                }
            }
            Event::Update(address, event) => {
                let Some(item) = self.items.get_mut(address) else {
                    return;
                };
                match event {
                    UpdateEvent::Menu(m) => item.menu = Some(m.clone()),
                    UpdateEvent::MenuConnect(path) => item.data.menu = Some(path.clone()),
                    UpdateEvent::MenuDiff(d) => {
                        if let Some(menu) = &mut item.menu {
                            patch(&mut menu.submenus, d)
                        }
                    }
                    UpdateEvent::Title(t) => item.data.title = t.clone(),
                    UpdateEvent::Tooltip(t) => item.data.tool_tip = t.clone(),
                    UpdateEvent::Icon {
                        icon_name,
                        icon_pixmap,
                    } => {
                        item.data.icon_name = icon_name.clone();
                        item.data.icon_pixmap = icon_pixmap.clone();
                        item.icon(dock, theme, ink);
                    }
                    _ => {}
                }
            }
        }
        let next = self
            .items
            .values()
            .filter(|i| i.data.id == "transcrust")
            .find_map(|i| phase(&i.data.tool_tip.as_ref()?.title));
        if next != self.cue.map(|(p, _)| p) {
            log::debug!("Transcrust cue {next:?}");
            self.cue = next.map(|p| (p, Instant::now()));
        }
        self.selected = self.selected.min(self.rows().len().saturating_sub(1));
    }
    pub fn ids(&self) -> Vec<&str> {
        self.items
            .values()
            .map(|item| item.data.id.as_str())
            .collect()
    }

    pub fn slots(&self) -> u8 {
        self.items.len().min(4) as u8
    }

    pub fn draw_strip(&self, p: &mut Painter, strip: RectF, t: &ThemeColors) {
        for (index, item) in self.items.values().take(4).enumerate() {
            let x = strip.x + index as f32 * 24.;
            if x + 24. > strip.right() + 0.01 {
                break;
            }
            let r = RectF::new(x + 3., strip.cy() - 9., 18., 18.);
            if index == 3 && self.items.len() > 4 {
                p.draw_text(r, "…", 14., FontWeight::Bold, t.text, TextAlign::Center);
            } else if let Some((pixels, w, h)) = &item.image {
                p.draw_image_rounded(r, 3., pixels, *w, *h);
            } else {
                p.fill_rounded_rect(r, 5., t.card_hover);
                let initial = item
                    .label()
                    .chars()
                    .next()
                    .unwrap_or('?')
                    .to_uppercase()
                    .to_string();
                p.draw_text(
                    r,
                    &initial,
                    12.,
                    FontWeight::Bold,
                    t.text,
                    TextAlign::Center,
                );
            }
        }
    }
    pub fn click_slot(&mut self, index: usize, button: u32, tx: &EventSender) -> bool {
        self.root();
        if index == 3 && self.items.len() > 4 {
            return false;
        }
        if index >= self.items.len() {
            return true;
        }
        self.selected = index;
        self.input(
            &if button == 3 {
                PlatformInput::Char(' ')
            } else {
                PlatformInput::Key(Key::Enter)
            },
            tx,
        )
    }

    pub fn title(&self) -> &str {
        self.address
            .as_ref()
            .and_then(|a| self.items.get(a))
            .map_or("System tray", Item::label)
    }
    pub fn rows(&self) -> Vec<Row<'_>> {
        let Some(address) = &self.address else {
            return self
                .items
                .iter()
                .map(|(address, item)| Row {
                    label: item.label().to_owned(),
                    image: item.image.as_ref(),
                    address,
                    node: None,
                    status: if item.data.id == "transcrust" {
                        item.data
                            .tool_tip
                            .as_ref()
                            .and_then(|t| t.title.strip_prefix("Transcrust: "))
                            .unwrap_or("Menu")
                    } else if item.data.menu.is_some() {
                        "Menu"
                    } else {
                        "Activate"
                    },
                })
                .collect();
        };
        let item = &self.items[address];
        let Some(menu) = &item.menu else {
            return vec![];
        };
        let mut nodes = &menu.submenus;
        for id in &self.path {
            let Some(node) = nodes.iter().find(|n| n.id == *id && n.visible && n.enabled) else {
                return vec![];
            };
            nodes = &node.submenu;
        }
        nodes
            .iter()
            .filter(|m| m.visible && !matches!(m.menu_type, MenuType::Separator))
            .map(|m| {
                let label = m
                    .label
                    .as_deref()
                    .unwrap_or_default()
                    .split("__")
                    .map(|s| s.replace('_', ""))
                    .collect::<Vec<_>>()
                    .join("_");
                let status = if !m.enabled {
                    "Unavailable"
                } else if branch(m) {
                    "›"
                } else if !matches!(m.toggle_type, ToggleType::CannotBeToggled) {
                    if matches!(m.toggle_state, ToggleState::On) {
                        "Selected"
                    } else {
                        "○"
                    }
                } else {
                    ""
                };
                Row {
                    label,
                    status,
                    address,
                    node: Some(m),
                    image: None,
                }
            })
            .collect()
    }
    fn send(&self, req: Request, tx: &EventSender) {
        if !self
            .requests
            .as_ref()
            .is_some_and(|s| s.try_send(req).is_ok())
        {
            tx.send(AppEvent::CompactError("Tray offline"));
        }
    }
    pub fn input(&mut self, input: &PlatformInput, tx: &EventSender) -> bool {
        use PlatformInput::{Char, Key as K};
        let rows = self.rows();
        let n = rows.len().max(1);
        let index = match input {
            K(Key::Escape) => return true,
            K(Key::Left | Key::Backspace) => {
                if self.path.pop().is_none() {
                    self.address = None;
                }
                self.selected = 0;
                return false;
            }
            K(Key::Up | Key::BackTab) => {
                self.selected = (self.selected + n - 1) % n;
                return false;
            }
            K(Key::Down | Key::Tab) => {
                self.selected = (self.selected + 1) % n;
                return false;
            }
            Char(c @ '1'..='8') => self.selected / 8 * 8 + (*c as usize - '1' as usize),
            K(Key::Right | Key::Enter) | Char(' ') => self.selected,
            _ => return false,
        };
        let Some(row) = rows.get(index) else {
            return false;
        };
        let address = row.address.to_string();
        let path = self.items[&address].data.menu.clone();
        if let Some(node) = row.node {
            if !node.enabled {
                return false;
            }
            let Some(menu_path) = path else { return false };
            if branch(node) {
                let id = node.id;
                self.send(Request::Show(address, menu_path, id), tx);
                self.path.push(id);
                self.selected = 0;
                return false;
            }
            if !matches!(input, K(Key::Right)) {
                self.send(
                    Request::Activate(ActivateRequest::MenuItem {
                        address,
                        menu_path,
                        submenu_id: node.id,
                    }),
                    tx,
                );
                return true;
            }
        } else if let Some(path) = path.filter(|_| !matches!(input, Char(' '))) {
            self.send(Request::Show(address.clone(), path, 0), tx);
            self.address = Some(address);
            self.selected = 0;
        } else if !matches!(input, K(Key::Right)) {
            self.send(
                Request::Activate(ActivateRequest::Default {
                    address,
                    x: 0,
                    y: 0,
                }),
                tx,
            );
            return true;
        }
        false
    }
}
fn branch(node: &MenuItem) -> bool {
    !node.submenu.is_empty() || node.children_display.as_deref() == Some("submenu")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn argb_fallback_ignores_invalid_sizes_and_keeps_alpha() {
        let data = [
            IconPixmap {
                width: i32::MAX,
                height: 2,
                pixels: vec![],
            },
            IconPixmap {
                width: 1,
                height: 1,
                pixels: vec![127, 1, 2, 3],
            },
        ];
        assert_eq!(bitmap(&data), Some((vec![1, 2, 3, 127], 1, 1)));
    }
    #[test]
    fn nested_engine_and_correction_follow_property_changes() {
        let mut items = [
            MenuItem {
                id: 1,
                submenu: vec![MenuItem {
                    id: 4,
                    toggle_state: ToggleState::Off,
                    ..Default::default()
                }],
                ..Default::default()
            },
            MenuItem {
                id: 9,
                enabled: false,
                ..Default::default()
            },
        ];
        let mut diff = MenuDiff {
            id: 4,
            ..Default::default()
        };
        diff.update.toggle_state = Some(ToggleState::On);
        patch(
            &mut items,
            &[
                MenuDiff {
                    id: 9,
                    remove: vec!["enabled".into()],
                    ..Default::default()
                },
                diff,
            ],
        );
        assert!(items[1].enabled);
        assert!(matches!(items[0].submenu[0].toggle_state, ToggleState::On));
    }
    #[test]
    fn only_completion_expires_on_a_timer() {
        let start = Instant::now();
        let mut tray = Tray::default();
        for p in [
            Phase::Recording,
            Phase::Processing,
            Phase::Correcting,
            Phase::Injecting,
            Phase::Error,
        ] {
            tray.cue = Some((p, start));
            assert_eq!(tray.visible(start + Duration::from_secs(90)), Some(p));
        }
        tray.cue = Some((Phase::Complete, start));
        assert_eq!(tray.visible(start + Duration::from_secs(3)), None);
        assert_eq!(phase("Transcrust: Ready"), None);
    }
}
