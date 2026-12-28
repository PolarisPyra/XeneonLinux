//! Background feeds for widgets: desktop notifications, Twitch chat, installed apps and icons.
use std::{
    collections::{HashMap, VecDeque},
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::Duration,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub app: String,
    pub summary: String,
    pub body: String,
}

static NOTES: OnceLock<Arc<Mutex<VecDeque<Note>>>> = OnceLock::new();

/// Recent desktop notifications, newest first. Starts the session-bus monitor on first use.
pub fn notifications() -> Vec<Note> {
    NOTES
        .get_or_init(|| {
            let store = Arc::new(Mutex::new(VecDeque::new()));
            let s = store.clone();
            thread::spawn(move || {
                loop {
                    monitor(&s);
                    thread::sleep(Duration::from_secs(5));
                }
            });
            store
        })
        .lock()
        .map(|q| q.iter().cloned().collect())
        .unwrap_or_default()
}

fn unquote(s: &str) -> String {
    s.trim_end_matches('"')
        .replace("\\\"", "\"")
        .replace("\\n", " ")
}

/// Parse `dbus-monitor` output into notifications. Strings may span multiple lines.
pub fn parse_notify(lines: impl Iterator<Item = String>, mut emit: impl FnMut(Note)) {
    let mut strings: Option<Vec<String>> = None;
    let mut open: Option<String> = None;
    for line in lines {
        if let Some(mut cur) = open.take() {
            cur.push(' ');
            cur.push_str(line.trim());
            if line.trim_end().ends_with('"') && !line.trim_end().ends_with("\\\"") {
                if let Some(v) = strings.as_mut() {
                    v.push(unquote(&cur));
                }
            } else {
                open = Some(cur);
                continue;
            }
        } else if line.starts_with("method call") {
            strings = line.contains("member=Notify").then(Vec::new);
            continue;
        } else if let Some(rest) = line.trim_start().strip_prefix("string \"") {
            if let Some(v) = strings.as_mut() {
                let t = rest.trim_end();
                if t.ends_with('"') && !t.ends_with("\\\"") {
                    v.push(unquote(t));
                } else {
                    open = Some(t.to_string());
                    continue;
                }
            }
        } else if !line.starts_with(' ') {
            strings = None;
        }
        // Notify(app_name, replaces_id, app_icon, summary, body, ...)
        if strings.as_ref().is_some_and(|v| v.len() == 4) {
            let v = strings.take().unwrap();
            emit(Note {
                app: v[0].clone(),
                summary: v[2].clone(),
                body: v[3].clone(),
            });
        }
    }
}

