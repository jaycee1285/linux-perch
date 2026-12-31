//! Notes tab: auto-saved multi-line quick scratchpad with debounced disk writes.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::config::{self, ThemeColors};
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::clipboard::{copy_to_system_clipboard, read_system_clipboard_fast};
use crate::panels::{Key, Panel, PanelCtx, PanelId};
use crate::storage;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};
use crate::ui::scroll::ScrollState;
use crate::ui::text_input::TextBox;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct NotesData {
    text: String,
}

pub struct NotesPanel {
    pub editor: TextBox,
    pub scroll: ScrollState,
    dirty: bool,
    last_edit: Instant,
    last_copied: Option<Instant>,
    export_status: Option<&'static str>,
}

impl Default for NotesPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl NotesPanel {
    pub fn new() -> Self {
        let data: NotesData = storage::read_json(&config::data_dir().join("notes.json"));
        Self {
            editor: TextBox::with_text(data.text),
            scroll: ScrollState::default(),
            dirty: false,
            last_edit: Instant::now() - Duration::from_secs(10),
            last_copied: None,
            export_status: None,
        }
    }

    pub fn append(&mut self, relative: &str) {
        let relative = if relative.is_empty() {
            "scratchpad.md"
        } else {
            relative
        };
        self.export_status = Some(if self.editor.text.trim().is_empty() {
            "Empty scratchpad"
        } else if let Some(home) = dirs::home_dir() {
            match append_note(&home.join("syncthing"), relative, &self.editor.text) {
                Ok(()) => "Appended",
                Err(e) => {
                    log::warn!("Scratchpad export: {e}");
                    "Append failed"
                }
            }
        } else {
            "No home directory"
        });
    }
    fn mark_dirty(&mut self) {
        self.export_status = None;
        self.dirty = true;
        self.last_edit = Instant::now();
    }

    pub fn flush_if_due(&mut self, force: bool) {
        if !self.dirty {
            return;
        }
        if force || self.last_edit.elapsed() >= Duration::from_secs(2) {
            let _ = storage::write_json_atomic(
                &config::data_dir().join("notes.json"),
                &NotesData {
                    text: self.editor.text.clone(),
                },
            );
            self.dirty = false;
        }
    }
}

impl Panel for NotesPanel {
    fn id(&self) -> PanelId {
        PanelId::Notes
    }

    fn on_open(&mut self, _ctx: &mut PanelCtx) {
        self.editor.focused = true;
    }

    fn on_close(&mut self, _ctx: &mut PanelCtx) {
        self.editor.focused = false;
        self.editor.selected_all = false;
        self.flush_if_due(true);
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        let box_r = RectF::new(area.x, area.y, area.w, (area.h - 32.0).max(60.0));
        p.fill_rounded_rect(box_r, 12.0, theme.card_bg);
        p.stroke_rounded_rect(
            box_r,
            12.0,
            1.0,
            if self.editor.focused {
                theme.accent.scale_alpha(0.7)
            } else {
                theme.border
            },
        );
        let text_r = box_r.inset(12.0);
        if self.editor.text.is_empty() {
            self.scroll.set_bounds(0.0, text_r.h);
            p.draw_text_wrapped(
                text_r,
                i18n::t(lang, "notes.placeholder"),
                12.5,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Left,
            );
        } else {
            if self.editor.selected_all {
                p.fill_rounded_rect(text_r.inset(-4.0), 6.0, theme.accent.scale_alpha(0.18));
            }
            let shown = self.editor.display_with_caret();
            let lines: Vec<&str> = shown.split('\n').collect();
            let line_h = 17.0;
            let (first, visible) = self.scroll.list_window(lines.len(), line_h, text_r.h);
            let visible_text = lines
                .iter()
                .skip(first)
                .take(visible.max(1))
                .copied()
                .collect::<Vec<_>>()
                .join("\n");
            let draw_r = if lines.len() > visible {
                RectF::new(text_r.x, text_r.y, (text_r.w - 8.0).max(40.0), text_r.h)
            } else {
                text_r
            };
            p.draw_text_wrapped(
                draw_r,
                &visible_text,
                12.5,
                FontWeight::Regular,
                theme.text,
                TextAlign::Left,
            );
            self.scroll.draw_bar(p, box_r.inset(4.0), theme.text);
        }
        hits.push(HitRegion::new(box_r, Action::NotesFocus));

        // Footer bar
        let foot_y = box_r.bottom() + 6.0;
        let chars = self.editor.text.chars().count();
        p.draw_text(
            RectF::new(area.x + 4.0, foot_y + 2.0, 160.0, 20.0),
            self.export_status
                .unwrap_or(&format!("{chars} {}", i18n::t(lang, "notes.chars"))),
            11.0,
            FontWeight::Regular,
            theme.subtext,
            TextAlign::Left,
        );

        let btn_w = 84.0;
        let clear_r = RectF::new(area.right() - btn_w, foot_y, btn_w, 24.0);
        let copy_r = RectF::new(clear_r.x - btn_w - 8.0, foot_y, btn_w, 24.0);
        let copied_recently = self
            .last_copied
            .is_some_and(|at| at.elapsed() < Duration::from_secs(2));
        p.fill_rounded_rect(
            copy_r,
            7.0,
            if copied_recently {
                theme.accent.scale_alpha(0.24)
            } else {
                theme.card_bg
            },
        );
        p.fill_rounded_rect(clear_r, 7.0, theme.card_bg);
        icons::draw_icon(
            p,
            if copied_recently {
                Icon::Check
            } else {
                Icon::Copy
            },
            RectF::new(copy_r.x + 8.0, copy_r.y + 5.0, 14.0, 14.0),
            theme.accent,
        );
        p.draw_text(
            RectF::new(copy_r.x + 25.0, copy_r.y + 2.0, copy_r.w - 29.0, 20.0),
            i18n::t(lang, "notes.copy"),
            11.0,
            FontWeight::Medium,
            theme.text,
            TextAlign::Left,
        );
        icons::draw_icon(
            p,
            Icon::Trash,
            RectF::new(clear_r.x + 8.0, clear_r.y + 5.0, 14.0, 14.0),
            theme.subtext,
        );
        p.draw_text(
            RectF::new(clear_r.x + 25.0, clear_r.y + 2.0, clear_r.w - 29.0, 20.0),
            i18n::t(lang, "notes.clear"),
            11.0,
            FontWeight::Medium,
            theme.text,
            TextAlign::Left,
        );
        hits.push(HitRegion::new(copy_r, Action::NotesCopy));
        hits.push(HitRegion::new(clear_r, Action::NotesClear));
    }

