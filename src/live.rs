use crate::widgets::SENSORS;
use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    fs,
    hash::{Hash, Hasher},
    path::PathBuf,
    process::Command,
    sync::{
        Mutex, OnceLock,
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};
use zbus::zvariant::Value;
pub fn output(bin: &str, args: &[&str]) -> String {
    Command::new("timeout")
        .arg("3")
        .arg(bin)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().into())
        .unwrap_or_default()
}
/// Sampler wake-up: media and volume actions ask the sampler threads to
/// re-read state right away instead of waiting for their next poll.
static WAKE: OnceLock<Vec<Sender<()>>> = OnceLock::new();

pub fn set_wake(senders: Vec<Sender<()>>) {
    let _ = WAKE.set(senders);
}

fn wake() {
    if let Some(senders) = WAKE.get() {
        for sender in senders {
            let _ = sender.send(());
        }
    }
}

/// Run a command in the background without waiting for it.
pub fn spawn(bin: &str, args: &[&str]) {
    let mut c = Command::new(bin);
    c.args(args);
    std::thread::spawn(move || {
        if let Ok(mut child) = c.spawn() {
            let _ = child.wait();
        }
    });
}
pub const HISTORY: usize = 60;
#[derive(Default, Clone, PartialEq)]
pub struct AppVolume {
    pub index: u32,
    pub name: String,
    pub icon: String,
    pub volume: u32,
    pub muted: bool,
}
#[derive(Default, Clone, PartialEq)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art: Option<PathBuf>,
    pub playing: bool,
    pub position: f32,
    pub length: f32,
    pub player: String,
}
#[derive(Default, Clone, PartialEq)]
pub struct Live {
    /// Values for each entry of `widgets::SENSORS`.
    pub sensors: [Option<f32>; SENSORS.len()],
    pub history: [Vec<f32>; SENSORS.len()],
    /// Active MPRIS player across all media sources (for the Media widget).
    pub media: Media,
    /// Active dedicated music player only (for the Volume Mixer transport bar).
    pub music: Media,
    pub volume: u32,
    pub muted: bool,
    pub apps: Vec<AppVolume>,
    prev: (u64, u64),
}
fn sys(name: &str) -> String {
    fs::read_to_string(name).unwrap_or_default()
}
/// First temperature input of the hwmon device called `name`, in °C.
fn hwmon(name: &str) -> Option<f32> {
    fs::read_dir("/sys/class/hwmon")
        .ok()?
        .flatten()
        .find_map(|d| {
            let p = d.path();
            (fs::read_to_string(p.join("name")).ok()?.trim() == name)
                .then(|| fs::read_to_string(p.join("temp1_input")).ok())
                .flatten()
                .and_then(|v| v.trim().parse::<f32>().ok())
                .map(|v| v / 1000.)
        })
}
pub fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache")
        })
        .join("xeneonlinux")
}
/// Resolve MPRIS art to a local file. Remote covers are downloaded once in the
/// background; until they arrive the previous image is kept, so sampling never
/// blocks on the network.
fn art(url: &str) -> Option<PathBuf> {
    if let Some(p) = url.strip_prefix("file://") {
        return Some(PathBuf::from(p.replace("%20", " ")));
    }
    if !url.starts_with("http") {
        return None;
    }
    let mut h = DefaultHasher::new();
    url.hash(&mut h);
    let dir = cache_dir().join("art");
    let path = dir.join(format!("{:016x}", h.finish()));
    if path.exists() {
        return Some(path);
    }
    static PENDING: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    let fresh = PENDING
        .get_or_init(Default::default)
        .lock()
        .map(|mut set| set.insert(url.to_string()))
        .unwrap_or(false);
    if fresh {
        let url = url.to_string();
        std::thread::spawn(move || {
            let _ = fs::create_dir_all(&dir);
            let tmp = path.with_extension("part");
            output(
                "curl",
                &["-sfL", "-m", "8", "-o", tmp.to_str().unwrap_or(""), &url],
            );
            let _ = fs::rename(&tmp, &path);
            if let Some(set) = PENDING.get() {
                set.lock().unwrap().remove(&url);
            }
        });
    }
    None
}