fn monitor(store: &Arc<Mutex<VecDeque<Note>>>) {
    let Ok(mut child) = Command::new("dbus-monitor")
        .args([
            "--session",
            "interface='org.freedesktop.Notifications',member='Notify'",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    let out = child.stdout.take().unwrap();
    parse_notify(BufReader::new(out).lines().map_while(Result::ok), |n| {
        if let Ok(mut q) = store.lock() {
            q.push_front(n);
            q.truncate(30);
        }
    });
    let _ = child.wait();
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatLine {
    pub name: String,
    pub color: u32,
    pub text: String,
}
#[derive(Default)]
pub struct Chat {
    pub lines: VecDeque<ChatLine>,
    pub status: String,
}
static CHATS: OnceLock<Mutex<HashMap<String, Arc<Mutex<Chat>>>>> = OnceLock::new();

/// Latest chat for a Twitch channel and a connection status. Joins anonymously on first use.
pub fn chat(channel: &str) -> (Vec<ChatLine>, String) {
    let channel = channel.trim().trim_start_matches('#').to_lowercase();
    if channel.is_empty() {
        return (
            Vec::new(),
            "Set a channel name in the widget settings".into(),
        );
    }
    let map = CHATS.get_or_init(Default::default);
    let room = map
        .lock()
        .unwrap()
        .entry(channel.clone())
        .or_insert_with(|| {
            let room = Arc::new(Mutex::new(Chat {
                status: format!("Connecting to #{channel}…"),
                ..Default::default()
            }));
            let r = room.clone();
            thread::spawn(move || {
                loop {
                    if let Err(e) = irc(&channel, &r) {
                        r.lock().unwrap().status = format!("Reconnecting: {e}");
                    }
                    thread::sleep(Duration::from_secs(5));
                }
            });
            room
        })
        .clone();
    let c = room.lock().unwrap();
    (c.lines.iter().cloned().collect(), c.status.clone())
}

/// Parse one tagged Twitch IRC PRIVMSG line.
pub fn parse_privmsg(line: &str) -> Option<ChatLine> {
    let (tags, rest) = match line.strip_prefix('@') {
        Some(l) => l.split_once(' ')?,
        None => ("", line),
    };
    let (prefix, rest) = rest.strip_prefix(':')?.split_once(' ')?;
    let rest = rest.strip_prefix("PRIVMSG ")?;
    let (_, text) = rest.split_once(" :")?;
    let tag = |k: &str| {
        tags.split(';')
            .find_map(|t| t.strip_prefix(k)?.strip_prefix('='))
            .filter(|v| !v.is_empty())
    };
    let name = tag("display-name")
        .map(String::from)
        .unwrap_or_else(|| prefix.split('!').next().unwrap_or("").into());
    let color = tag("color")
        .and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok())
        .unwrap_or(0x9147ff);
    let text = text
        .trim_start_matches("\u{1}ACTION ")
        .trim_end_matches('\u{1}')
        .to_string();
    Some(ChatLine { name, color, text })
}

fn irc(channel: &str, room: &Arc<Mutex<Chat>>) -> std::io::Result<()> {
    let mut s = TcpStream::connect("irc.chat.twitch.tv:6667")?;
    s.set_read_timeout(Some(Duration::from_secs(360)))?;
    let nick = format!("justinfan{}", 10000 + std::process::id() % 80000);
    write!(
        s,
        "CAP REQ :twitch.tv/tags\r\nPASS SCHMOOPIIE\r\nNICK {nick}\r\nJOIN #{channel}\r\n"
    )?;
    let reader = BufReader::new(s.try_clone()?);
    for line in reader.lines() {
        let line = line?;
        if let Some(p) = line.strip_prefix("PING") {
            write!(s, "PONG{p}\r\n")?;
        } else if line.contains(" JOIN #") || line.contains(" 366 ") {
            room.lock().unwrap().status = format!("#{channel}");
        } else if let Some(msg) = parse_privmsg(&line) {
            let mut r = room.lock().unwrap();
            r.status = format!("#{channel}");
            r.lines.push_back(msg);
            while r.lines.len() > 60 {
                r.lines.pop_front();
            }
        }
    }
    Err(std::io::Error::other("connection closed"))
}

fn data_dirs() -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let mut v = vec![
        home.join(".local/share"),
        home.join(".local/share/flatpak/exports/share"),
        "/var/lib/flatpak/exports/share".into(),
    ];
    let sys = std::env::var("XDG_DATA_DIRS").unwrap_or("/usr/local/share:/usr/share".into());
    v.extend(sys.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    v.dedup();
    v
}

struct DesktopPlayer {
    id: String,
    name: String,
    wm_class: String,
    music_player: bool,
}

/// Decide from a `.desktop` entry's fields whether the application is a
/// dedicated music/audio player (excluding browsers, video players, DAWs,
/// mixers, recorders, and chat apps).
fn desktop_is_music_player(categories: &str, generic_name: &str, mime_types: &str) -> bool {
    let cats: Vec<&str> = categories
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let has = |c: &str| cats.iter().any(|x| x.eq_ignore_ascii_case(c));
    if has("WebBrowser")
        || has("Video")
        || has("TV")
        || has("Recorder")
        || has("Sequencer")
        || has("Midi")
        || has("Mixer")
        || has("AudioVideoEditing")
        || has("InstantMessaging")
        || has("Chat")
        || has("VideoConference")
        || has("Game")
    {
        return false;
    }
    let has_video_mime = mime_types
        .split(';')
        .any(|m| m.trim().to_ascii_lowercase().starts_with("video/"));
    if has_video_mime && !has("Music") {
        return false;
    }
    let generic = generic_name.to_ascii_lowercase();
    let gen_music = generic.contains("music player") || generic.contains("audio player");
    (has("Audio") && has("Player")) || has("Music") || gen_music
}

fn desktop_players() -> &'static [DesktopPlayer] {
    static CATALOG: OnceLock<Vec<DesktopPlayer>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut seen = std::collections::HashSet::new();
        let mut list = Vec::new();
        for dir in data_dirs() {
            let Ok(entries) = fs::read_dir(dir.join("applications")) else {
                continue;
            };
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().is_none_or(|x| x != "desktop") {
                    continue;
                }
                let id = p.file_stem().unwrap().to_string_lossy().to_ascii_lowercase();
                if !seen.insert(id.clone()) {
                    continue;
                }
                let text = fs::read_to_string(&p).unwrap_or_default();
                let mut name = String::new();
                let mut generic_name = String::new();
                let mut categories = String::new();
                let mut mime_types = String::new();
                let mut wm_class = String::new();
                let mut hidden = false;
                let mut in_entry = false;
                for l in text.lines() {
                    if l.starts_with('[') {
                        in_entry = l.trim() == "[Desktop Entry]";
                        continue;
                    }
                    if !in_entry {
                        continue;
                    }
                    match l.split_once('=') {
                        Some(("Name", v)) if name.is_empty() => name = v.trim().to_ascii_lowercase(),
                        Some(("GenericName", v)) if generic_name.is_empty() => {
                            generic_name = v.trim().to_string();
                        }
                        Some(("Categories", v)) if categories.is_empty() => {
                            categories = v.trim().to_string();
                        }
                        Some(("MimeType", v)) if mime_types.is_empty() => {
                            mime_types = v.trim().to_string();
                        }
                        Some(("StartupWMClass", v)) if wm_class.is_empty() => {
                            wm_class = v.trim().to_ascii_lowercase();
                        }
                        Some(("Hidden", "true")) => hidden = true,
                        _ => (),
                    }
                }
                if hidden {
                    continue;
                }
                let music_player = desktop_is_music_player(&categories, &generic_name, &mime_types);
                list.push(DesktopPlayer {
                    id,
                    name,
                    wm_class,
                    music_player,
                });
            }
        }
        list
    })
}

