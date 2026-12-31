//! Independent mesh, privacy and Wi-Fi observations. Only an explicit shortcut changes NordVPN.
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Change {
    last: Option<bool>,
    until: Option<Instant>,
}

impl Change {
    pub fn observe(&mut self, sample: Option<bool>, now: Instant) {
        let Some(online) = sample else { return };
        if self.last.replace(online).is_some_and(|old| old != online) {
            self.until = Some(now + Duration::from_secs(3));
        }
    }

    pub fn confirm(&mut self, online: bool, now: Instant) {
        self.last = Some(online);
        self.until = Some(now + Duration::from_secs(3));
    }

    pub fn visible(&self, now: Instant) -> Option<bool> {
        self.last
            .filter(|_| self.until.is_some_and(|end| now < end))
    }
}

fn status(program: &str, args: &[&str]) -> Option<String> {
    if !crate::platform::desktop::command_exists(program) {
        return None;
    }
    let output = Command::new("timeout")
        .args(["-k", "1s", "2s", program, "status"])
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8(output.stdout).ok())?
}

pub(crate) fn tailscale() -> Option<bool> {
    parse_tailscale(&status("tailscale", &["--json", "--peers=false"])?)
}

fn parse_tailscale(text: &str) -> Option<bool> {
    let data: serde_json::Value = serde_json::from_str(text).ok()?;
    match data["BackendState"].as_str()? {
        "Running" => data["Self"]["Online"].as_bool(),
        "Stopped" | "NeedsLogin" | "NeedsMachineAuth" => Some(false),
        _ => None,
    }
}

pub(crate) fn nordvpn() -> Option<bool> {
    parse_nord(&status("nordvpn", &[])?)
}

fn parse_nord(text: &str) -> Option<bool> {
    text.lines().find_map(|line| match line.trim() {
        "Status: Connected" => Some(true),
        "Status: Disconnected" => Some(false),
        _ => None,
    })
}

/// A successful empty scan means disconnected. A failed query leaves the baseline alone.
pub(crate) fn wifi() -> Option<Option<String>> {
    let output = Command::new("timeout")
        .args([
            "-k",
            "1s",
            "2s",
            "nmcli",
            "-t",
            "-f",
            "IN-USE,SSID",
            "device",
            "wifi",
            "list",
            "--rescan",
            "no",
        ])
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(
        String::from_utf8(output.stdout)
            .ok()?
            .lines()
            .find_map(|line| line.strip_prefix("*:").map(str::to_owned)),
    )
}

#[derive(Default)]
pub(crate) struct Wifi {
    current: Option<Option<String>>,
    cue: Change,
}
impl Wifi {
    pub fn observe(&mut self, ssid: Option<String>, now: Instant) {
        if self.current.as_ref().is_some_and(|old| old != &ssid) {
            self.cue.confirm(ssid.is_some(), now);
        }
        self.current = Some(ssid);
    }
    pub fn visible(&self, now: Instant) -> Option<bool> {
        self.cue.visible(now)
    }
}

pub(crate) fn toggle_nord() -> Result<bool, &'static str> {
    if !crate::platform::desktop::command_exists("nordvpn") {
        return Err("No Nord CLI");
    }
    let wanted = !nordvpn().ok_or("VPN unknown")?;
    let verb = if wanted { "connect" } else { "disconnect" };
    let status = Command::new("timeout")
        .args(["-k", "1s", "20s", "nordvpn", verb])
        .env("LC_ALL", "C")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|_| "VPN failed")?
        .status;
    if matches!(status.code(), Some(124 | 137)) {
        return Err("VPN timeout");
    }
    if !status.success() {
        return Err("VPN failed");
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if nordvpn() == Some(wanted) {
            return Ok(wanted);
        }
        if Instant::now() >= deadline {
            return Err("VPN timeout");
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

pub(crate) fn network_picker() -> Result<(), &'static str> {
    let script = dirs::home_dir().ok_or("No picker")?.join("bin/fuzzelfi.sh");
    if !script.is_file() {
        return Err("No picker");
    }
    let status = Command::new("bash")
        .arg(script)
        .status()
        .map_err(|_| "Picker failed")?;
    if status.success() || status.code() == Some(1) {
        Ok(())
    } else {
        Err("Picker failed")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wifi_roams_and_ignores_duplicates() {
        let mut wifi = Wifi::default();
        let t = Instant::now();
        wifi.observe(Some("home".into()), t);
        assert_eq!(wifi.visible(t), None);
        wifi.observe(Some("other".into()), t);
        assert_eq!(wifi.visible(t), Some(true));
        wifi.observe(Some("other".into()), t + Duration::from_secs(2));
        assert_eq!(wifi.visible(t + Duration::from_secs(3)), None);
        wifi.observe(None, t + Duration::from_secs(4));
        assert_eq!(wifi.visible(t + Duration::from_secs(4)), Some(false));
    }
    #[test]
    fn independent_transitions_and_expiry() {
        let mut mesh = Change::default();
        let mut privacy = Change::default();
        let t = Instant::now();
        mesh.observe(Some(true), t);
        privacy.observe(Some(false), t);
        assert_eq!((mesh.visible(t), privacy.visible(t)), (None, None));
        mesh.observe(Some(false), t);
        privacy.observe(Some(true), t + Duration::from_secs(1));
        let later = t + Duration::from_secs(2);
        mesh.observe(Some(false), later);
        privacy.observe(None, later);
        assert_eq!(
            (mesh.visible(later), privacy.visible(later)),
            (Some(false), Some(true))
        );
        let end = t + Duration::from_secs(3);
        assert_eq!(
            (mesh.visible(end), privacy.visible(end)),
            (None, Some(true))
        );
        assert_eq!(privacy.visible(end + Duration::from_secs(1)), None);
    }
    #[test]
    fn only_confirmed_local_states_count() {
        assert_eq!(
            parse_tailscale(r#"{"BackendState":"Running","Self":{"Online":true}}"#),
            Some(true)
        );
        assert_eq!(
            parse_tailscale(r#"{"BackendState":"Stopped"}"#),
            Some(false)
        );
        assert_eq!(
            parse_tailscale(r#"{"BackendState":"Running","Peer":{"Online":true}}"#),
            None
        );
        assert_eq!(parse_nord("Status: Connected\nServer: example"), Some(true));
        assert_eq!(parse_nord("Status: Disconnected"), Some(false));
        assert_eq!(parse_nord("Status: Connecting"), None);
        assert_eq!(parse_nord("daemon unavailable"), None);
    }
}
