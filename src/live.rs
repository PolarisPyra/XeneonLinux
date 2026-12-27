use std::{fs, process::Command};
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
#[derive(Default, Clone)]
pub struct Live {
    pub values: [Option<f32>; 4],
    pub title: String,
    pub artist: String,
    pub clock: String,
    pub player: String,
    prev: (u64, u64),
}
fn sys(name: &str) -> String {
    fs::read_to_string(name).unwrap_or_default()
}
impl Live {
    pub fn sample(&mut self) {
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
                self.values[0] = Some(
                    100. * (1.
                        - idle.saturating_sub(self.prev.1) as f32 / (sum - self.prev.0) as f32),
                );
            }
            self.prev = (sum, idle);
        }
        let mem = sys("/proc/meminfo");
        let field = |s: &str| {
            mem.lines()
                .find(|l| l.starts_with(s))?
                .split_whitespace()
                .nth(1)?
                .parse::<f32>()
                .ok()
        };
        self.values[1] = field("MemAvailable:")
            .zip(field("MemTotal:"))
            .map(|(a, t)| 100. * (1. - a / t));
        let gpu = output(
            "nvidia-smi",
            &[
                "--query-gpu=utilization.gpu,temperature.gpu",
                "--format=csv,noheader,nounits",
            ],
        );
        let mut parts = gpu
            .lines()
            .next()
            .unwrap_or("")
            .split(',')
            .map(|v| v.trim().parse().ok());
        self.values[2] = parts.next().flatten();
        self.values[3] = parts.next().flatten();
        self.clock = output("date", &["+%H:%M"]);
        let players = output("busctl", &["--user", "--no-legend", "list"]);
        let mut list = players
            .lines()
            .filter_map(|s| s.split_whitespace().next())
            .filter(|s| s.starts_with("org.mpris.MediaPlayer2."));
        self.player = list
            .clone()
            .find(|s| {
                output(
                    "busctl",
                    &[
                        "--user",
                        "get-property",
                        s,
                        "/org/mpris/MediaPlayer2",
                        "org.mpris.MediaPlayer2.Player",
                        "PlaybackStatus",
                    ],
                )
                .contains("Playing")
            })
            .or_else(|| list.next())
            .unwrap_or("")
            .into();
        let raw = if self.player.is_empty() {
            String::new()
        } else {
            output(
                "busctl",
                &[
                    "--user",
                    "--json=short",
                    "get-property",
                    &self.player,
                    "/org/mpris/MediaPlayer2",
                    "org.mpris.MediaPlayer2.Player",
                    "Metadata",
                ],
            )
        };
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
        self.title = v["data"]["xesam:title"]["data"]
            .as_str()
            .unwrap_or("No active media")
            .into();
        self.artist = v["data"]["xesam:artist"]["data"][0]
            .as_str()
            .unwrap_or("")
            .into();
    }
}
pub fn media(player: String, method: &'static str) {
    if !player.is_empty() {
        std::thread::spawn(move || {
            output(
                "busctl",
                &[
                    "--user",
                    "call",
                    &player,
                    "/org/mpris/MediaPlayer2",
                    "org.mpris.MediaPlayer2.Player",
                    method,
                ],
            )
        });
    }
}