/// A persistent session-bus connection for MPRIS polling, so reading player
/// state costs a socket round trip instead of spawning busctl each time.
struct Mpris {
    conn: zbus::blocking::Connection,
    /// Cached music-player classification per active MPRIS bus name.
    music_cache: HashMap<String, bool>,
}

impl Mpris {
    fn connect() -> Option<Self> {
        let conn = zbus::blocking::connection::Builder::session()
            .ok()?
            .method_timeout(std::time::Duration::from_millis(400))
            .build()
            .ok()?;
        Some(Self {
            conn,
            music_cache: HashMap::new(),
        })
    }
    fn players(&self) -> Vec<String> {
        let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(&self.conn) else {
            return Vec::new();
        };
        dbus.list_names()
            .map(|names| {
                names
                    .iter()
                    .map(|n| n.to_string())
                    .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
                    .collect()
            })
            .unwrap_or_default()
    }
    fn root_proxy(&self, player: &str) -> Option<zbus::blocking::Proxy<'static>> {
        zbus::blocking::Proxy::new(
            &self.conn,
            player.to_string(),
            "/org/mpris/MediaPlayer2",
            "org.mpris.MediaPlayer2",
        )
        .ok()
    }
    fn proxy(&self, player: &str) -> Option<zbus::blocking::Proxy<'static>> {
        zbus::blocking::Proxy::new(
            &self.conn,
            player.to_string(),
            "/org/mpris/MediaPlayer2",
            "org.mpris.MediaPlayer2.Player",
        )
        .ok()
    }
    fn is_music_player(&mut self, player: &str) -> bool {
        if let Some(&cached) = self.music_cache.get(player) {
            return cached;
        }
        let (desktop_entry, identity, mimes) = match self.root_proxy(player) {
            Some(root) => (
                root.get_property::<String>("DesktopEntry")
                    .unwrap_or_default(),
                root.get_property::<String>("Identity").unwrap_or_default(),
                root.get_property::<Vec<String>>("SupportedMimeTypes")
                    .unwrap_or_default(),
            ),
            None => (String::new(), String::new(), Vec::new()),
        };
        let is_music = classify_music_player(
            player,
            &desktop_entry,
            &identity,
            &mimes,
            crate::feeds::desktop_music_player,
        );
        self.music_cache.insert(player.to_string(), is_music);
        is_music
    }
    fn read_media(&self, chosen: Option<(String, bool)>) -> Media {
        let Some((player, playing)) = chosen else {
            return Media::default();
        };
        let Some(proxy) = self.proxy(&player) else {
            return Media {
                player,
                playing,
                ..Default::default()
            };
        };
        let meta = match proxy.get_property::<zbus::zvariant::OwnedValue>("Metadata") {
            Ok(value) => parse_metadata(&value),
            Err(_) => Metadata::default(),
        };
        Media {
            title: meta.title.unwrap_or_else(|| "Unknown title".into()),
            artist: meta.artist.unwrap_or_default(),
            album: meta.album.unwrap_or_default(),
            art: meta.art.as_deref().and_then(art),
            playing,
            length: meta.length.unwrap_or(0) as f32 / 1e6,
            position: proxy
                .get_property::<i64>("Position")
                .map(|us| us as f32 / 1e6)
                .unwrap_or(0.),
            player,
        }
    }
}

/// Well-known dedicated music players (including CLI/daemon players that may
/// not ship a `.desktop` file).
const KNOWN_MUSIC_PLAYERS: &[&str] = &[
    "amarok",
    "amberol",
    "audacious",
    "audirvana",
    "banshee",
    "cantata",
    "cider",
    "clementine",
    "cmus",
    "deadbeef",
    "deezer",
    "elisa",
    "euphonica",
    "exaile",
    "feishin",
    "fooyin",
    "g4music",
    "gapless",
    "gmusicbrowser",
    "goodvibes",
    "guayadeque",
    "harmonoid",
    "high-tide",
    "juk",
    "kew",
    "lollypop",
    "lxmusic",
    "moc",
    "monophony",
    "mpd",
    "mpdris2",
    "musikcube",
    "navidrome",
    "ncspot",
    "nuclear",
    "nuvola",
    "overture",
    "pear-desktop",
    "plexamp",
    "pragha",
    "qobuz",
    "qmmp",
    "quodlibet",
    "rhythmbox",
    "roon",
    "sayonara",
    "shortwave",
    "sonixd",
    "spotify",
    "spotify_player",
    "spotifyd",
    "strawberry",
    "supersonic",
    "tauon",
    "tauonmb",
    "termusic",
    "tidal-hifi",
    "viper music",
    "viper_music",
    "yarock",
    "youtube-music",
];

