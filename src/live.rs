use crate::widgets::SENSORS;
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    path::PathBuf,
    process::Command,
};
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
#[derive(Default, Clone)]
pub struct Live {
    /// Values for each entry of `widgets::SENSORS`.
    pub sensors: [Option<f32>; SENSORS.len()],
    pub history: [Vec<f32>; SENSORS.len()],
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art: Option<PathBuf>,
    pub playing: bool,
    pub position: f32,
    pub length: f32,
    pub player: String,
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
/// Resolve MPRIS art to a local file, downloading remote covers once into the cache.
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
    if !path.exists() {
        fs::create_dir_all(&dir).ok()?;
        let tmp = path.with_extension("part");
        output("curl", &["-sfL", "-m", "3", "-o", tmp.to_str()?, url]);
        fs::rename(&tmp, &path).ok()?;
    }
    Some(path)
}
fn mpris(player: &str, prop: &str) -> serde_json::Value {
    serde_json::from_str(&output(
        "busctl",
        &[
            "--user",
            "--json=short",
            "get-property",
            player,
            "/org/mpris/MediaPlayer2",
            "org.mpris.MediaPlayer2.Player",
            prop,
        ],
    ))
    .unwrap_or_default()
}
impl Live {
    pub fn value(&self, s: crate::widgets::Sensor) -> Option<f32> {
        self.sensors[s.index()]
    }
    pub fn sample(&mut self) {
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
        self.sample_media();
        self.sample_audio();
    }
    fn sample_media(&mut self) {
        let players = output("busctl", &["--user", "--no-legend", "list"]);
        let list: Vec<&str> = players
            .lines()
            .filter_map(|s| s.split_whitespace().next())
            .filter(|s| s.starts_with("org.mpris.MediaPlayer2."))
            .collect();
        let status = |p: &str| mpris(p, "PlaybackStatus")["data"].as_str() == Some("Playing");
        let playing = list.iter().find(|p| status(p));
        self.playing = playing.is_some();
        self.player = playing
            .or(list.first())
            .map(|s| s.to_string())
            .unwrap_or_default();
        if self.player.is_empty() {
            self.title = "No active media".into();
            self.artist.clear();
            self.album.clear();
            self.art = None;
            self.position = 0.;
            self.length = 0.;
            return;
        }
        let m = mpris(&self.player, "Metadata");
        let d = &m["data"];
        self.title = d["xesam:title"]["data"]
            .as_str()
            .unwrap_or("Unknown title")
            .into();
        self.artist = d["xesam:artist"]["data"][0].as_str().unwrap_or("").into();
        self.album = d["xesam:album"]["data"].as_str().unwrap_or("").into();
        self.art = d["mpris:artUrl"]["data"].as_str().and_then(art);
        self.length = d["mpris:length"]["data"].as_f64().unwrap_or(0.) as f32 / 1e6;
        self.position = mpris(&self.player, "Position")["data"]
            .as_f64()
            .unwrap_or(0.) as f32
            / 1e6;
    }
    fn sample_audio(&mut self) {
        let master = output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]);
        self.muted = master.contains("MUTED");
        self.volume = master
            .split_whitespace()
            .nth(1)
            .and_then(|v| v.parse::<f32>().ok())
            .map(|v| (v * 100.).round() as u32)
            .unwrap_or(0);
        let raw = output("pactl", &["-f", "json", "list", "sink-inputs"]);
        let list: Vec<serde_json::Value> = serde_json::from_str(&raw).unwrap_or_default();
        self.apps = list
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
        self.apps.dedup_by(|a, b| a.name == b.name);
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
    }
}
pub fn set_volume(app: Option<u32>, percent: u32) {
    let p = format!("{}%", percent.min(150));
    match app {
        Some(i) => spawn("pactl", &["set-sink-input-volume", &i.to_string(), &p]),
        None => spawn("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &p]),
    }
}
pub fn toggle_mute(app: Option<u32>) {
    match app {
        Some(i) => spawn("pactl", &["set-sink-input-mute", &i.to_string(), "toggle"]),
        None => spawn("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]),
    }
}