    fn on_action(&mut self, action: &Action, _ctx: &mut PanelCtx) -> bool {
        match action {
            Action::NotesFocus => {
                self.editor.focused = true;
                true
            }
            Action::NotesCopy => {
                if !self.editor.text.is_empty() {
                    copy_to_system_clipboard(&self.editor.text);
                    self.last_copied = Some(Instant::now());
                }
                true
            }
            Action::NotesClear => {
                self.export_status = None;
                self.editor.clear();
                self.scroll.reset();
                self.dirty = true;
                self.flush_if_due(true);
                true
            }
            _ => false,
        }
    }

    fn on_char(&mut self, ch: char, _ctx: &mut PanelCtx) -> bool {
        self.editor.insert_char(ch);
        self.mark_dirty();
        true
    }

    fn on_key(&mut self, key: Key, ctx: &mut PanelCtx) -> bool {
        match key {
            Key::Backspace => {
                self.editor.backspace();
                self.mark_dirty();
                true
            }
            Key::Delete => {
                self.editor.delete();
                self.mark_dirty();
                true
            }
            Key::Left => {
                self.editor.move_left();
                true
            }
            Key::Right => {
                self.editor.move_right();
                true
            }
            Key::Up => {
                self.editor.move_up();
                true
            }
            Key::Down => {
                self.editor.move_down();
                true
            }
            Key::Home => {
                self.editor.home();
                true
            }
            Key::End => {
                self.editor.end();
                true
            }
            Key::Enter => {
                self.editor.insert_newline();
                self.mark_dirty();
                true
            }
            Key::CtrlEnter => {
                self.append(&ctx.cfg.general.scratchpad_file);
                true
            }
            Key::Tab | Key::BackTab => false,
            Key::Paste => {
                if let Some(clip) = read_system_clipboard_fast() {
                    self.editor.insert_str(&clip);
                    self.mark_dirty();
                    return true;
                }
                false
            }
            Key::Copy => {
                if !self.editor.text.is_empty() {
                    copy_to_system_clipboard(&self.editor.text);
                    self.last_copied = Some(Instant::now());
                    return true;
                }
                false
            }
            Key::SelectAll => {
                self.editor.select_all();
                true
            }
            Key::Escape => {
                self.editor.selected_all = false;
                self.editor.focused = false;
                self.flush_if_due(true);
                true
            }
        }
    }

    fn on_wheel(&mut self, delta_y: f32) -> bool {
        self.scroll.scroll_by(delta_y)
    }

    fn wants_keyboard(&self) -> bool {
        self.editor.focused
    }

    fn holds_open(&self) -> bool {
        self.editor.focused && self.dirty && self.last_edit.elapsed() < Duration::from_secs(2)
    }
}

// Only append to a configured regular file below the synced root.
fn append_note(root: &std::path::Path, relative: &str, text: &str) -> std::io::Result<()> {
    use std::{
        fs::{self, OpenOptions},
        io::{Error, Read, Seek, SeekFrom, Write},
        path::{Component, Path},
    };
    let rel = Path::new(relative);
    if rel.components().any(|p| !matches!(p, Component::Normal(_))) || rel.file_name().is_none() {
        return Err(Error::other("expected a relative scratchpad path"));
    }
    let root = root.canonicalize()?;
    let path = root.join(rel);
    if !path.parent().unwrap().canonicalize()?.starts_with(&root)
        || fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file())
    {
        return Err(Error::other("expected a regular file in ~/syncthing"));
    }
    let mut file = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(path)?;
    file.try_lock().map_err(Error::other)?;
    let len = file.metadata()?.len();
    let mut tail = vec![0; len.min(2) as usize];
    file.seek(SeekFrom::Start(len.saturating_sub(2)))?;
    file.read_exact(&mut tail)?;
    let gap = if len == 0 || tail.ends_with(b"\n\n") {
        ""
    } else if tail.ends_with(b"\n") {
        "\n"
    } else {
        "\n\n"
    };
    let date = chrono::Local::now().format("%m-%d-%Y").to_string();
    let body = text.trim_end_matches(['\r', '\n']);
    file.write_all(format!("{gap}[{date}]\n\n{body}\n\n").as_bytes())
}

#[cfg(test)]
mod export_tests {
    use super::*;
    #[test]
    fn append_preserves_existing_text_and_rejects_path_escape() {
        let dir = std::env::temp_dir().join(format!("perch-append-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.md");
        std::fs::write(&path, "existing").unwrap();
        let date = chrono::Local::now().format("%m-%d-%Y").to_string();
        for _ in 0..2 {
            append_note(&dir, "notes.md", "first\nsecond").unwrap();
        }
        assert!(append_note(&dir, "../outside.md", "bad").is_err());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            format!("existing\n\n[{date}]\n\nfirst\nsecond\n\n[{date}]\n\nfirst\nsecond\n\n")
        );
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
