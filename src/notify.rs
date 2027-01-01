//! Optional desktop notification owner for the compact bar.
use crate::{
    config::ThemeColors,
    events::{AppEvent, EventSender},
    geometry::RectF,
    ui::painter::{FontWeight, Painter, TextAlign},
};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use zbus::{blocking::Connection, object_server::SignalEmitter, zvariant::OwnedValue};

const PATH: &str = "/org/freedesktop/Notifications";
const NAME: &str = "org.freedesktop.Notifications";

#[derive(Clone, Debug)]
pub struct Notice {
    pub id: u32,
    pub app: String,
    pub title: String,
    pub body: String,
    pub transient: bool,
    actions: Vec<(String, String)>,
    resident: bool,
    critical: bool,
    expires: Option<Instant>,
}

#[derive(Default)]
struct Inbox {
    next: u32,
    cards: VecDeque<Notice>,
}

impl Inbox {
    fn remove(&mut self, id: u32) -> Option<Notice> {
        let i = self.cards.iter().position(|n| n.id == id)?;
        self.cards.remove(i)
    }
    fn allocate(&mut self, replace: u32) -> u32 {
        if replace != 0 && self.remove(replace).is_some() {
            return replace;
        }
        loop {
            self.next = self.next.wrapping_add(1);
            if self.next != 0 && !self.cards.iter().any(|n| n.id == self.next) {
                return self.next;
            }
        }
    }
}

struct Service {
    inbox: Arc<Mutex<Inbox>>,
    tx: EventSender,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Service {
    fn get_capabilities(&self) -> Vec<&str> {
        vec!["body", "actions"]
    }
    fn get_server_information(&self) -> (&str, &str, &str, &str) {
        ("Perch", "linux-perch", crate::version(), "1.2")
    }

    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        _app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        let flag = |key: &str| {
            hints
                .get(key)
                .is_some_and(|v| bool::try_from(v).unwrap_or(false))
        };
        let mut inbox = self.inbox.lock().unwrap();
        let id = inbox.allocate(replaces_id);
        let n = Notice {
            id,
            app: if app_name.is_empty() {
                "System".into()
            } else {
                app_name.chars().take(128).collect()
            },
            title: summary.chars().take(512).collect(),
            body: body.chars().take(4096).collect(),
            actions: actions
                .as_chunks::<2>()
                .0
                .iter()
                .take(16)
                .map(|[k, v]| (k.clone(), v.clone()))
                .collect(),
            transient: flag("transient"),
            resident: flag("resident"),
            critical: hints.get("urgency").and_then(|v| u8::try_from(v).ok()) == Some(2),
            // As in the local Mako setup, unspecified timeouts stay until dismissed.
            expires: (expire_timeout > 0)
                .then(|| Instant::now() + Duration::from_millis(expire_timeout as u64)),
        };
        inbox.cards.push_front(n.clone());
        self.tx.send(AppEvent::NativeNotice(n));
        id
    }

    async fn close_notification(
        &self,
        id: u32,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        let removed = self.inbox.lock().unwrap().remove(id).is_some();
        if removed {
            self.tx.send(AppEvent::Redraw);
            Self::notification_closed(&emitter, id, 3).await?;
        }
        Ok(())
    }

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;
}

pub struct Server {
    conn: Connection,
    inbox: Arc<Mutex<Inbox>>,
    hits: Vec<(RectF, u32, Option<String>)>,
}

impl Server {
    pub fn start(tx: EventSender) -> zbus::Result<Self> {
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let conn = zbus::blocking::connection::Builder::session()?
            .serve_at(
                PATH,
                Service {
                    inbox: inbox.clone(),
                    tx,
                },
            )?
            .replace_existing_names(false)
            .name(NAME)?
            .build()?;
        log::info!("Serving {NAME}");
        Ok(Self {
            conn,
            inbox,
            hits: vec![],
        })
    }
    fn closed(&self, id: u32, reason: u32) {
        let _ = self.conn.emit_signal(
            None::<&str>,
            PATH,
            NAME,
            "NotificationClosed",
            &(id, reason),
        );
    }
    pub fn dismiss(&self, id: Option<u32>, reason: u32) {
        let removed: Vec<_> = {
            let mut inbox = self.inbox.lock().unwrap();
            if let Some(id) = id {
                inbox.remove(id).into_iter().collect()
            } else {
                inbox.cards.drain(..).collect()
            }
        };
        for n in removed {
            self.closed(n.id, reason);
        }
    }
    pub fn pending(&self) -> usize {
        self.inbox.lock().unwrap().cards.len()
    }

