//! One private datagram socket per compact session. No arbitrary command strings.
use crate::events::{AppEvent, EventSender};
use clap::ValueEnum;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::SocketAddr;
use std::{
    fs::{self, File},
    io,
    os::unix::{fs::PermissionsExt, net::UnixDatagram},
    path::PathBuf,
    time::Duration,
};

#[derive(Clone, Copy, Debug)]
pub enum Query {
    Status,
    Config,
}

// Abstract addresses disappear when the client closes, including after a timeout.
pub fn query(query: Query) -> io::Result<String> {
    let server = path()?;
    if !server.try_exists()? {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no running compact bar",
        ));
    }
    let addr = SocketAddr::from_abstract_name(format!("perch-query-{}", std::process::id()))?;
    let socket = UnixDatagram::bind_addr(&addr)?;
    socket.connect(server)?;
    socket.set_write_timeout(Some(Duration::from_secs(1)))?;
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    socket.send(match query {
        Query::Status => b"status",
        Query::Config => b"effective",
    })?;
    let mut data = vec![0; 128 * 1024];
    let n = socket.recv(&mut data).map_err(|e| {
        if e.kind() == io::ErrorKind::WouldBlock {
            io::Error::new(
                io::ErrorKind::TimedOut,
                "running bar did not answer within 2s",
            )
        } else {
            e
        }
    })?;
    if n == data.len() || n == 0 {
        return Err(io::Error::other("empty or oversized IPC response"));
    }
    data.truncate(n);
    String::from_utf8(data).map_err(io::Error::other)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Action {
    Status,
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
        socket.set_write_timeout(Some(Duration::from_millis(100)))?;
        let endpoint = Self { path, _lock: lock };
        fs::set_permissions(&endpoint.path, fs::Permissions::from_mode(0o600))?;
        std::thread::Builder::new()
            .name("compact-ipc".into())
            .spawn(move || {
                let mut buf = [0; 64];
                while let Ok((n, peer)) = socket.recv_from(&mut buf) {
                    let Ok(text) = std::str::from_utf8(&buf[..n]) else {
                        continue;
                    };
                    if matches!(text, "status" | "effective") {
                        if peer.as_abstract_name().is_none() {
                            continue;
                        }
                        let (reply, response) = std::sync::mpsc::channel();
                        let query = if text == "status" {
                            Query::Status
                        } else {
                            Query::Config
                        };
                        tx.send(AppEvent::Inspect(query, reply));
                        if let Ok(data) = response.recv_timeout(Duration::from_secs(1)) {
                            let _ = socket.send_to_addr(data.as_bytes(), &peer);
                        }
                    } else if let Ok(action) = Action::from_str(text, false) {
                        tx.send(AppEvent::Shortcut(action));
                    }
                }
            })?;
        Ok(Some(endpoint))
    }
}