/// Look up whether an MPRIS player's installed `.desktop` file classifies it as
/// a dedicated music player. Returns `None` when no `.desktop` entry matches.
pub(crate) fn desktop_music_player(
    desktop_entry: &str,
    identity: &str,
    bus_base: &str,
) -> Option<bool> {
    let list = desktop_players();
    if !desktop_entry.is_empty()
        && let Some(hit) = list.iter().find(|d| {
            d.id == desktop_entry
                || d.wm_class == desktop_entry
                || d.id.rsplit('.').next() == Some(desktop_entry)
        })
    {
        return Some(hit.music_player);
    }
    if !identity.is_empty()
        && let Some(hit) = list
            .iter()
            .find(|d| d.name == identity || d.id == identity || d.wm_class == identity)
    {
        return Some(hit.music_player);
    }
    if !bus_base.is_empty()
        && bus_base != "chromium"
        && bus_base != "chrome"
        && let Some(hit) = list.iter().find(|d| {
            d.id == bus_base
                || d.wm_class == bus_base
                || d.id.rsplit('.').next() == Some(bus_base)
        })
    {
        return Some(hit.music_player);
    }
    None
}

/// Installed launchable desktop applications, sorted by name.
pub fn apps() -> &'static [crate::widgets::App] {
    static APPS: OnceLock<Vec<crate::widgets::App>> = OnceLock::new();
    APPS.get_or_init(|| {
        let mut seen = HashMap::new();
        for dir in data_dirs() {
            let Ok(entries) = fs::read_dir(dir.join("applications")) else {
                continue;
            };
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().is_none_or(|x| x != "desktop") {
                    continue;
                }
                let id = p.file_stem().unwrap().to_string_lossy().to_string();
                if seen.contains_key(&id) {
                    continue;
                }
                let text = fs::read_to_string(&p).unwrap_or_default();
                let mut name = None;
                let mut icon = None;
                let mut hidden = false;
                let mut app = false;
                for l in text.lines() {
                    if l.starts_with('[') && l != "[Desktop Entry]" {
                        break;
                    }
                    match l.split_once('=') {
                        Some(("Name", v)) => name = name.or(Some(v.to_string())),
                        Some(("Icon", v)) => icon = Some(v.to_string()),
                        Some(("NoDisplay" | "Hidden", "true")) => hidden = true,
                        Some(("Type", "Application")) => app = true,
                        _ => (),
                    }
                }
                if let (Some(name), true, false) = (name, app, hidden) {
                    seen.insert(id.clone(), crate::widgets::App { id, name, icon });
                }
            }
        }
        let mut v: Vec<_> = seen.into_values().collect();
        v.sort_by_key(|a| a.name.to_lowercase());
        v
    })
}

