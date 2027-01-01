# Privacy Policy

`linux-perch` collects **zero telemetry**, **zero analytics**, and requires **no account**.

## Local Storage

Perch stores its default state in XDG directories. DayLight mode uses the vault selected by day-tui. Scratchpad export appends to a configured file under `~/syncthing`. Your sync setup determines which devices receive those files.

The user session’s private socket serves `perch msg status --json`. It includes the focused application ID, tray app IDs, theme and notification counts. It omits notification text, task text and note contents. Effective TOML can include private URLs. Review it before sharing.

| Data | Location | Notes |
|---|---|---|
| Configuration | `~/.config/linux-perch/config.toml` | Edited locally and reloaded automatically |
| Notes | `~/.local/share/linux-perch/notes.json` | Auto-saved locally |
| Reminders | `~/.local/share/linux-perch/reminders.json` | Purged 7 days after firing |
| Todo list | `~/.local/share/linux-perch/todo.json` | Local only |
| Clipboard history | `~/.local/share/linux-perch/clipboard.json` | Up to 200 items |
| Notifications | `~/.local/share/linux-perch/notifications.json` | Local feed |
| File shelf | `~/.local/share/linux-perch/shelf.json` | Stores file paths only |
| Screen time | `~/.local/share/linux-perch/screentime.json` | App class and seconds, retained for 14 days |
| Wallpapers cache | `~/.local/share/linux-perch/wallpapers/` | Only when fetched manually |

## Optional Network Requests

Network calls happen **only** when you explicitly trigger or enable a feature:

| Feature | Host | When | What is sent |
|---|---|---|---|
| Weather widget | `geocoding-api.open-meteo.com`, `api.open-meteo.com` | Opening Widgets or pressing Refresh | Configured city name & resolved coordinates |
| Synced lyrics (off by default) | `lrclib.net` | Only if `music.synced_lyrics = true` while a track plays | Track title & artist |
| Wallpapers refresh | `picsum.photos` | Pressing Refresh in Wallpapers tab | Section keyword |
| Calendar feeds | User-configured `.ics` URLs | Every 30 min if `[calendar] ics_feeds` is populated | HTTP GET to your URL |
| Web search / AI shortcuts | DuckDuckGo or the selected provider via `xdg-open` | When you select a web result, submit a web query or open a provider | Opens URL in your browser |
