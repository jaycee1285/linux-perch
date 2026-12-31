//! day-tui owns vault resolution, recurrence and writes. No Markdown parsing here.
use crate::events::{AppEvent, EventSender};
use serde::Deserialize;
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Deserialize)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub completed: bool,
    #[serde(default)]
    pub minutes: u64,
    pub due: Option<String>,
    pub instance_date: Option<String>,
    pub completion_date: Option<String>,
    group: String,
}
#[derive(Deserialize)]
struct Snapshot {
    rows: Vec<Row>,
    loaded: bool,
    refresh_error: Option<String>,
}
#[derive(Debug, Clone)]
pub struct Reply {
    pub rows: Result<Vec<Row>, &'static str>,
    pub captured: Option<String>,
}
pub(super) enum Operation {
    Read,
    Log {
        id: String,
        minutes: u32,
        note: String,
    },
    Add {
        raw: String,
        title: String,
        tags: Vec<String>,
    },
    Toggle {
        id: String,
        day: String,
        completed: bool,
    },
}
fn call(args: &[&str]) -> Result<serde_json::Value, &'static str> {
    let output = Command::new("day-tui")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|_| "Cannot run day-tui")?;
    if !output.status.success() {
        return Err("DayLight command failed");
    }
    let mut v: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|_| "Invalid DayLight reply")?;
    if v["ok"] != true || v["result"].is_null() {
        return Err("DayLight rejected request");
    }
    Ok(v["result"].take())
}
fn today() -> Result<Vec<Row>, &'static str> {
    let snapshot: Snapshot =
        serde_json::from_value(call(&["--list"])?).map_err(|_| "Unexpected DayLight data")?;
    if !snapshot.loaded || snapshot.refresh_error.is_some() {
        return Err("DayLight unavailable");
    }
    Ok(snapshot
        .rows
        .into_iter()
        .filter(|r| matches!(r.group.as_str(), "Now" | "Wrapped") && !r.id.is_empty())
        .collect())
}
// Match DayLight src/lib/shortcode/parser.ts TAG_PATTERN. The CLI expects
// bare --tag values and uses the cleaned title to find an existing document.
pub(super) fn capture(mut raw: &str) -> (String, Vec<String>) {
    let mut title = String::new();
    let mut tags = Vec::new();
    while let Some((before, after)) = raw.split_once('#') {
        title.push_str(before);
        let end = after
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            .count();
        if end == 0 {
            title.push('#');
        } else {
            let tag = after[..end].to_ascii_lowercase();
            if !tags.contains(&tag) {
                tags.push(tag);
            }
        }
        raw = &after[end..];
    }
    title.push_str(raw);
    (title.split_whitespace().collect::<Vec<_>>().join(" "), tags)
}

pub(super) fn time_entry(raw: &str) -> Option<(u32, &str)> {
    let raw = raw.trim();
    let (minutes, note) = raw.split_once(char::is_whitespace).unwrap_or((raw, ""));
    Some((minutes.parse().ok().filter(|m| *m > 0)?, note.trim()))
}

impl Operation {
    fn run(&self) -> Reply {
        let result = match self {
            Self::Read => {
                return Reply {
                    rows: today(),
                    captured: None,
                };
            }
            Self::Add { title, tags, .. } => {
                let mut args = vec!["--add", title.as_str()];
                for tag in tags {
                    args.extend(["--tag", tag.as_str()]);
                }
                call(&args)
            }
            Self::Log { id, minutes, note } => {
                let minutes = minutes.to_string();
                let mut args = vec!["--log-time", id.as_str(), "--minutes", &minutes];
                if !note.is_empty() {
                    args.extend(["--note", note.as_str()]);
                }
                call(&args)
            }
            Self::Toggle { id, day, completed } => call(&[
                if *completed {
                    "--incomplete"
                } else {
                    "--complete"
                },
                id,
                "--day",
                day,
            ]),
        };
        if let Err(e) = result {
            return Reply {
                rows: Err(e),
                captured: None,
            };
        }
        Reply {
            rows: today().map_err(|_| "Saved, reopen to refresh"),
            captured: match self {
                Self::Add { raw, .. } => Some(raw.clone()),
                _ => None,
            },
        }
    }
    pub fn start(self, tx: EventSender) {
        std::thread::spawn(move || tx.send(AppEvent::Daylight(self.run())));
    }
}

#[cfg(test)]
mod tests {
    use super::{capture, time_entry};
    #[test]
    fn minutes_and_optional_note() {
        assert_eq!(time_entry(" 25 "), Some((25, "")));
        assert_eq!(
            time_entry("25  folding clothes "),
            Some((25, "folding clothes"))
        );
        for raw in ["", "0", "-1", "1.5", "25m"] {
            assert_eq!(time_entry(raw), None);
        }
    }
    #[test]
    fn tags_leave_a_reusable_title() {
        assert_eq!(
            capture("laundry #house"),
            ("laundry".into(), vec!["house".into()])
        );
        assert_eq!(
            capture(" #House   wash #up-stairs2 sheets #HOUSE #bed_room "),
            (
                "wash sheets".into(),
                vec!["house".into(), "up-stairs2".into(), "bed_room".into()]
            )
        );
    }
    #[test]
    fn preserve_non_tags_and_recognize_empty_titles() {
        assert_eq!(
            capture("C# +project @tom"),
            ("C# +project @tom".into(), vec![])
        );
        assert!(capture("#house #work").0.is_empty());
    }
}