/// Resolve a freedesktop icon name to an image file.
pub fn icon(name: &str) -> Option<PathBuf> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<PathBuf>>>> = OnceLock::new();
    if name.is_empty() {
        return None;
    }
    let cache = CACHE.get_or_init(Default::default);
    if let Some(v) = cache.lock().unwrap().get(name) {
        return v.clone();
    }
    let found = if Path::new(name).is_absolute() {
        Some(PathBuf::from(name)).filter(|p| p.exists())
    } else {
        let subs = [
            "256x256/apps",
            "128x128/apps",
            "96x96/apps",
            "64x64/apps",
            "apps/64",
            "apps/48",
            "48x48/apps",
            "scalable/apps",
        ];
        let themes = ["hicolor", "breeze", "breeze-dark", "Papirus", "Adwaita"];
        let mut hit = None;
        'outer: for d in data_dirs() {
            for t in themes {
                for s in subs {
                    for ext in ["png", "svg"] {
                        let p = d
                            .join("icons")
                            .join(t)
                            .join(s)
                            .join(format!("{name}.{ext}"));
                        if p.exists() {
                            hit = Some(p);
                            break 'outer;
                        }
                    }
                }
            }
        }
        hit.or_else(|| {
            ["png", "svg", "xpm"]
                .iter()
                .map(|e| PathBuf::from(format!("/usr/share/pixmaps/{name}.{e}")))
                .find(|p| p.exists())
        })
    };
    cache.lock().unwrap().insert(name.into(), found.clone());
    found
}

/// Cached copy of a remote image. Starts a background download on first request.
pub fn remote_image(url: &str) -> Option<PathBuf> {
    static PENDING: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    let dir = crate::live::cache_dir().join("thumbs");
    let path = dir.join(format!("{:016x}", h.finish()));
    if path.exists() {
        return Some(path);
    }
    if PENDING
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .insert(url.to_string())
    {
        let url = url.to_string();
        thread::spawn(move || {
            let _ = fs::create_dir_all(&dir);
            let tmp = path.with_extension("part");
            crate::live::output(
                "curl",
                &["-sfL", "-m", "8", "-o", tmp.to_str().unwrap_or(""), &url],
            );
            let _ = fs::rename(&tmp, &path);
        });
    }
    None
}

/// YouTube video id from a watch, share, shorts or embed URL.
pub fn youtube_id(url: &str) -> Option<String> {
    let u = url.trim();
    let id = if let Some((_, q)) = u.split_once("v=") {
        q
    } else {
        ["youtu.be/", "/shorts/", "/embed/", "/live/"]
            .iter()
            .find_map(|p| u.split_once(p).map(|(_, r)| r))?
    };
    let id: String = id
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    (id.len() == 11).then_some(id)
}

pub fn launch(id: &str) {
    crate::live::spawn("gtk-launch", &[id]);
}

pub fn open_url(url: &str) {
    let url = if url.contains("://") {
        url.to_string()
    } else {
        format!("https://{url}")
    };
    crate::live::spawn("xdg-open", &[&url]);
}

type GalleryCache = HashMap<String, (Option<std::time::SystemTime>, Vec<PathBuf>)>;