    pub fn tick(&self) -> bool {
        let now = Instant::now();
        let mut ids = vec![];
        {
            let mut inbox = self.inbox.lock().unwrap();
            let mut count = 0;
            inbox.cards.retain(|n| {
                let keep = n.expires.is_none_or(|t| t > now) && count < 40;
                if keep {
                    count += 1;
                } else {
                    ids.push(n.id);
                }
                keep
            });
        }
        for &id in &ids {
            self.closed(id, 1);
        }
        !ids.is_empty()
    }
    pub fn click(&self, x: f32, y: f32, button: u32) -> bool {
        let Some((_, id, key)) = self
            .hits
            .iter()
            .rev()
            .find(|(rect, _, _)| rect.contains(x, y))
        else {
            return false;
        };
        if button == 1
            && let Some(key) = key
        {
            let Some(resident) = self
                .inbox
                .lock()
                .unwrap()
                .cards
                .iter()
                .find(|n| n.id == *id)
                .map(|n| n.resident)
            else {
                return true;
            };
            let _ = self.conn.emit_signal(
                None::<&str>,
                PATH,
                NAME,
                "ActionInvoked",
                &(*id, key.as_str()),
            );
            if resident {
                return true;
            }
        }
        if matches!(button, 1 | 3) {
            self.dismiss(Some(*id), 2);
        }
        true
    }

    pub fn draw(&mut self, p: &mut Painter, bar: RectF, theme: &ThemeColors) -> Option<RectF> {
        self.hits.clear();
        let inbox = self.inbox.lock().unwrap();
        let w = (p.width_dip() - 24.).min(424.);
        let x = (p.width_dip() - w) * 0.5;
        let mut y = bar.bottom() + 5.;
        let top = y;
        for n in inbox.cards.iter().take(3) {
            let buttons: Vec<_> = n
                .actions
                .iter()
                .filter(|(k, _)| k != "default")
                .take(3)
                .collect();
            let footer = if buttons.is_empty() { 0. } else { 31. };
            let lines = n
                .body
                .lines()
                .map(|s| s.chars().count().max(1).div_ceil(44))
                .sum::<usize>()
                .min(8);
            let h = (60. + lines as f32 * 18. + footer).min(p.height_dip() - y - 5.);
            if h < 60. + footer + if lines > 0 { 18. } else { 0. } {
                break;
            }
            let card = RectF::new(x, y, w, h);
            let accent = if n.critical {
                theme.danger
            } else {
                theme.accent
            };
            p.fill_rounded_rect(card, 13., theme.tint);
            p.stroke_rounded_rect(card, 13., 1.5, accent);
            let default = n
                .actions
                .iter()
                .find(|(k, _)| k == "default")
                .map(|(k, _)| k.clone());
            self.hits.push((card, n.id, default));
            p.draw_text(
                RectF::new(x + 15., y + 7., w - 58., 18.),
                &n.app,
                11.5,
                FontWeight::SemiBold,
                accent,
                TextAlign::Left,
            );
            let close = RectF::new(card.right() - 36., y + 3., 30., 27.);
            p.draw_text(
                close,
                "×",
                18.,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Center,
            );
            self.hits.push((close, n.id, None));
            p.draw_text(
                RectF::new(x + 15., y + 26., w - 30., 22.),
                &n.title,
                14.,
                FontWeight::Bold,
                theme.text,
                TextAlign::Left,
            );
            if lines > 0 {
                p.draw_text_wrapped(
                    RectF::new(x + 15., y + 49., w - 30., h - 55. - footer),
                    &n.body,
                    12.5,
                    FontWeight::Regular,
                    theme.text,
                    TextAlign::Left,
                );
            }
            let bw = (w - 24.) / buttons.len().max(1) as f32;
            for (i, (key, label)) in buttons.iter().enumerate() {
                let r = RectF::new(x + 12. + i as f32 * bw, card.bottom() - 33., bw - 4., 25.);
                p.fill_rounded_rect(r, 7., theme.card_hover);
                p.draw_text(
                    r,
                    label,
                    12.,
                    FontWeight::SemiBold,
                    theme.text,
                    TextAlign::Center,
                );
                self.hits.push((r, n.id, Some(key.clone())));
            }
            y += h + 5.;
        }
        (y > top).then(|| RectF::new(x, top, w, y - top - 5.))
    }
}
