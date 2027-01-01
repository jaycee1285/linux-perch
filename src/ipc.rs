//! One private datagram socket per compact session. No arbitrary command strings.
use crate::events::{AppEvent, EventSender};
use clap::ValueEnum;
use std::{
    fs::{self, File},
    io,
    os::unix::{fs::PermissionsExt, net::UnixDatagram},
    path::PathBuf,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Action {
    Reveal,
    Modules,
    Tray,
    Windows,
    Search,
    TaskAdd,
    Scratchpad,
    Append,
    Dismiss,
    PauseNotifications,
    Notifications,
    Network,
    Wg,
    Toggle,
    Power,
    Server,
    Quit,
}

fn path() -> io::Result<PathBuf> {
    let runtime =
        dirs::runtime_dir().ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is unset"))?;
    Ok(runtime.join("linux-perch.sock"))
}

pub fn send(action: Action) -> io::Result<()> {
    let socket = UnixDatagram::unbound()?;
    socket.set_nonblocking(true)?;
    socket.send_to(
        action.to_possible_value().unwrap().get_name().as_bytes(),
        path()?,
    )?;
    Ok(())
}

pub struct Endpoint {
    path: PathBuf,
    _lock: File,
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
impl Endpoint {
    /// Claim the socket before starting workers or changing desktop settings.
    pub fn start(tx: EventSender) -> io::Result<Option<Self>> {
        let path = path()?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("lock"))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => {
                send(Action::Reveal)?;
                return Ok(None);
            }
            Err(fs::TryLockError::Error(e)) => return Err(e),
        }
        if let Err(e) = fs::remove_file(&path)
            && e.kind() != io::ErrorKind::NotFound
        {
            return Err(e);
        }
        let socket = UnixDatagram::bind(&path)?;
        let endpoint = Self { path, _lock: lock };
        fs::set_permissions(&endpoint.path, fs::Permissions::from_mode(0o600))?;
        std::thread::Builder::new()
            .name("compact-ipc".into())
            .spawn(move || {
                let mut buf = [0; 64];
                while let Ok(n) = socket.recv(&mut buf) {
                    if let Ok(text) = std::str::from_utf8(&buf[..n])
                        && let Ok(action) = Action::from_str(text, false)
                    {
                        tx.send(AppEvent::Shortcut(action));
                    }
                }
            })?;
        Ok(Some(endpoint))
    }
}