/// Bus-name bases that bridge browsers or remote devices rather than being
/// dedicated music players.
const NON_MUSIC_BUS_BASES: &[&str] = &[
    "plasma-browser-integration",
    "kdeconnect",
    "gsconnect",
    "firefox",
    "mozilla",
    "brave",
    "vivaldi",
    "opera",
    "edge",
    "zen",
    "helium",
    "librewolf",
    "floorp",
    "waterfox",
    "ladybird",
    "epiphany",
    "falkon",
    "qutebrowser",
];

fn normalize_token(s: &str) -> String {
    let s = s.trim().to_ascii_lowercase();
    s.strip_suffix(".desktop").unwrap_or(&s).to_string()
}

fn mpris_bus_base(bus_name: &str) -> String {
    let rest = bus_name
        .strip_prefix("org.mpris.MediaPlayer2.")
        .unwrap_or(bus_name);
    let base = rest.split(".instance").next().unwrap_or(rest);
    base.to_ascii_lowercase()
}

fn matches_known_music(token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    if KNOWN_MUSIC_PLAYERS.contains(&token) {
        return true;
    }
    token
        .rsplit('.')
        .next()
        .is_some_and(|tail| KNOWN_MUSIC_PLAYERS.contains(&tail))
}

/// Decide whether an MPRIS player is a dedicated music player, excluding web
/// browsers (YouTube, etc.), video players, DAWs, and chat apps.
pub(crate) fn classify_music_player(
    bus_name: &str,
    desktop_entry: &str,
    identity: &str,
    supported_mimes: &[String],
    desktop_lookup: impl Fn(&str, &str, &str) -> Option<bool>,
) -> bool {
    let bus_base = mpris_bus_base(bus_name);
    if matches!(
        bus_base.as_str(),
        "plasma-browser-integration" | "kdeconnect" | "gsconnect"
    ) {
        return false;
    }
    let de = normalize_token(desktop_entry);
    let id = normalize_token(identity);

    // Prefer installed `.desktop` metadata first: Electron apps share the
    // `chromium.instance*` bus name with browsers, so their DesktopEntry or
    // Identity is what separates e.g. Feishin (music) from Helium (browser).
    if let Some(is_music) = desktop_lookup(&de, &id, &bus_base) {
        return is_music;
    }

    if matches_known_music(&de) || matches_known_music(&id) || matches_known_music(&bus_base) {
        return true;
    }

    // If a player declares only audio MIME types (and is not a known browser),
    // treat it as an audio/music player.
    let is_browser_bus =
        bus_base == "chromium" || bus_base == "chrome" || NON_MUSIC_BUS_BASES.contains(&bus_base.as_str());
    if !is_browser_bus && !supported_mimes.is_empty() {
        let has_audio = supported_mimes
            .iter()
            .any(|m| m.trim().to_ascii_lowercase().starts_with("audio/"));
        let has_video = supported_mimes
            .iter()
            .any(|m| m.trim().to_ascii_lowercase().starts_with("video/"));
        if has_audio && !has_video {
            return true;
        }
    }

    false
}

/// Dictionary values in `a{sv}` arrive wrapped in a variant; strip that.
fn unwrap<'a>(value: &'a Value<'a>) -> &'a Value<'a> {
    match value {
        Value::Value(inner) => unwrap(inner),
        other => other,
    }
}

fn str_value(value: &Value<'_>) -> Option<String> {
    match unwrap(value) {
        Value::Str(s) => Some(s.to_string()),
        _ => None,
    }
}

