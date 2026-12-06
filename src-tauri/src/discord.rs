//! Discord Rich Presence over the local IPC socket. Discord exposes a Unix
//! socket (`$XDG_RUNTIME_DIR/discord-ipc-N`) to local apps; no OAuth or network
//! connection is involved. If Discord is not running this stays silent and the
//! next update (or the background tick) reconnects.
//!
//! Two layers decide what is shown: a running game always wins, otherwise the
//! launcher window reports what it is doing ("Browsing mods", "Looking at a
//! mod", "Creating a profile", …). The application id is part of the launcher,
//! not a setting.

use serde_json::json;
use std::io::Write;
#[cfg(unix)]
use std::io::Read;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(unix)]
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// Weave Launcher's Discord application. Hardcoded on purpose: presence is a
/// launcher feature, so there is nothing for the owner to configure.
pub const APP_ID: &str = "1577285994896429097";

/// Discord truncates longer fields; clamp before building the frame.
const MAX_FIELD_CHARS: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    details: String,
    context: String,
    /// Unix seconds. Discord turns this into the elapsed-time line.
    started: i64,
}

impl Activity {
    fn new(details: &str, context: &str, started: i64) -> Option<Self> {
        let details = clean(details);
        if details.is_empty() {
            return None;
        }
        Some(Activity {
            details,
            context: clean(context),
            started,
        })
    }
}

/// One live IPC socket. Discord both replies to commands and sends PING frames,
/// so reads happen on a small reader thread while writes stay on the caller.
#[cfg(unix)]
struct Connection {
    stream: Arc<Mutex<UnixStream>>,
    alive: Arc<AtomicBool>,
}

pub struct Discord {
    /// A disabled presence keeps its activity so re-enabling shows the right
    /// page immediately, but never opens the IPC socket or writes a frame.
    enabled: bool,
    #[cfg(unix)]
    stream: Option<Connection>,
    /// What the launcher window is doing right now.
    activity: Option<Activity>,
    /// Running games by profile id, oldest launch first. The newest one is
    /// shown; when it exits the card falls back to the next game still running
    /// instead of jumping to the launcher.
    games: Vec<(String, Activity)>,
    /// Last activity actually written, so a re-render does not spam IPC.
    applied: Option<Activity>,
    /// Session start, used for the launcher's elapsed time.
    started: i64,
}

impl Default for Discord {
    fn default() -> Self {
        Discord {
            enabled: true,
            #[cfg(unix)]
            stream: None,
            activity: None,
            games: Vec::new(),
            applied: None,
            started: now_secs(),
        }
    }
}

/// Discord's IPC socket is not always directly in the runtime dir. The Flatpak
/// build (the common Linux install) exposes it under `app/com.discordapp.
/// Discord/`, Snap under `snap.discord/`, and a Flatpak client sees the host
/// path at `.flatpak/<id>/xdg-run/`. Missing these made a working presence look
/// like it was not supported at all.
#[cfg(unix)]
const SOCKET_DIRS: &[&str] = &[
    "",
    "app/com.discordapp.Discord",
    "app/com.discordapp.DiscordCanary",
    "app/com.discordapp.DiscordPTB",
    "app/org.equicord.equibop",
    ".flatpak/com.discordapp.Discord/xdg-run",
    "snap.discord",
    "snap.discord-canary",
];

#[cfg(unix)]
fn socket_paths_in(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for root in roots {
        for dir in SOCKET_DIRS {
            let base = if dir.is_empty() {
                root.clone()
            } else {
                root.join(dir)
            };
            for index in 0..10 {
                paths.push(base.join(format!("discord-ipc-{index}")));
            }
        }
    }
    paths
}

#[cfg(unix)]
fn socket_paths() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR") {
        if !runtime.is_empty() {
            roots.push(PathBuf::from(runtime));
        }
    }
    roots.push(PathBuf::from("/tmp"));
    socket_paths_in(&roots)
}

#[cfg(unix)]
fn connect() -> Option<UnixStream> {
    socket_paths()
        .into_iter()
        .find_map(|path| UnixStream::connect(path).ok())
}

#[cfg(unix)]
fn write_frame(stream: &mut UnixStream, opcode: u32, payload: &str) -> std::io::Result<()> {
    stream.write_all(&opcode.to_le_bytes())?;
    stream.write_all(&(payload.len() as u32).to_le_bytes())?;
    stream.write_all(payload.as_bytes())?;
    stream.flush()
}