/// Image files in a gallery folder, sorted by name, cached per folder mtime.
pub fn gallery(dir: &str) -> Vec<PathBuf> {
    static CACHE: OnceLock<Mutex<GalleryCache>> = OnceLock::new();
    let stamp = fs::metadata(dir).and_then(|m| m.modified()).ok();
    let cache = CACHE.get_or_init(Default::default);
    if let Some((cached_stamp, files)) = cache.lock().unwrap().get(dir)
        && *cached_stamp == stamp
    {
        return files.clone();
    }
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                        ["png", "jpg", "jpeg", "gif", "webp", "bmp"]
                            .contains(&e.to_lowercase().as_str())
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    cache
        .lock()
        .unwrap()
        .insert(dir.to_string(), (stamp, v.clone()));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn twitch() {
        let l = "@badge-info=;color=#FF4500;display-name=Polaris;emotes= :polaris!polaris@polaris.tmi.twitch.tv PRIVMSG #chan :hello there";
        assert_eq!(
            parse_privmsg(l),
            Some(ChatLine {
                name: "Polaris".into(),
                color: 0xff4500,
                text: "hello there".into()
            })
        );
        assert!(parse_privmsg(":tmi.twitch.tv 001 justinfan :Welcome").is_none());
    }
    #[test]
    fn youtube() {
        for u in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1",
            "https://youtu.be/dQw4w9WgXcQ",
            "youtube.com/shorts/dQw4w9WgXcQ",
        ] {
            assert_eq!(youtube_id(u).as_deref(), Some("dQw4w9WgXcQ"));
        }
        assert_eq!(youtube_id("https://example.com"), None);
    }
    #[test]
    fn notify() {
        let text = "method call time=1 sender=:1.5 -> destination=:1.9 serial=7 path=/org/freedesktop/Notifications; interface=org.freedesktop.Notifications; member=Notify\n   string \"Steam\"\n   uint32 0\n   string \"steam\"\n   string \"Friend online\"\n   string \"Line one\nline two\"\n   array [\n   ]\nmethod call time=2 sender=:1.5 -> destination=:1.9 serial=8 path=/x; interface=org.freedesktop.Notifications; member=GetServerInformation\n";
        let mut got = Vec::new();
        parse_notify(text.lines().map(String::from), |n| got.push(n));
        assert_eq!(
            got,
            vec![Note {
                app: "Steam".into(),
                summary: "Friend online".into(),
                body: "Line one line two".into()
            }]
        );
    }
    #[test]
    fn desktop_music_classification() {
        // Dedicated music players pass.
        assert!(desktop_is_music_player(
            "AudioVideo;Audio;Player;",
            "Music Player",
            "audio/flac;audio/mpeg;"
        ));
        assert!(desktop_is_music_player(
            "AudioVideo;Audio;Player;",
            "",
            "audio/flac;audio/mpeg;"
        ));
        assert!(desktop_is_music_player(
            "AudioVideo;Audio;Player;Music;",
            "Music player",
            ""
        ));
        assert!(desktop_is_music_player(
            "Audio;Music;Player;AudioVideo;",
            "",
            ""
        ));

        // Browsers, video players, DAWs, mixers, recorders, and taggers are excluded.
        assert!(!desktop_is_music_player(
            "Network;WebBrowser;",
            "Web Browser",
            ""
        ));
        assert!(!desktop_is_music_player(
            "AudioVideo;Audio;Video;Player;TV;",
            "Multimedia player",
            "audio/mpeg;video/mp4;"
        ));
        assert!(!desktop_is_music_player(
            "Qt;KDE;AudioVideo;Player;Video;TV;",
            "Media Player",
            "audio/mpeg;video/mp4;"
        ));
        assert!(!desktop_is_music_player(
            "AudioVideo;Player;Recorder;",
            "Media player",
            "audio/mpeg;video/mp4;"
        ));
        assert!(!desktop_is_music_player(
            "AudioVideo;Music;Audio;Sequencer;Midi;Mixer;Player;Recorder;",
            "Digital Audio Workstation",
            ""
        ));
        assert!(!desktop_is_music_player(
            "AudioVideo;Audio;Music;Sequencer;",
            "Digital Audio Workstation",
            ""
        ));
        assert!(!desktop_is_music_player(
            "AudioVideo;Audio;Mixer;",
            "",
            ""
        ));
        assert!(!desktop_is_music_player(
            "AudioVideo;Audio;AudioVideoEditing;",
            "",
            "audio/mpeg;video/mp4;"
        ));
    }
}