fn first_string(value: &Value<'_>) -> Option<String> {
    match unwrap(value) {
        Value::Array(items) => items.iter().find_map(str_value),
        other => str_value(other),
    }
}

fn int_value(value: &Value<'_>) -> Option<i64> {
    match unwrap(value) {
        Value::I64(v) => Some(*v),
        Value::U64(v) => i64::try_from(*v).ok(),
        Value::I32(v) => Some(i64::from(*v)),
        Value::U32(v) => Some(i64::from(*v)),
        _ => None,
    }
}

/// Fields read from an MPRIS `Metadata` dictionary.
#[derive(Default)]
struct Metadata {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    art: Option<String>,
    length: Option<i64>,
}

fn parse_metadata(value: &Value<'_>) -> Metadata {
    let mut meta = Metadata::default();
    let Value::Dict(dict) = unwrap(value) else {
        return meta;
    };
    for (key, value) in dict.iter() {
        let Some(key) = str_value(key) else { continue };
        match key.as_str() {
            "xesam:title" => meta.title = str_value(value),
            "xesam:artist" => meta.artist = first_string(value),
            "xesam:album" => meta.album = str_value(value),
            "mpris:artUrl" => meta.art = str_value(value),
            "mpris:length" => meta.length = int_value(value),
            _ => {}
        }
    }
    meta
}
impl Live {
    pub fn value(&self, s: crate::widgets::Sensor) -> Option<f32> {
        self.sensors[s.index()]
    }
    pub fn sample_sensors(&mut self) {
        let mut v = [None; SENSORS.len()];
        let cpu: Vec<u64> = sys("/proc/stat")
            .lines()
            .next()
            .unwrap_or("")
            .split_whitespace()
            .skip(1)
            .take(8)
            .filter_map(|v| v.parse().ok())
            .collect();
        if cpu.len() == 8 {
            let sum = cpu.iter().sum::<u64>();
            let idle = cpu[3] + cpu[4];
            if sum > self.prev.0 && self.prev.0 != 0 {
                v[0] = Some(
                    100. * (1.
                        - idle.saturating_sub(self.prev.1) as f32 / (sum - self.prev.0) as f32),
                );
            } else {
                v[0] = self.sensors[0];
            }
            self.prev = (sum, idle);
        }
        v[1] = hwmon("k10temp").or_else(|| hwmon("coretemp"));
        let mem = sys("/proc/meminfo");
        let field = |s: &str| {
            mem.lines()
                .find(|l| l.starts_with(s))?
                .split_whitespace()
                .nth(1)?
                .parse::<f32>()
                .ok()
        };
        v[2] = field("MemAvailable:")
            .zip(field("MemTotal:"))
            .map(|(a, t)| 100. * (1. - a / t));
        let gpu = output(
            "nvidia-smi",
            &[
                "--query-gpu=utilization.gpu,temperature.gpu,power.draw,memory.used,memory.total",
                "--format=csv,noheader,nounits",
            ],
        );
        let g: Vec<Option<f32>> = gpu
            .lines()
            .next()
            .unwrap_or("")
            .split(',')
            .map(|v| v.trim().parse().ok())
            .collect();
        let at = |i: usize| g.get(i).copied().flatten();
        v[3] = at(0);
        v[4] = at(1);
        v[5] = at(2);
        v[6] = at(3).zip(at(4)).map(|(u, t)| 100. * u / t);
        v[7] = hwmon("nvme");
        self.sensors = v;
        for (h, x) in self.history.iter_mut().zip(v) {
            if h.len() >= HISTORY {
                h.remove(0);
            }
            h.push(x.unwrap_or(0.));
        }
    }
    pub fn merge_media(&mut self, src: Live) {
        self.media = src.media;
        self.music = src.music;
    }
    pub fn merge_audio(&mut self, src: Live) {
        self.volume = src.volume;
        self.muted = src.muted;
        self.apps = src.apps;
    }
    pub fn merge_sensors(&mut self, src: Live) {
        self.sensors = src.sensors;
        self.history = src.history;
        self.prev = src.prev;
    }
    pub fn sample_media(&mut self) {
        static MPRIS: OnceLock<Mutex<Option<Mpris>>> = OnceLock::new();
        let mpris = MPRIS.get_or_init(|| Mutex::new(None));
        let mut guard = mpris.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = Mpris::connect();
        }
        let Some(bus) = guard.as_mut() else {
            return;
        };
        let players = bus.players();
        bus.music_cache
            .retain(|name, _| players.iter().any(|p| p == name));
        // Prefer a playing player, then a paused one, then any other: a browser
        // with an idle media session should not hide a paused music player.
        // Track both the best overall player (Media widget) and the best
        // dedicated music player (Volume Mixer bar).
        let mut best_media: Option<(String, bool)> = None;
        let mut best_media_rank = 0;
        let mut best_music: Option<(String, bool)> = None;
        let mut best_music_rank = 0;
        for player in &players {
            let Some(proxy) = bus.proxy(player) else {
                continue;
            };
            let status = proxy
                .get_property::<String>("PlaybackStatus")
                .unwrap_or_default();
            let playing = status == "Playing";
            let rank = match status.as_str() {
                "Playing" => 3,
                "Paused" => 2,
                _ => 1,
            };
            if rank > best_media_rank {
                best_media_rank = rank;
                best_media = Some((player.clone(), playing));
            }
            if rank > best_music_rank && bus.is_music_player(player) {
                best_music_rank = rank;
                best_music = Some((player.clone(), playing));
            }
            if best_media_rank == 3 && best_music_rank == 3 {
                break;
            }
        }
        let same = best_media == best_music;
        self.media = bus.read_media(best_media);
        self.music = if same {
            self.media.clone()
        } else {
            bus.read_media(best_music)
        };
    }
    pub fn sample_audio(&mut self) {
        // A failed or timed-out poll must not blank the mixer: when `wpctl` or
        // `pactl` returns nothing, keep the values that are already on screen
        // and try again on the next tick.
        let master = output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]);
        if let Some(v) = master
            .split_whitespace()
            .nth(1)
            .and_then(|v| v.parse::<f32>().ok())
        {
            self.volume = (v * 100.).round() as u32;
            self.muted = master.contains("MUTED");
        }
        let raw = output("pactl", &["-f", "json", "list", "sink-inputs"]);
        if raw.is_empty() {
            return;
        }
        let Ok(list) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) else {
            return;
        };
        let mut apps: Vec<AppVolume> = list
            .iter()
            .filter_map(|i| {
                let props = &i["properties"];
                let name = props["application.name"]
                    .as_str()
                    .or(props["media.name"].as_str())?
                    .to_string();
                let volume = i["volume"].as_object()?.values().next()?["value_percent"]
                    .as_str()?
                    .trim_end_matches('%')
                    .parse()
                    .ok()?;
                Some(AppVolume {
                    index: i["index"].as_u64()? as u32,
                    icon: props["application.icon_name"]
                        .as_str()
                        .or(props["application.process.binary"].as_str())
                        .unwrap_or("")
                        .into(),
                    name,
                    volume,
                    muted: i["mute"].as_bool().unwrap_or(false),
                })
            })
            .collect();
        // One fader per app, keeping its first stream, wherever the duplicates
        // sit in the list.
        let mut named = std::collections::HashSet::new();
        apps.retain(|a| named.insert(a.name.clone()));
        self.apps = apps;
    }
}
pub fn media(player: String, method: &'static str) {
    if !player.is_empty() {
        spawn(
            "busctl",
            &[
                "--user",
                "call",
                &player,
                "/org/mpris/MediaPlayer2",
                "org.mpris.MediaPlayer2.Player",
                method,
            ],
        );
        wake();
    }
}
/// Set a channel's volume, coalescing bursts so dragging a fader sends one
/// command per channel every ~45 ms instead of one per pointer movement.
pub fn set_volume(app: Option<u32>, percent: u32) {
    static QUEUE: OnceLock<Sender<(Option<u32>, u32)>> = OnceLock::new();
    let tx = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || volume_worker(rx));
        tx
    });
    let _ = tx.send((app, percent));
}