/// Drains Discord's replies, answers PING with PONG, and flips `alive` off when
/// the socket closes. Without this the receive buffer fills up over a long
/// session and a Discord restart goes unnoticed.
#[cfg(unix)]
fn spawn_reader(stream: Arc<Mutex<UnixStream>>, alive: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let reader = stream
            .lock()
            .ok()
            .and_then(|stream| stream.try_clone().ok());
        let Some(mut reader) = reader else {
            alive.store(false, Ordering::Relaxed);
            return;
        };
        loop {
            let mut header = [0u8; 8];
            if reader.read_exact(&mut header).is_err() {
                break;
            }
            let Ok(opcode_bytes) = header[..4].try_into() else {
                break;
            };
            let Ok(length_bytes) = header[4..].try_into() else {
                break;
            };
            let opcode = u32::from_le_bytes(opcode_bytes);
            let length = u32::from_le_bytes(length_bytes) as usize;
            if length > 1024 * 1024 {
                break;
            }
            let mut payload = vec![0u8; length];
            if reader.read_exact(&mut payload).is_err() {
                break;
            }
            if opcode == 3 {
                // PING (3) must be answered with PONG (4) and the same payload.
                if let Ok(mut stream) = stream.lock() {
                    let _ = write_frame(&mut stream, 4, &String::from_utf8_lossy(&payload));
                }
            }
        }
        alive.store(false, Ordering::Relaxed);
    });
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

/// Discord rejects newlines in activity text, and a very long mod or profile
/// name must not break the whole presence payload.
fn clean(value: &str) -> String {
    value
        .chars()
        .map(|character| if character.is_control() { ' ' } else { character })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_FIELD_CHARS)
        .collect()
}

impl Discord {
    /// What the launcher window is doing. Ignored while a game runs, but kept so
    /// the correct line comes back the moment the last game exits.
    pub fn set_activity(&mut self, details: &str, context: &str) {
        self.activity = Activity::new(details, context, self.started);
        self.sync();
    }

    /// Called when Java is about to be prepared, then again once it is running.
    /// The profile id lets several games coexist: only the newest is shown, and
    /// clearing it reveals the one still running underneath.
    pub fn set_game(&mut self, profile_id: &str, details: &str, context: &str) {
        if let Some(activity) = Activity::new(details, context, now_secs()) {
            self.games.retain(|(id, _)| id != profile_id);
            self.games.push((profile_id.to_string(), activity));
        }
        self.sync();
    }

    /// Ends one game; the next running game or the launcher activity takes over.
    pub fn clear_game(&mut self, profile_id: &str) {
        self.games.retain(|(id, _)| id != profile_id);
        self.sync();
    }

    /// Turns presence off (clearing it on Discord and dropping the socket) or
    /// back on with the activity that is already in memory.
    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled == enabled {
            return;
        }
        self.enabled = enabled;
        if enabled {
            self.refresh();
        } else {
            self.clear_remote();
            self.disconnect();
            self.applied = None;
        }
    }

    /// Closes the IPC socket. The reader thread holds a clone of the stream, so
    /// taking `self.stream` alone would leave the connection (and the thread)
    /// alive; shutting it down makes the read return and Discord clears the
    /// activity for this client.
    #[cfg(unix)]
    fn disconnect(&mut self) {
        if let Some(connection) = self.stream.take() {
            if let Ok(stream) = connection.stream.lock() {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        }
    }

    #[cfg(not(unix))]
    fn disconnect(&mut self) {}

    /// Applies the winning layer to Discord. Safe to call repeatedly; identical
    /// activity is not re-sent, and a missing Discord is retried later.
    pub fn sync(&mut self) {
        if !self.enabled {
            return;
        }
        let effective = self
            .games
            .last()
            .map(|(_, activity)| activity.clone())
            .or_else(|| self.activity.clone());
        match effective {
            None => {
                if self.applied.take().is_some() {
                    self.clear_remote();
                }
            }
            Some(activity) => {
                if self.applied.as_ref() == Some(&activity) && self.connected() {
                    return;
                }
                if self.send(&activity) {
                    self.applied = Some(activity);
                } else {
                    self.applied = None;
                }
            }
        }
    }

    /// Forces the current activity out again. The 20 s tick uses this so a
    /// Discord restart is repaired even when no launcher text changed.
    pub fn refresh(&mut self) {
        self.applied = None;
        self.sync();
    }

    fn connected(&self) -> bool {
        #[cfg(unix)]
        {
            self.stream
                .as_ref()
                .map(|connection| connection.alive.load(Ordering::Relaxed))
                .unwrap_or(false)
        }
        #[cfg(not(unix))]
        {
            false
        }
    }

    #[cfg(unix)]
    fn ensure_connected(&mut self) -> bool {
        if self.connected() {
            return true;
        }
        // Drop the dead socket before opening a new one.
        self.disconnect();
        let Some(mut stream) = connect() else {
            return false;
        };
        let handshake = json!({ "v": 1, "client_id": APP_ID }).to_string();
        if write_frame(&mut stream, 0, &handshake).is_err() {
            return false;
        }
        let stream = Arc::new(Mutex::new(stream));
        let alive = Arc::new(AtomicBool::new(true));
        spawn_reader(stream.clone(), alive.clone());
        self.stream = Some(Connection { stream, alive });
        true
    }

    #[cfg(not(unix))]
    fn ensure_connected(&mut self) -> bool {
        false
    }

    /// Writes one SET_ACTIVITY frame, reconnecting once if Discord restarted
    /// between updates.
    fn send(&mut self, activity: &Activity) -> bool {
        #[cfg(unix)]
        {
            let mut payload = serde_json::Map::new();
            payload.insert("details".into(), json!(&activity.details));
            if !activity.context.is_empty() {
                payload.insert("state".into(), json!(&activity.context));
            }
            payload.insert("timestamps".into(), json!({ "start": activity.started }));
            payload.insert("instance".into(), json!(true));
            let message = json!({
                "cmd": "SET_ACTIVITY",
                "args": {
                    "pid": std::process::id(),
                    "activity": serde_json::Value::Object(payload),
                },
                "nonce": uuid::Uuid::new_v4().to_string()
            })
            .to_string();

            for _ in 0..2 {
                if !self.ensure_connected() {
                    return false;
                }
                let written = self
                    .stream
                    .as_ref()
                    .map(|connection| {
                        connection
                            .stream
                            .lock()
                            .map(|mut stream| write_frame(&mut stream, 1, &message).is_ok())
                            .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if written {
                    return true;
                }
                self.disconnect();
            }
            false
        }
        #[cfg(not(unix))]
        {
            let _ = activity;
            false
        }
    }

    fn clear_remote(&mut self) {
        #[cfg(unix)]
        {
            let Some(connection) = self.stream.as_ref() else {
                return;
            };
            let payload = json!({
                "cmd": "SET_ACTIVITY",
                "args": { "pid": std::process::id(), "activity": null },
                "nonce": uuid::Uuid::new_v4().to_string()
            })
            .to_string();
            if let Ok(mut stream) = connection.stream.lock() {
                let _ = write_frame(&mut stream, 1, &payload);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{clean, Activity, Discord, APP_ID, MAX_FIELD_CHARS};
    use std::time::Duration;

    #[test]
    fn activity_text_is_single_line_and_bounded() {
        let text = clean("Looking at a mod\nwith a\r\nnewline\tand   spaces");
        assert_eq!(text, "Looking at a mod with a newline and spaces");

        let long = "x".repeat(MAX_FIELD_CHARS + 40);
        assert_eq!(clean(&long).chars().count(), MAX_FIELD_CHARS);
    }

    #[test]
    fn flatpak_and_snap_sockets_are_discovered() {
        let roots = vec![std::path::PathBuf::from("/run/user/1000")];
        let paths = super::socket_paths_in(&roots);
        for expected in [
            "/run/user/1000/discord-ipc-0",
            "/run/user/1000/app/com.discordapp.Discord/discord-ipc-0",
            "/run/user/1000/app/org.equicord.equibop/discord-ipc-0",
            "/run/user/1000/.flatpak/com.discordapp.Discord/xdg-run/discord-ipc-0",
            "/run/user/1000/snap.discord/discord-ipc-0",
        ] {
            assert!(
                paths.iter().any(|path| path == std::path::Path::new(expected)),
                "missing {expected}"
            );
        }
    }

    #[test]
    fn empty_details_are_rejected() {
        assert!(Activity::new("   \n ", "context", 1).is_none());
        let activity = Activity::new(" Browsing mods ", " Modrinth ", 7).unwrap();
        assert_eq!(activity.details, "Browsing mods");
        assert_eq!(activity.context, "Modrinth");
        assert_eq!(activity.started, 7);
    }

    /// Talks to a fake Discord socket: handshake/app id, game-over-launcher
    /// priority, multi-instance fallback, PING handling and reconnecting after
    /// Discord restarts, all without Discord installed.
    #[cfg(unix)]
    #[test]
    fn frames_cover_games_pings_and_reconnects() {
        use std::io::{Read, Write};
        use std::os::unix::net::{UnixListener, UnixStream};

        fn read_frame(stream: &mut UnixStream) -> Option<(u32, serde_json::Value)> {
            let mut header = [0u8; 8];
            stream.read_exact(&mut header).ok()?;
            let opcode = u32::from_le_bytes(header[..4].try_into().ok()?);
            let length = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
            if length > 64 * 1024 {
                return None;
            }
            let mut payload = vec![0u8; length];
            stream.read_exact(&mut payload).ok()?;
            Some((opcode, serde_json::from_slice(&payload).ok()?))
        }

        let dir = std::env::temp_dir().join(format!("weave-discord-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("discord-ipc-0");
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        // `socket_paths` reads this first, so the fake socket is the one used.
        std::env::set_var("XDG_RUNTIME_DIR", &dir);

        let (first_tx, first_rx) = std::sync::mpsc::channel();
        let (second_tx, second_rx) = std::sync::mpsc::channel();
        let (clear_tx, clear_rx) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let (second_release, second_released) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            let Ok((mut first, _)) = listener.accept() else {
                return;
            };
            // Handshake plus five activities below.
            let frames = (0..6).map(|_| read_frame(&mut first)).collect::<Vec<_>>();
            // Discord asks for a PONG reply; the launcher must answer it.
            let payload = br#""ping""#;
            let mut ping = Vec::new();
            ping.extend_from_slice(&3u32.to_le_bytes());
            ping.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            ping.extend_from_slice(payload);
            first.write_all(&ping).ok();
            let pong = read_frame(&mut first);
            let _ = first_tx.send((frames, pong));

            // Close the socket the way a Discord restart does.
            let _ = released.recv_timeout(Duration::from_secs(2));
            drop(first);
            let Ok((mut second, _)) = listener.accept() else {
                return;
            };
            let reconnect = (0..2).map(|_| read_frame(&mut second)).collect::<Vec<_>>();
            let _ = second_tx.send(reconnect);
            // Turning presence off must write a null activity and close this
            // socket rather than only forgetting it locally.
            let cleared = read_frame(&mut second);
            let _ = clear_tx.send(cleared);
            // Keep the new socket open through the final assertions, or the
            // reader's EOF handling races the connected check.
            let _ = second_released.recv_timeout(Duration::from_secs(2));
        });

        let mut presence = Discord::default();
        presence.set_activity("Browsing mods", "Modrinth · 1.21.1");
        presence.set_game("a", "Playing Survival", "Fabric 1.21.1 · 42 mods");
        presence.set_game("b", "Playing Creative", "NeoForge 1.21.1");
        // Newest game first, then the other one, then the launcher again.
        presence.clear_game("b");
        presence.clear_game("a");

        let (frames, pong) = first_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the launcher wrote no presence frames");
        assert_eq!(frames.len(), 6);

        let (opcode, handshake) = frames[0].as_ref().unwrap();
        assert_eq!(*opcode, 0);
        assert_eq!(handshake["v"], 1);
        assert_eq!(handshake["client_id"], APP_ID);

        let (_, browsing) = frames[1].as_ref().unwrap();
        assert_eq!(browsing["cmd"], "SET_ACTIVITY");
        assert_eq!(browsing["args"]["activity"]["details"], "Browsing mods");
        assert_eq!(browsing["args"]["activity"]["state"], "Modrinth · 1.21.1");
        assert!(browsing["args"]["activity"]["timestamps"]["start"].is_i64());

        let (_, first_game) = frames[2].as_ref().unwrap();
        assert_eq!(first_game["args"]["activity"]["details"], "Playing Survival");

        let (_, second_game) = frames[3].as_ref().unwrap();
        assert_eq!(second_game["args"]["activity"]["details"], "Playing Creative");

        // The profile that is still running comes back, not a launcher line.
        let (_, back_to_first) = frames[4].as_ref().unwrap();
        assert_eq!(
            back_to_first["args"]["activity"]["details"],
            "Playing Survival"
        );

        let (_, browsing_again) = frames[5].as_ref().unwrap();
        assert_eq!(
            browsing_again["args"]["activity"]["details"],
            "Browsing mods"
        );

        let (opcode, pong) = pong.expect("PING was not answered");
        assert_eq!(opcode, 4);
        assert_eq!(pong, serde_json::json!("ping"));
        assert!(presence.connected());

        let _ = release.send(());
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while presence.connected() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!presence.connected(), "a closed socket stayed connected");

        // The ticker's forced re-send reconnects and restores the activity.
        presence.refresh();
        let reconnect = second_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the launcher did not reconnect");
        let (_, handshake) = reconnect[0].as_ref().unwrap();
        assert_eq!(handshake["client_id"], APP_ID);
        let (_, activity) = reconnect[1].as_ref().unwrap();
        assert_eq!(activity["args"]["activity"]["details"], "Browsing mods");
        assert!(presence.connected());

        presence.set_enabled(false);
        let cleared = clear_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("disabling did not clear the remote activity")
            .expect("the clear frame was not readable");
        assert_eq!(cleared.0, 1);
        assert_eq!(cleared.1["cmd"], "SET_ACTIVITY");
        assert!(cleared.1["args"]["activity"].is_null());
        assert!(!presence.connected());

        let _ = second_release.send(());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