fn volume_worker(rx: Receiver<(Option<u32>, u32)>) {
    use std::collections::HashMap;
    while let Ok(first) = rx.recv() {
        let mut pending: HashMap<Option<u32>, u32> = HashMap::new();
        pending.insert(first.0, first.1);
        // First command goes out immediately; later ones within the window
        // collapse into the latest value per channel.
        let deadline = Instant::now() + Duration::from_millis(45);
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(remaining) {
                Ok((app, percent)) => {
                    pending.insert(app, percent);
                }
                Err(_) => break,
            }
        }
        for (app, percent) in pending {
            let p = format!("{}%", percent.min(100));
            let mut cmd = match app {
                Some(i) => {
                    let mut c = Command::new("pactl");
                    c.args(["set-sink-input-volume", &i.to_string(), &p]);
                    c
                }
                None => {
                    let mut c = Command::new("wpctl");
                    c.args(["set-volume", "@DEFAULT_AUDIO_SINK@", &p]);
                    c
                }
            };
            let _ = cmd
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
        wake();
    }
}
pub fn toggle_mute(app: Option<u32>) {
    match app {
        Some(i) => spawn("pactl", &["set-sink-input-mute", &i.to_string(), "toggle"]),
        None => spawn("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]),
    }
    wake();
}

#[cfg(test)]
mod tests {
    use super::classify_music_player;

    fn no_desktop(_: &str, _: &str, _: &str) -> Option<bool> {
        None
    }

    #[test]
    fn filters_browsers_and_non_music_players() {
        // Browser on Chromium MPRIS bus with desktop classification.
        assert!(!classify_music_player(
            "org.mpris.MediaPlayer2.chromium.instance3226669",
            "helium",
            "Helium",
            &[],
            |de, _, _| (de == "helium").then_some(false),
        ));
        // Browser with no desktop file found.
        assert!(!classify_music_player(
            "org.mpris.MediaPlayer2.chromium.instance1234",
            "chromium",
            "Chromium",
            &[],
            no_desktop,
        ));
        assert!(!classify_music_player(
            "org.mpris.MediaPlayer2.firefox.instance_1_2",
            "firefox",
            "Mozilla Firefox",
            &[],
            no_desktop,
        ));
        // KDE Plasma Browser Integration is always excluded even if its metadata
        // looks unusual.
        assert!(!classify_music_player(
            "org.mpris.MediaPlayer2.plasma-browser-integration",
            "spotify",
            "Spotify",
            &[],
            |_, _, _| Some(true),
        ));
        // Video player with video + audio MIME types.
        assert!(!classify_music_player(
            "org.mpris.MediaPlayer2.mpv",
            "mpv",
            "mpv",
            &["audio/mpeg".into(), "video/mp4".into()],
            no_desktop,
        ));
    }

    #[test]
    fn allows_dedicated_music_players_including_electron_and_daemons() {
        // Electron music player sharing the chromium.instance bus name.
        assert!(classify_music_player(
            "org.mpris.MediaPlayer2.chromium.instance9999",
            "feishin",
            "Feishin",
            &[],
            |de, _, _| (de == "feishin").then_some(true),
        ));
        // Native players matched via desktop metadata.
        assert!(classify_music_player(
            "org.mpris.MediaPlayer2.overture",
            "overture",
            "Overture",
            &[],
            |de, _, _| (de == "overture").then_some(true),
        ));
        // CLI/daemon players without desktop files.
        assert!(classify_music_player(
            "org.mpris.MediaPlayer2.mpd",
            "",
            "Music Player Daemon",
            &[],
            no_desktop,
        ));
        assert!(classify_music_player(
            "org.mpris.MediaPlayer2.ncspot",
            "",
            "ncspot",
            &[],
            no_desktop,
        ));
        // Reverse-DNS bus name for a known player.
        assert!(classify_music_player(
            "org.mpris.MediaPlayer2.io.bassi.Amberol",
            "",
            "Amberol",
            &[],
            no_desktop,
        ));
        // Unknown audio-only player identified by SupportedMimeTypes.
        assert!(classify_music_player(
            "org.mpris.MediaPlayer2.customplayer",
            "",
            "CustomPlayer",
            &["audio/flac".into(), "audio/mpeg".into()],
            no_desktop,
        ));
    }
}
