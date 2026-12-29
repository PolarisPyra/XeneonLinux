//! Home Assistant REST & WebSocket API client, metadata loader, background poller,
//! and optimistic action store.
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const POLL_INTERVAL: Duration = Duration::from_millis(2500);
const METADATA_REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const HOLD_DURATION: Duration = Duration::from_millis(1500);
const DISCOVER_TCP_TIMEOUT: Duration = Duration::from_millis(650);
const WS_TIMEOUT: Duration = Duration::from_secs(6);
/// Home Assistant's default active state accent when neither the entity, dashboard
/// card, nor active theme specifies a color.
pub const DEFAULT_ACTIVE_COLOR: u32 = 0xffc107;

/// A Home Assistant instance found via Tailscale or local mDNS discovery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredHa {
    pub name: String,
    pub url: String,
    pub source: &'static str,
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HaConfig {
    pub url: String,
    pub token: String,
}

impl HaConfig {
    pub fn is_configured(&self) -> bool {
        !self.url.trim().is_empty() && !self.token.trim().is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HaStatus {
    Unconfigured,
    Connecting,
    Connected(usize),
    Error(String),
}

/// Action resolved dynamically from Home Assistant's `/api/services` and Lovelace
/// dashboard card `tap_action` config.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum HaAction {
    #[default]
    None,
    Toggle {
        domain: String,
        service: String,
    },
    Run {
        domain: String,
        service: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HaEntity {
    pub entity_id: String,
    pub domain: String,
    /// Entity `friendly_name` from `/api/states`.
    pub name: String,
    /// Optional display name configured on the user's Home Assistant dashboard card.
    pub card_name: Option<String>,
    pub state: String,
    pub unit: String,
    /// Custom Home Assistant `attributes.icon` (e.g. `mdi:air-conditioner`), when set.
    pub icon: String,
    /// Home Assistant `attributes.device_class`, when set.
    pub device_class: String,
    /// Light brightness percentage (0..=100), when reported.
    pub brightness: Option<u8>,
    /// Fan / cover percentage (0..=100), when reported.
    pub percentage: Option<u8>,
    /// Live RGB color from `attributes.rgb_color`, when reported.
    pub rgb_color: Option<u32>,
    /// Whether this entity exposes a momentary execution mode (e.g. HA scripts).
    pub is_momentary: bool,
    /// Entity registry platform (e.g. `zha`, `dreo`, `esphome`).
    pub platform: String,
    /// Entity registry translation key.
    pub translation_key: String,
    /// Resolved MDI icon name (without `mdi:` prefix) from live HA metadata.
    pub resolved_mdi: Option<String>,
    /// Resolved localized state string from HA `frontend/get_translations`.
    pub resolved_state: String,
    /// Resolved accent color from entity `rgb_color`, Lovelace card `color`, or HA theme.
    pub resolved_color: Option<u32>,
    /// Whether the tile's icon badge should show its accent color even when stateless
    /// (e.g. a dashboard button card configured with an explicit color).
    pub stateless_colored: bool,
    /// Resolved primary tap action from `/api/services` and Lovelace `tap_action`.
    pub action: HaAction,
    /// Precomputed lowercase `name + card_name + entity_id` for zero-allocation search.
    pub search_key: String,
}

impl HaEntity {
    /// Display name for dashboard tiles: honors the user's HA Lovelace card name
    /// when present, otherwise `friendly_name`.
    pub fn tile_name(&self) -> &str {
        self.card_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.name)
    }

    /// Whether the entity is currently in an active state.
    pub fn is_on(&self) -> bool {
        matches!(
            self.state.as_str(),
            "on" | "playing" | "open" | "opening" | "unlocked" | "heating" | "cooling" | "home"
        )
    }

    /// Whether the icon badge should be rendered in its accent color.
    pub fn is_colored(&self, custom_tile_color: u32) -> bool {
        self.is_on()
            || (self.is_stateless() && (self.stateless_colored || custom_tile_color != 0))
    }

    /// True when the entity does not have a binary on/off state (e.g. timestamp buttons/scenes).
    pub fn is_stateless(&self) -> bool {
        matches!(self.action, HaAction::Run { .. })
            && !matches!(
                self.state.as_str(),
                "on" | "off" | "open" | "closed" | "locked" | "unlocked" | "playing" | "paused"
            )
    }

    pub fn is_toggleable(&self) -> bool {
        matches!(self.action, HaAction::Toggle { .. })
    }

    pub fn is_activatable(&self) -> bool {
        matches!(self.action, HaAction::Run { .. })
    }

    pub fn is_interactive(&self) -> bool {
        !matches!(self.action, HaAction::None)
    }

    pub fn display_state(&self) -> String {
        if !self.resolved_state.is_empty() {
            return self.resolved_state.clone();
        }
        format_state_fallback(
            &self.state,
            &self.unit,
            self.brightness,
            self.percentage,
            None,
        )
    }

    /// Accent color from Home Assistant data (entity `rgb_color`, Lovelace card `color`,
    /// or HA theme), falling back to Home Assistant's default active accent.
    pub fn accent_color(&self) -> u32 {
        self.resolved_color.unwrap_or(DEFAULT_ACTIVE_COLOR)
    }

    /// Resolved MDI icon name (without `mdi:` prefix) from Home Assistant.
    pub fn mdi_icon_name(&self) -> Option<&str> {
        if let Some(name) = self.resolved_mdi.as_deref()
            && !name.is_empty()
        {
            return Some(name);
        }
        strip_mdi_prefix(&self.icon)
    }
}

fn strip_mdi_prefix(raw: &str) -> Option<&str> {
    raw.trim()
        .strip_prefix("mdi:")
        .filter(|name| !name.is_empty())
}

fn format_relative_timestamp(raw: &str) -> Option<String> {
    let dt = chrono::DateTime::parse_from_rfc3339(raw).ok()?;
    let secs = (chrono::Utc::now() - dt.with_timezone(&chrono::Utc))
        .num_seconds()
        .max(0);
    let label = if secs < 45 {
        "Just now".into()
    } else if secs < 90 {
        "1 minute ago".into()
    } else if secs < 3600 {
        format!("{} minutes ago", secs / 60)
    } else if secs < 5400 {
        "1 hour ago".into()
    } else if secs < 86_400 {
        format!("{} hours ago", secs / 3600)
    } else if secs < 129_600 {
        "1 day ago".into()
    } else if secs < 7 * 86_400 {
        format!("{} days ago", secs / 86_400)
    } else if secs < 14 * 86_400 {
        "1 week ago".into()
    } else if secs < 30 * 86_400 {
        format!("{} weeks ago", secs / (7 * 86_400))
    } else if secs < 45 * 86_400 {
        "1 month ago".into()
    } else if secs < 365 * 86_400 {
        format!("{} months ago", secs / (30 * 86_400))
    } else if secs < 548 * 86_400 {
        "1 year ago".into()
    } else {
        format!("{} years ago", secs / (365 * 86_400))
    };
    Some(label)
}

fn format_state_fallback(
    state: &str,
    unit: &str,
    brightness: Option<u8>,
    percentage: Option<u8>,
    translated: Option<&str>,
) -> String {
    if let Some(rel) = format_relative_timestamp(state) {
        return rel;
    }
    if state == "on"
        && let Some(pct) = brightness
    {
        return format!("{pct}%");
    }
    if state == "on"
        && let Some(pct) = percentage
    {
        return format!("{pct}%");
    }
    if !unit.is_empty() && !matches!(state, "unknown" | "unavailable") {
        return format!("{state} {unit}");
    }
    if let Some(tr) = translated
        && !tr.is_empty()
    {
        return tr.to_string();
    }
    let cleaned = state.replace('_', " ");
    let mut chars = cleaned.chars();
    match chars.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
        None => "—".into(),
    }
}

/// Home Assistant `frontend/get_icons` rule for a domain / device_class / entity.
#[derive(Clone, Debug, Default)]
struct IconRule {
    default: Option<String>,
    state: HashMap<String, String>,
    /// Sorted ascending by numeric threshold (e.g. battery 0, 10, ..., 100).
    range: Vec<(f64, String)>,
}

impl IconRule {
    fn from_json(v: &serde_json::Value) -> Option<Self> {
        let obj = v.as_object()?;
        let default = obj
            .get("default")
            .and_then(|s| s.as_str())
            .and_then(strip_mdi_prefix)
            .map(str::to_string);
        let mut state = HashMap::new();
        if let Some(st) = obj.get("state").and_then(|s| s.as_object()) {
            for (k, val) in st {
                if let Some(name) = val.as_str().and_then(strip_mdi_prefix) {
                    state.insert(k.clone(), name.to_string());
                }
            }
        }
        let mut range = Vec::new();
        if let Some(rg) = obj.get("range").and_then(|r| r.as_object()) {
            for (k, val) in rg {
                if let Ok(num) = k.parse::<f64>()
                    && let Some(name) = val.as_str().and_then(strip_mdi_prefix)
                {
                    range.push((num, name.to_string()));
                }
            }
            range.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        if default.is_none() && state.is_empty() && range.is_empty() {
            return None;
        }
        Some(Self {
            default,
            state,
            range,
        })
    }

    fn resolve(&self, state: &str) -> Option<&str> {
        if let Some(s) = self.state.get(state) {
            return Some(s.as_str());
        }
        if !self.range.is_empty()
            && let Ok(val) = state.parse::<f64>()
            && let Some((_, icon)) = self.range.iter().rfind(|(thresh, _)| val >= *thresh)
        {
            return Some(icon.as_str());
        }
        self.default.as_deref()
    }
}

#[derive(Clone, Debug, Default)]
struct RegistryMeta {
    platform: String,
    translation_key: String,
    icon: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct CardMeta {
    name: Option<String>,
    icon: Option<String>,
    color: Option<u32>,
    tap_action: Option<CardTapAction>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum CardTapAction {
    Toggle,
    PerformAction { domain: String, service: String },
}

/// Live Home Assistant server metadata fetched via `/api/services` and `/api/websocket`.
#[derive(Clone, Debug, Default)]
struct HaMetadata {
    /// `/api/services`: domain -> set of registered service names.
    services: HashMap<String, HashSet<String>>,
    /// `frontend/get_icons(entity_component)`: domain -> device_class_or_underscore -> rule.
    component_icons: HashMap<String, HashMap<String, IconRule>>,
    /// `frontend/get_icons(entity)`: platform -> domain -> translation_key -> rule.
    entity_icons: HashMap<String, HashMap<String, HashMap<String, IconRule>>>,
    /// `frontend/get_translations` (`entity_component` + `entity`).
    translations: HashMap<String, String>,
    /// `config/entity_registry/list_for_display`: entity_id -> registry metadata.
    registry: HashMap<String, RegistryMeta>,
    /// `lovelace/dashboards/list` + `lovelace/config`: entity_id -> dashboard tile card metadata.
    cards: HashMap<String, CardMeta>,
    /// `frontend/get_themes`: domain -> theme state color, plus overall theme accent.
    theme_domain_colors: HashMap<String, u32>,
    theme_accent: Option<u32>,
}

impl HaMetadata {
    fn resolve_icon(&self, ent: &HaEntity) -> Option<String> {
        if let Some(card) = self.cards.get(&ent.entity_id)
            && let Some(icon) = card.icon.as_deref()
        {
            return Some(icon.to_string());
        }
        if let Some(icon) = strip_mdi_prefix(&ent.icon) {
            return Some(icon.to_string());
        }
        if let Some(reg) = self.registry.get(&ent.entity_id)
            && let Some(icon) = reg.icon.as_deref()
        {
            return Some(icon.to_string());
        }
        if !ent.platform.is_empty()
            && !ent.translation_key.is_empty()
            && let Some(icon) = self
                .entity_icons
                .get(&ent.platform)
                .and_then(|d| d.get(&ent.domain))
                .and_then(|t| t.get(&ent.translation_key))
                .and_then(|rule| rule.resolve(&ent.state))
        {
            return Some(icon.to_string());
        }
        if let Some(dom_map) = self.component_icons.get(&ent.domain) {
            if !ent.device_class.is_empty()
                && let Some(icon) = dom_map
                    .get(&ent.device_class)
                    .and_then(|rule| rule.resolve(&ent.state))
            {
                return Some(icon.to_string());
            }
            if let Some(icon) = dom_map.get("_").and_then(|rule| rule.resolve(&ent.state)) {
                return Some(icon.to_string());
            }
        }
        None
    }

    fn resolve_translation(&self, ent: &HaEntity) -> Option<&str> {
        if !ent.platform.is_empty() && !ent.translation_key.is_empty() {
            let key = format!(
                "component.{}.entity.{}.{}.state.{}",
                ent.platform, ent.domain, ent.translation_key, ent.state
            );
            if let Some(v) = self.translations.get(&key) {
                return Some(v.as_str());
            }
        }
        if !ent.device_class.is_empty() {
            let key = format!(
                "component.{}.entity_component.{}.state.{}",
                ent.domain, ent.device_class, ent.state
            );
            if let Some(v) = self.translations.get(&key) {
                return Some(v.as_str());
            }
        }
        let key = format!(
            "component.{}.entity_component._.state.{}",
            ent.domain, ent.state
        );
        self.translations.get(&key).map(String::as_str)
    }

    fn resolve_action(&self, ent: &HaEntity) -> HaAction {
        if let Some(card) = self.cards.get(&ent.entity_id)
            && let Some(tap) = &card.tap_action
        {
            match tap {
                CardTapAction::PerformAction { domain, service } => {
                    return HaAction::Run {
                        domain: domain.clone(),
                        service: service.clone(),
                    };
                }
                CardTapAction::Toggle => {
                    if let Some(svcs) = self.services.get(&ent.domain)
                        && svcs.contains("toggle")
                    {
                        return HaAction::Toggle {
                            domain: ent.domain.clone(),
                            service: "toggle".into(),
                        };
                    }
                    return HaAction::Toggle {
                        domain: "homeassistant".into(),
                        service: "toggle".into(),
                    };
                }
            }
        }

        let Some(svcs) = self.services.get(&ent.domain) else {
            return HaAction::None;
        };
        if svcs.contains("press") {
            return HaAction::Run {
                domain: ent.domain.clone(),
                service: "press".into(),
            };
        }
        if svcs.contains("lock") && svcs.contains("unlock") {
            let service = if ent.state == "locked" {
                "unlock"
            } else {
                "lock"
            };
            return HaAction::Toggle {
                domain: ent.domain.clone(),
                service: service.into(),
            };
        }
        if svcs.contains("open_cover") && svcs.contains("close_cover") {
            let service = if matches!(ent.state.as_str(), "open" | "opening") {
                "close_cover"
            } else {
                "open_cover"
            };
            return HaAction::Toggle {
                domain: ent.domain.clone(),
                service: service.into(),
            };
        }
        if svcs.contains("media_play_pause") {
            return HaAction::Toggle {
                domain: ent.domain.clone(),
                service: "media_play_pause".into(),
            };
        }
        if svcs.contains("trigger") && svcs.contains("turn_on") {
            return HaAction::Run {
                domain: ent.domain.clone(),
                service: "trigger".into(),
            };
        }
        if svcs.contains("turn_on") && !svcs.contains("turn_off") {
            return HaAction::Run {
                domain: ent.domain.clone(),
                service: "turn_on".into(),
            };
        }
        if ent.is_momentary && svcs.contains("turn_on") {
            return HaAction::Run {
                domain: ent.domain.clone(),
                service: "turn_on".into(),
            };
        }
        if svcs.contains("toggle") {
            return HaAction::Toggle {
                domain: ent.domain.clone(),
                service: "toggle".into(),
            };
        }
        if svcs.contains("turn_on") && svcs.contains("turn_off") {
            let service = if ent.is_on() { "turn_off" } else { "turn_on" };
            return HaAction::Toggle {
                domain: ent.domain.clone(),
                service: service.into(),
            };
        }
        if svcs.contains("start") && svcs.contains("stop") {
            let service = if ent.is_on() { "stop" } else { "start" };
            return HaAction::Toggle {
                domain: ent.domain.clone(),
                service: service.into(),
            };
        }
        HaAction::None
    }

    fn resolve_color(&self, ent: &HaEntity) -> (Option<u32>, bool) {
        if let Some(rgb) = ent.rgb_color {
            return (Some(rgb), false);
        }
        if let Some(card) = self.cards.get(&ent.entity_id)
            && let Some(c) = card.color
        {
            return (Some(c), true);
        }
        if let Some(&c) = self.theme_domain_colors.get(&ent.domain) {
            return (Some(c), false);
        }
        if let Some(c) = self.theme_accent {
            return (Some(c), false);
        }
        (None, false)
    }

    fn enrich(&self, ent: &mut HaEntity) {
        if let Some(reg) = self.registry.get(&ent.entity_id) {
            ent.platform = reg.platform.clone();
            ent.translation_key = reg.translation_key.clone();
        }
        ent.card_name = self
            .cards
            .get(&ent.entity_id)
            .and_then(|c| c.name.clone());
        ent.resolved_mdi = self.resolve_icon(ent);
        let translated = self.resolve_translation(ent);
        ent.resolved_state = format_state_fallback(
            &ent.state,
            &ent.unit,
            ent.brightness,
            ent.percentage,
            translated,
        );
        let (color, stateless_colored) = self.resolve_color(ent);
        ent.resolved_color = color;
        ent.stateless_colored = stateless_colored;
        ent.action = self.resolve_action(ent);
        let mut key = format!("{} {}", ent.name, ent.entity_id);
        if let Some(cn) = &ent.card_name {
            key.push(' ');
            key.push_str(cn);
        }
        ent.search_key = key.to_lowercase();
    }
}

/// Parse a Home Assistant Lovelace / CSS color string (`#rrggbb`, `rgb(r,g,b)`,
/// `r, g, b`, or HA's standard named palette tokens).
fn parse_ha_color(raw: &str) -> Option<u32> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() || matches!(s.as_str(), "state" | "none" | "disabled" | "primary" | "accent") {
        return None;
    }
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 {
            return u32::from_str_radix(hex, 16).ok();
        }
        if hex.len() == 3 {
            let b = hex.as_bytes();
            let expanded = format!(
                "{0}{0}{1}{1}{2}{2}",
                b[0] as char, b[1] as char, b[2] as char
            );
            return u32::from_str_radix(&expanded, 16).ok();
        }
    }
    let rgb_inner = s
        .strip_prefix("rgb(")
        .and_then(|v| v.strip_suffix(')'))
        .or_else(|| s.strip_prefix("rgba(").and_then(|v| v.strip_suffix(')')))
        .unwrap_or(&s);
    let nums: Vec<u8> = rgb_inner
        .split(',')
        .take(3)
        .filter_map(|p| p.trim().parse::<u8>().ok())
        .collect();
    if nums.len() == 3 {
        return Some(((nums[0] as u32) << 16) | ((nums[1] as u32) << 8) | (nums[2] as u32));
    }
    // Home Assistant frontend's Material color token palette (ha-style.ts).
    Some(match s.as_str() {
        "red" => 0xf44336,
        "pink" => 0xe91e63,
        "purple" => 0x926bc7,
        "deep-purple" => 0x6e41ab,
        "indigo" => 0x3f51b5,
        "blue" => 0x2196f3,
        "light-blue" => 0x03a9f4,
        "cyan" => 0x00bcd4,
        "teal" => 0x009688,
        "green" => 0x4caf50,
        "light-green" => 0x8bc34a,
        "lime" => 0xcddc39,
        "yellow" => 0xffeb3b,
        "amber" => 0xffc107,
        "orange" => 0xff9800,
        "deep-orange" => 0xff6f22,
        "brown" => 0x795548,
        "light-grey" => 0xbdbdbd,
        "grey" => 0x9e9e9e,
        "dark-grey" => 0x606060,
        "blue-grey" => 0x607d8b,
        "black" => 0x000000,
        "white" => 0xffffff,
        _ => return None,
    })
}

#[derive(Default)]
struct MdiCache {
    base_url: String,
    parts: Option<Vec<(String, String)>>,
    chunk_paths: HashMap<String, String>,
    fetched_chunks: HashSet<String>,
    svgs: HashMap<String, Option<Arc<[u8]>>>,
    pending: HashSet<String>,
}

static MDI_CACHE: OnceLock<Mutex<MdiCache>> = OnceLock::new();
static MDI_TX: OnceLock<Sender<String>> = OnceLock::new();

fn mdi_cache() -> &'static Mutex<MdiCache> {
    MDI_CACHE.get_or_init(|| Mutex::new(MdiCache::default()))
}

fn ensure_mdi_worker() -> &'static Sender<String> {
    MDI_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<String>();
        thread::spawn(move || mdi_worker(rx));
        tx
    })
}

fn reset_mdi_cache_for(base_url: &str) {
    if let Ok(mut c) = mdi_cache().lock()
        && c.base_url != base_url
    {
        c.base_url = base_url.to_string();
        c.parts = None;
        c.chunk_paths.clear();
        c.fetched_chunks.clear();
        c.svgs.clear();
        c.pending.clear();
    }
}

fn build_mdi_svg(path_d: &str) -> Option<Arc<[u8]>> {
    let trimmed = path_d.trim();
    if trimmed.is_empty() || trimmed.contains(['"', '<', '>']) {
        return None;
    }
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><path fill=\"currentColor\" d=\"{trimmed}\"/></svg>"
    );
    Some(Arc::from(svg.into_bytes().into_boxed_slice()))
}

/// Look up a cached MDI icon SVG by name (without `mdi:` prefix). On cache miss,
/// queues a non-blocking background fetch from the configured Home Assistant
/// server and returns `None` until ready (at which point `version()` bumps).
pub fn mdi_svg(name: &str) -> Option<Arc<[u8]>> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let configured = store()
        .lock()
        .map(|s| s.cfg.is_configured())
        .unwrap_or(false);
    let mut cache = mdi_cache().lock().ok()?;
    if let Some(entry) = cache.svgs.get(name) {
        return entry.clone();
    }
    if let Some(path_d) = cache.chunk_paths.get(name).cloned() {
        let built = build_mdi_svg(&path_d);
        cache.svgs.insert(name.to_string(), built.clone());
        return built;
    }
    if configured && !cache.pending.contains(name) {
        cache.pending.insert(name.to_string());
        drop(cache);
        let _ = ensure_mdi_worker().send(name.to_string());
    }
    None
}

fn find_mdi_part(parts: &[(String, String)], name: &str) -> Option<String> {
    parts
        .iter()
        .rev()
        .find(|(start, _)| name >= start.as_str())
        .map(|(_, file)| file.clone())
}

fn parse_mdi_metadata(raw: &str) -> Option<Vec<(String, String)>> {
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    let parts = v.get("parts")?.as_array()?;
    let mut out = Vec::with_capacity(parts.len());
    for p in parts {
        let file = p.get("file")?.as_str()?.to_string();
        let start = p
            .get("start")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string();
        out.push((start, file));
    }
    (!out.is_empty()).then_some(out)
}

fn mdi_worker(rx: Receiver<String>) {
    while let Ok(name) = rx.recv() {
        let cfg = store().lock().map(|s| s.cfg.clone()).unwrap_or_default();
        if !cfg.is_configured() {
            if let Ok(mut c) = mdi_cache().lock() {
                c.pending.remove(&name);
            }
            continue;
        }
        let base = normalize_url(&cfg.url);
        reset_mdi_cache_for(&base);

        // Already satisfied by an earlier chunk fetch in the same batch?
        if let Ok(mut c) = mdi_cache().lock() {
            if c.svgs.contains_key(&name) {
                c.pending.remove(&name);
                continue;
            }
            if let Some(path_d) = c.chunk_paths.get(&name).cloned() {
                let built = build_mdi_svg(&path_d);
                c.svgs.insert(name.clone(), built);
                c.pending.remove(&name);
                drop(c);
                bump_version();
                continue;
            }
        }

        // Load /static/mdi/iconMetadata.json once per HA server.
        let mut parts = mdi_cache().lock().ok().and_then(|c| c.parts.clone());
        if parts.is_none()
            && let Ok((200, body)) = curl_request(&cfg, "GET", "/static/mdi/iconMetadata.json", None)
            && let Some(parsed) = parse_mdi_metadata(&body)
        {
            if let Ok(mut c) = mdi_cache().lock()
                && c.base_url == base
            {
                c.parts = Some(parsed.clone());
            }
            parts = Some(parsed);
        }

        let Some(parts) = parts else {
            if let Ok(mut c) = mdi_cache().lock() {
                c.pending.remove(&name);
            }
            continue;
        };

        let Some(file_id) = find_mdi_part(&parts, &name) else {
            if let Ok(mut c) = mdi_cache().lock() {
                c.svgs.insert(name.clone(), None);
                c.pending.remove(&name);
            }
            continue;
        };

        let already_fetched = mdi_cache()
            .lock()
            .map(|c| c.fetched_chunks.contains(&file_id))
            .unwrap_or(false);

        let mut chunk_ok = already_fetched;
        if !already_fetched {
            let ep = format!("/static/mdi/{file_id}.json");
            if let Ok((200, body)) = curl_request(&cfg, "GET", &ep, None)
                && let Ok(map) = serde_json::from_str::<HashMap<String, String>>(&body)
            {
                if let Ok(mut c) = mdi_cache().lock()
                    && c.base_url == base
                {
                    c.chunk_paths.extend(map);
                    c.fetched_chunks.insert(file_id);
                }
                chunk_ok = true;
            }
        }

        let mut updated = false;
        if let Ok(mut c) = mdi_cache().lock() {
            if c.base_url == base && chunk_ok {
                let built = c.chunk_paths.get(&name).and_then(|d| build_mdi_svg(d));
                updated = built.is_some();
                c.svgs.insert(name.clone(), built);
            }
            c.pending.remove(&name);
        }
        if updated {
            bump_version();
        }
    }
}

struct Store {
    cfg: HaConfig,
    status: HaStatus,
    metadata: HaMetadata,
    metadata_at: Option<Instant>,
    entities: Arc<Vec<HaEntity>>,
    by_id: HashMap<String, usize>,
    holds: HashMap<String, (Instant, String)>,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            cfg: HaConfig::default(),
            status: HaStatus::Unconfigured,
            metadata: HaMetadata::default(),
            metadata_at: None,
            entities: Arc::new(Vec::new()),
            by_id: HashMap::new(),
            holds: HashMap::new(),
        }
    }
}

static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
static WAKE: OnceLock<Sender<()>> = OnceLock::new();
static VERSION: AtomicU64 = AtomicU64::new(1);

fn store() -> &'static Mutex<Store> {
    STORE.get_or_init(|| Mutex::new(Store::default()))
}

fn bump_version() {
    VERSION.fetch_add(1, Ordering::Relaxed);
}

pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

fn ensure_poller() -> &'static Sender<()> {
    WAKE.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || poller(rx));
        tx
    })
}

pub fn wake() {
    if let Some(tx) = WAKE.get() {
        let _ = tx.send(());
    }
}

/// Update active Home Assistant credentials. Starts and wakes the poller when configured.
pub fn configure(cfg: HaConfig) {
    let mut changed = false;
    let configured = cfg.is_configured();
    if let Ok(mut s) = store().lock()
        && s.cfg != cfg
    {
        let new_base = normalize_url(&cfg.url);
        s.cfg = cfg;
        s.holds.clear();
        s.metadata = HaMetadata::default();
        s.metadata_at = None;
        reset_mdi_cache_for(&new_base);
        if configured {
            s.status = HaStatus::Connecting;
        } else {
            s.status = HaStatus::Unconfigured;
            s.entities = Arc::new(Vec::new());
            s.by_id.clear();
        }
        changed = true;
    }
    if changed {
        bump_version();
        if configured {
            let _ = ensure_poller().send(());
        }
    } else if configured {
        let _ = ensure_poller();
    }
}

pub fn status() -> HaStatus {
    store()
        .lock()
        .map(|s| s.status.clone())
        .unwrap_or(HaStatus::Unconfigured)
}

pub fn entities() -> Arc<Vec<HaEntity>> {
    store()
        .lock()
        .map(|s| Arc::clone(&s.entities))
        .unwrap_or_else(|_| Arc::new(Vec::new()))
}

pub fn entity(entity_id: &str) -> Option<HaEntity> {
    let s = store().lock().ok()?;
    let &idx = s.by_id.get(entity_id)?;
    s.entities.get(idx).cloned()
}

fn apply_fetched(
    cfg_snapshot: &HaConfig,
    new_meta: Option<HaMetadata>,
    result: Result<Vec<HaEntity>, String>,
) {
    let Ok(mut s) = store().lock() else { return };
    if s.cfg != *cfg_snapshot {
        return;
    }
    if let Some(meta) = new_meta {
        s.metadata = meta;
        s.metadata_at = Some(Instant::now());
    }
    let now = Instant::now();
    s.holds.retain(|_, (until, _)| *until > now);
    match result {
        Ok(mut list) => {
            for ent in &mut list {
                if let Some((_, expected)) = s.holds.get(&ent.entity_id) {
                    ent.state = expected.clone();
                }
                s.metadata.enrich(ent);
            }
            list.sort_by(|a, b| {
                b.is_interactive()
                    .cmp(&a.is_interactive())
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                    .then_with(|| a.entity_id.cmp(&b.entity_id))
            });
            let count = list.len();
            let mut by_id = HashMap::with_capacity(count);
            for (i, e) in list.iter().enumerate() {
                by_id.insert(e.entity_id.clone(), i);
            }
            let new_status = HaStatus::Connected(count);
            let changed = *s.entities != list || s.status != new_status;
            s.entities = Arc::new(list);
            s.by_id = by_id;
            s.status = new_status;
            if changed {
                bump_version();
            }
        }
        Err(err) => {
            let new_status = HaStatus::Error(err);
            if s.status != new_status {
                s.status = new_status;
                bump_version();
            }
        }
    }
}

fn needs_metadata_refresh() -> bool {
    store()
        .lock()
        .map(|s| {
            s.metadata_at
                .is_none_or(|t| t.elapsed() >= METADATA_REFRESH_INTERVAL)
        })
        .unwrap_or(true)
}

fn poller(rx: Receiver<()>) {
    loop {
        let cfg = store().lock().map(|s| s.cfg.clone()).unwrap_or_default();
        if cfg.is_configured() {
            let meta = if needs_metadata_refresh() {
                fetch_metadata(&cfg)
            } else {
                None
            };
            let res = fetch_states(&cfg);
            apply_fetched(&cfg, meta, res);
            match rx.recv_timeout(POLL_INTERVAL) {
                Ok(()) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(()) => {}
                Err(_) => break,
            }
        }
    }
}

/// Test a Home Assistant URL + token pair right away, updating the shared cache on success.
pub fn test_connection(cfg: HaConfig) -> Result<usize, String> {
    if !cfg.is_configured() {
        return Err("Enter both the Home Assistant URL and access token".into());
    }
    let meta = fetch_metadata(&cfg);
    let res = fetch_states(&cfg);
    let out = res.as_ref().map(|v| v.len()).map_err(Clone::clone);
    apply_fetched(&cfg, meta, res);
    out
}

/// Trigger a Home Assistant entity (or explicit `domain.service`), applying an
/// optimistic flip immediately for toggleable entities.
pub fn trigger(entity_id: &str, service_override: &str) {
    let entity_id = entity_id.trim().to_string();
    let service_override = service_override.trim().to_string();
    if entity_id.is_empty() && service_override.is_empty() {
        return;
    }

    let (cfg, resolved) = {
        let Ok(mut s) = store().lock() else { return };
        if !s.cfg.is_configured() {
            return;
        }
        let current = s
            .by_id
            .get(&entity_id)
            .and_then(|&idx| s.entities.get(idx).cloned());
        let resolved = resolve_service(&service_override, current.as_ref());

        // Apply optimistic flip when toggling a known toggleable entity.
        if service_override.is_empty()
            && let Some((_, ref svc)) = resolved
            && let Some(&idx) = s.by_id.get(&entity_id)
            && let Some(next_state) = s
                .entities
                .get(idx)
                .and_then(|e| optimistic_next_state(svc, &e.action, &e.state))
        {
            let meta = s.metadata.clone();
            if let Some(ent) = Arc::make_mut(&mut s.entities).get_mut(idx) {
                ent.state = next_state.to_string();
                meta.enrich(ent);
            }
            s.holds.insert(
                entity_id.clone(),
                (Instant::now() + HOLD_DURATION, next_state.to_string()),
            );
            bump_version();
        }
        (s.cfg.clone(), resolved)
    };

    let Some((domain, service)) = resolved else {
        return;
    };

    thread::spawn(move || {
        let _ = call_service(&cfg, &domain, &service, &entity_id);
        thread::sleep(Duration::from_millis(150));
        wake();
    });
}

fn optimistic_next_state(service: &str, action: &HaAction, current: &str) -> Option<&'static str> {
    if !matches!(action, HaAction::Toggle { .. }) {
        return None;
    }
    match service {
        "toggle" => match current {
            "on" => Some("off"),
            "off" => Some("on"),
            _ => None,
        },
        "turn_on" => Some("on"),
        "turn_off" => Some("off"),
        "lock" => Some("locked"),
        "unlock" => Some("unlocked"),
        "open_cover" => Some("open"),
        "close_cover" => Some("closed"),
        "media_play_pause" => Some(if current == "playing" {
            "paused"
        } else {
            "playing"
        }),
        _ => None,
    }
}

fn resolve_service(service_override: &str, current: Option<&HaEntity>) -> Option<(String, String)> {
    if let Some((d, s)) = service_override.split_once('.')
        && !d.is_empty()
        && !s.is_empty()
    {
        return Some((d.to_string(), s.to_string()));
    }
    match &current?.action {
        HaAction::Toggle { domain, service } | HaAction::Run { domain, service } => {
            Some((domain.clone(), service.clone()))
        }
        HaAction::None => None,
    }
}

// ---------------------------------------------------------------------------
// Minimal RFC 6455 WebSocket client for Home Assistant `/api/websocket`
// ---------------------------------------------------------------------------

enum WsTransport {
    Plain(TcpStream),
    Tls {
        child: Child,
        stdin: std::process::ChildStdin,
        stdout: std::process::ChildStdout,
    },
}

impl Read for WsTransport {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            WsTransport::Plain(s) => s.read(buf),
            WsTransport::Tls { stdout, .. } => stdout.read(buf),
        }
    }
}

impl Write for WsTransport {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            WsTransport::Plain(s) => s.write(buf),
            WsTransport::Tls { stdin, .. } => stdin.write(buf),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            WsTransport::Plain(s) => s.flush(),
            WsTransport::Tls { stdin, .. } => stdin.flush(),
        }
    }
}

impl Drop for WsTransport {
    fn drop(&mut self) {
        if let WsTransport::Tls { child, .. } = self {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct HaWs {
    stream: WsTransport,
    buf: Vec<u8>,
    next_id: u64,
    rng_state: u64,
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn parse_ws_target(base_url: &str) -> Option<(bool, String, u16, String)> {
    let (tls, rest) = if let Some(r) = base_url.strip_prefix("https://") {
        (true, r)
    } else {
        (false, base_url.strip_prefix("http://")?)
    };
    let (authority, path_prefix) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].trim_end_matches('/')),
        None => (rest, ""),
    };
    let default_port = if tls { 443 } else { 80 };
    let (host, port) = if let Some(stripped) = authority.strip_prefix('[') {
        let end = stripped.find(']')?;
        let host = stripped[..end].to_string();
        let port = stripped[end + 1..]
            .strip_prefix(':')
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(default_port);
        (host, port)
    } else if let Some((h, p)) = authority.rsplit_once(':')
        && let Ok(port) = p.parse::<u16>()
    {
        (h.to_string(), port)
    } else {
        (authority.to_string(), default_port)
    };
    if host.is_empty() {
        return None;
    }
    Some((tls, host, port, format!("{path_prefix}/api/websocket")))
}

impl HaWs {
    fn connect(cfg: &HaConfig) -> Option<Self> {
        let base = normalize_url(&cfg.url);
        let (tls, host, port, path) = parse_ws_target(&base)?;
        let stream = if tls {
            let mut child = Command::new("openssl")
                .args([
                    "s_client",
                    "-quiet",
                    "-connect",
                    &format!("{host}:{port}"),
                    "-servername",
                    &host,
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            let stdin = child.stdin.take()?;
            let stdout = child.stdout.take()?;
            WsTransport::Tls {
                child,
                stdin,
                stdout,
            }
        } else {
            let addrs: Vec<SocketAddr> = (host.as_str(), port).to_socket_addrs().ok()?.collect();
            let mut connected = None;
            for addr in addrs.into_iter().take(3) {
                if let Ok(s) = TcpStream::connect_timeout(&addr, WS_TIMEOUT) {
                    let _ = s.set_read_timeout(Some(WS_TIMEOUT));
                    let _ = s.set_write_timeout(Some(WS_TIMEOUT));
                    connected = Some(s);
                    break;
                }
            }
            WsTransport::Plain(connected?)
        };

        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x5eed_cafe)
            ^ ((std::process::id() as u64) << 32);
        let mut ws = Self {
            stream,
            buf: Vec::new(),
            next_id: 1,
            rng_state: seed | 1,
        };
        let mut nonce = [0u8; 16];
        for b in &mut nonce {
            *b = (ws.next_rand() & 0xff) as u8;
        }
        let key = base64_encode(&nonce);
        let host_hdr = if host.contains(':') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        };
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: {host_hdr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        ws.stream.write_all(req.as_bytes()).ok()?;
        ws.stream.flush().ok()?;

        // Read until end of HTTP response headers.
        let mut tmp = [0u8; 4096];
        let header_end = loop {
            if let Some(pos) = ws.buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos;
            }
            if ws.buf.len() > 16_384 {
                return None;
            }
            let n = ws.stream.read(&mut tmp).ok()?;
            if n == 0 {
                return None;
            }
            ws.buf.extend_from_slice(&tmp[..n]);
        };
        let header = String::from_utf8_lossy(&ws.buf[..header_end]);
        if !header.starts_with("HTTP/1.1 101") {
            return None;
        }
        ws.buf.drain(..header_end + 4);

        // Authenticate with Home Assistant.
        let hello = ws.recv_json()?;
        if hello.get("type").and_then(|v| v.as_str()) != Some("auth_required") {
            return None;
        }
        ws.send_json(&serde_json::json!({
            "type": "auth",
            "access_token": cfg.token.trim(),
        }))?;
        let auth = ws.recv_json()?;
        if auth.get("type").and_then(|v| v.as_str()) != Some("auth_ok") {
            return None;
        }
        Some(ws)
    }

    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        x
    }

    fn read_exact_bytes(&mut self, n: usize) -> Option<Vec<u8>> {
        let mut tmp = [0u8; 16_384];
        while self.buf.len() < n {
            let got = self.stream.read(&mut tmp).ok()?;
            if got == 0 {
                return None;
            }
            self.buf.extend_from_slice(&tmp[..got]);
        }
        Some(self.buf.drain(..n).collect())
    }

    fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> Option<()> {
        let mask_u32 = self.next_rand() as u32;
        let mask = mask_u32.to_be_bytes();
        let mut hdr = Vec::with_capacity(14 + payload.len());
        hdr.push(0x80 | (opcode & 0x0f));
        let len = payload.len();
        if len < 126 {
            hdr.push(0x80 | (len as u8));
        } else if len < 65_536 {
            hdr.push(0x80 | 126);
            hdr.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            hdr.push(0x80 | 127);
            hdr.extend_from_slice(&(len as u64).to_be_bytes());
        }
        hdr.extend_from_slice(&mask);
        for (i, &b) in payload.iter().enumerate() {
            hdr.push(b ^ mask[i & 3]);
        }
        self.stream.write_all(&hdr).ok()?;
        self.stream.flush().ok()
    }

    fn send_json(&mut self, val: &serde_json::Value) -> Option<()> {
        let bytes = serde_json::to_vec(val).ok()?;
        self.send_frame(0x1, &bytes)
    }

    fn recv_json(&mut self) -> Option<serde_json::Value> {
        let mut assembled = Vec::new();
        loop {
            let hdr = self.read_exact_bytes(2)?;
            let fin = (hdr[0] & 0x80) != 0;
            let op = hdr[0] & 0x0f;
            let masked = (hdr[1] & 0x80) != 0;
            let len_code = hdr[1] & 0x7f;
            let len = match len_code {
                0..=125 => len_code as usize,
                126 => {
                    let b = self.read_exact_bytes(2)?;
                    u16::from_be_bytes([b[0], b[1]]) as usize
                }
                127 => {
                    let b = self.read_exact_bytes(8)?;
                    u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) as usize
                }
                _ => return None,
            };
            if len > 32 * 1024 * 1024 {
                return None;
            }
            let mask = if masked {
                Some(self.read_exact_bytes(4)?)
            } else {
                None
            };
            let mut data = self.read_exact_bytes(len)?;
            if let Some(m) = mask {
                for (i, b) in data.iter_mut().enumerate() {
                    *b ^= m[i & 3];
                }
            }
            match op {
                0x8 => return None, // Close
                0x9 => {
                    let _ = self.send_frame(0xA, &data); // Pong
                }
                0xA => {} // Pong
                0x1 | 0x0 => {
                    assembled.extend_from_slice(&data);
                    if fin {
                        return serde_json::from_slice(&assembled).ok();
                    }
                }
                _ => {}
            }
        }
    }

    fn call(&mut self, mut payload: serde_json::Value) -> Option<serde_json::Value> {
        let id = self.next_id;
        self.next_id += 1;
        payload.as_object_mut()?.insert("id".into(), id.into());
        self.send_json(&payload)?;
        for _ in 0..32 {
            let msg = self.recv_json()?;
            if msg.get("id").and_then(|v| v.as_u64()) == Some(id) {
                return if msg.get("success").and_then(|v| v.as_bool()) == Some(true) {
                    msg.get("result").cloned()
                } else {
                    None
                };
            }
        }
        None
    }
}

fn parse_services(raw: &str) -> HashMap<String, HashSet<String>> {
    let mut out = HashMap::new();
    let Ok(items) = serde_json::from_str::<Vec<serde_json::Value>>(raw) else {
        return out;
    };
    for item in items {
        let Some(domain) = item.get("domain").and_then(|d| d.as_str()) else {
            continue;
        };
        let Some(svcs) = item.get("services").and_then(|s| s.as_object()) else {
            continue;
        };
        let set: HashSet<String> = svcs.keys().cloned().collect();
        out.insert(domain.to_string(), set);
    }
    out
}

fn parse_component_icons(val: &serde_json::Value) -> HashMap<String, HashMap<String, IconRule>> {
    let mut out = HashMap::new();
    let Some(rsrc) = val.get("resources").and_then(|r| r.as_object()) else {
        return out;
    };
    for (domain, classes) in rsrc {
        let Some(cls_map) = classes.as_object() else {
            continue;
        };
        let mut by_class = HashMap::new();
        for (cls, rule_val) in cls_map {
            if let Some(rule) = IconRule::from_json(rule_val) {
                by_class.insert(cls.clone(), rule);
            }
        }
        if !by_class.is_empty() {
            out.insert(domain.clone(), by_class);
        }
    }
    out
}

fn parse_entity_icons(
    val: &serde_json::Value,
) -> HashMap<String, HashMap<String, HashMap<String, IconRule>>> {
    let mut out = HashMap::new();
    let Some(rsrc) = val.get("resources").and_then(|r| r.as_object()) else {
        return out;
    };
    for (platform, domains) in rsrc {
        let Some(dom_map) = domains.as_object() else {
            continue;
        };
        let mut by_dom = HashMap::new();
        for (domain, tkeys) in dom_map {
            let Some(tk_map) = tkeys.as_object() else {
                continue;
            };
            let mut by_tk = HashMap::new();
            for (tk, rule_val) in tk_map {
                if let Some(rule) = IconRule::from_json(rule_val) {
                    by_tk.insert(tk.clone(), rule);
                }
            }
            if !by_tk.is_empty() {
                by_dom.insert(domain.clone(), by_tk);
            }
        }
        if !by_dom.is_empty() {
            out.insert(platform.clone(), by_dom);
        }
    }
    out
}

fn parse_translations(val: &serde_json::Value, out: &mut HashMap<String, String>) {
    if let Some(rsrc) = val.get("resources").and_then(|r| r.as_object()) {
        for (k, v) in rsrc {
            if let Some(s) = v.as_str() {
                out.insert(k.clone(), s.to_string());
            }
        }
    }
}

fn parse_registry(val: &serde_json::Value) -> HashMap<String, RegistryMeta> {
    let mut out = HashMap::new();
    let Some(list) = val.get("entities").and_then(|e| e.as_array()) else {
        return out;
    };
    for item in list {
        let Some(eid) = item.get("ei").and_then(|v| v.as_str()) else {
            continue;
        };
        let platform = item
            .get("pl")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let translation_key = item
            .get("tk")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let icon = item
            .get("ic")
            .and_then(|v| v.as_str())
            .and_then(strip_mdi_prefix)
            .map(str::to_string);
        out.insert(
            eid.to_string(),
            RegistryMeta {
                platform,
                translation_key,
                icon,
            },
        );
    }
    out
}

fn parse_card_tap_action(v: &serde_json::Value) -> Option<CardTapAction> {
    let obj = v.as_object()?;
    let action = obj.get("action").and_then(|a| a.as_str())?;
    match action {
        "toggle" => Some(CardTapAction::Toggle),
        "perform-action" | "call-service" => {
            let svc = obj
                .get("perform_action")
                .or_else(|| obj.get("service"))
                .and_then(|s| s.as_str())?;
            let (d, s) = svc.split_once('.')?;
            if d.is_empty() || s.is_empty() {
                return None;
            }
            Some(CardTapAction::PerformAction {
                domain: d.to_string(),
                service: s.to_string(),
            })
        }
        _ => None,
    }
}

fn collect_lovelace_cards(val: &serde_json::Value, out: &mut HashMap<String, CardMeta>) {
    match val {
        serde_json::Value::Object(map) => {
            if let Some(eid) = map.get("entity").and_then(|e| e.as_str())
                && eid.contains('.')
            {
                let name = map
                    .get("name")
                    .and_then(|n| n.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let icon = map
                    .get("icon")
                    .and_then(|i| i.as_str())
                    .and_then(strip_mdi_prefix)
                    .map(str::to_string);
                let color = map
                    .get("color")
                    .and_then(|c| c.as_str())
                    .and_then(parse_ha_color);
                let tap_action = map.get("tap_action").and_then(parse_card_tap_action);
                if name.is_some() || icon.is_some() || color.is_some() || tap_action.is_some() {
                    let entry = out.entry(eid.to_string()).or_default();
                    if entry.name.is_none() {
                        entry.name = name;
                    }
                    if entry.icon.is_none() {
                        entry.icon = icon;
                    }
                    if entry.color.is_none() {
                        entry.color = color;
                    }
                    if entry.tap_action.is_none() {
                        entry.tap_action = tap_action;
                    }
                }
            }
            for v in map.values() {
                collect_lovelace_cards(v, out);
            }
        }
        serde_json::Value::Array(arr) => {
            for v in arr {
                collect_lovelace_cards(v, out);
            }
        }
        _ => {}
    }
}

fn parse_themes(val: &serde_json::Value, meta: &mut HaMetadata) {
    let theme_name = val
        .get("default_dark_theme")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty() && *s != "default")
        .or_else(|| {
            val.get("default_theme")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty() && *s != "default")
        });
    let Some(theme_name) = theme_name else {
        return;
    };
    let Some(theme) = val
        .get("themes")
        .and_then(|t| t.get(theme_name))
        .and_then(|t| t.as_object())
    else {
        return;
    };
    let mut inspect_vars = |vars: &serde_json::Map<String, serde_json::Value>| {
        for (k, v) in vars {
            let Some(raw) = v.as_str() else { continue };
            let Some(color) = parse_ha_color(raw) else {
                continue;
            };
            if k == "accent-color" {
                meta.theme_accent = Some(color);
            } else if let Some(rest) = k
                .strip_prefix("rgb-state-")
                .or_else(|| k.strip_prefix("state-"))
                && let Some(dom) = rest
                    .strip_suffix("-active-color")
                    .or_else(|| rest.strip_suffix("-color"))
                && !dom.is_empty()
            {
                meta.theme_domain_colors.insert(dom.replace('-', "_"), color);
            }
        }
    };
    inspect_vars(theme);
    if let Some(dark) = theme
        .get("modes")
        .and_then(|m| m.get("dark"))
        .and_then(|d| d.as_object())
    {
        inspect_vars(dark);
    }
}

fn fetch_metadata(cfg: &HaConfig) -> Option<HaMetadata> {
    let mut meta = HaMetadata::default();
    let mut any_ok = false;

    if let Ok((200, body)) = curl_request(cfg, "GET", "/api/services", None) {
        meta.services = parse_services(&body);
        if !meta.services.is_empty() {
            any_ok = true;
        }
    }

    if let Some(mut ws) = HaWs::connect(cfg) {
        if let Some(r) = ws.call(serde_json::json!({
            "type": "frontend/get_icons",
            "category": "entity_component",
        })) {
            meta.component_icons = parse_component_icons(&r);
            any_ok = true;
        }
        if let Some(r) = ws.call(serde_json::json!({
            "type": "frontend/get_icons",
            "category": "entity",
        })) {
            meta.entity_icons = parse_entity_icons(&r);
            any_ok = true;
        }
        if let Some(r) = ws.call(serde_json::json!({
            "type": "frontend/get_translations",
            "language": "en",
            "category": "entity_component",
        })) {
            parse_translations(&r, &mut meta.translations);
            any_ok = true;
        }
        if let Some(r) = ws.call(serde_json::json!({
            "type": "frontend/get_translations",
            "language": "en",
            "category": "entity",
        })) {
            parse_translations(&r, &mut meta.translations);
            any_ok = true;
        }
        if let Some(r) = ws.call(serde_json::json!({
            "type": "config/entity_registry/list_for_display",
        })) {
            meta.registry = parse_registry(&r);
            any_ok = true;
        }
        if let Some(r) = ws.call(serde_json::json!({
            "type": "frontend/get_themes",
        })) {
            parse_themes(&r, &mut meta);
        }

        // Collect Lovelace dashboard card overrides (icons, names, colors, tap_actions).
        let mut url_paths: Vec<Option<String>> = vec![None];
        if let Some(dashes) = ws.call(serde_json::json!({"type": "lovelace/dashboards/list"}))
            && let Some(arr) = dashes.as_array()
        {
            for d in arr {
                if let Some(up) = d.get("url_path").and_then(|u| u.as_str()) {
                    url_paths.push(Some(up.to_string()));
                }
            }
        }
        for up in url_paths {
            let req = match up {
                Some(p) => serde_json::json!({
                    "type": "lovelace/config",
                    "url_path": p,
                    "force": false,
                }),
                None => serde_json::json!({
                    "type": "lovelace/config",
                    "force": false,
                }),
            };
            if let Some(cfg_val) = ws.call(req) {
                collect_lovelace_cards(&cfg_val, &mut meta.cards);
            }
        }
    }

    any_ok.then_some(meta)
}

pub fn normalize_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") {
        return format!("http://{}", &trimmed[7..]);
    }
    if lower.starts_with("https://") {
        return format!("https://{}", &trimmed[8..]);
    }

    // No scheme supplied: split authority from any trailing path.
    let (authority, rest) = match trimmed.find('/') {
        Some(idx) => (&trimmed[..idx], &trimmed[idx..]),
        None => (trimmed, ""),
    };

    // Bare IPv4 address -> default Home Assistant HTTP port 8123.
    if authority.parse::<Ipv4Addr>().is_ok() {
        return format!("http://{authority}:8123{rest}");
    }
    // Bare IPv6 address (unbracketed) -> bracket and add :8123.
    if authority.parse::<Ipv6Addr>().is_ok() {
        return format!("http://[{authority}]:8123{rest}");
    }
    // Bracketed IPv6 without port -> add :8123.
    if authority.starts_with('[') && authority.ends_with(']') {
        return format!("http://{authority}:8123{rest}");
    }

    // Bare local/Tailscale hostname without explicit port -> add :8123.
    let has_port = authority
        .rsplit_once(':')
        .is_some_and(|(_, p)| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    if !has_port {
        let host_lower = authority.to_ascii_lowercase();
        let needs_ha_port = host_lower == "localhost"
            || host_lower.ends_with(".local")
            || host_lower.ends_with(".ts.net")
            || !host_lower.contains('.');
        if needs_ha_port {
            return format!("http://{authority}:8123{rest}");
        }
    }

    format!("http://{trimmed}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TailscalePeer {
    hostname: String,
    dns_name: String,
    ipv4: Option<String>,
    online: bool,
}

fn parse_tailscale_peers(raw: &str) -> Vec<TailscalePeer> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let mut peers = Vec::new();
    let extract = |obj: &serde_json::Value, force_online: bool| -> Option<TailscalePeer> {
        let online = force_online || obj.get("Online").and_then(|v| v.as_bool()).unwrap_or(false);
        let hostname = obj
            .get("HostName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let dns_name = obj
            .get("DNSName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .trim_end_matches('.')
            .to_string();
        let ipv4 = obj
            .get("TailscaleIPs")
            .and_then(|v| v.as_array())
            .and_then(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str())
                    .find(|ip| ip.parse::<Ipv4Addr>().is_ok())
                    .map(str::to_string)
            });
        if dns_name.is_empty() && ipv4.is_none() {
            return None;
        }
        Some(TailscalePeer {
            hostname,
            dns_name,
            ipv4,
            online,
        })
    };
    if let Some(self_obj) = val.get("Self")
        && let Some(p) = extract(self_obj, true)
    {
        peers.push(p);
    }
    if let Some(map) = val.get("Peer").and_then(|v| v.as_object()) {
        for peer_obj in map.values() {
            if let Some(p) = extract(peer_obj, false)
                && p.online
            {
                peers.push(p);
            }
        }
    }
    peers
}

fn tcp_port_open(host: &str, port: u16) -> bool {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return TcpStream::connect_timeout(&SocketAddr::new(ip, port), DISCOVER_TCP_TIMEOUT)
            .is_ok();
    }
    let Ok(addrs) = (host, port).to_socket_addrs() else {
        return false;
    };
    for addr in addrs.take(2) {
        if TcpStream::connect_timeout(&addr, DISCOVER_TCP_TIMEOUT).is_ok() {
            return true;
        }
    }
    false
}

/// Probe whether `base_url` serves Home Assistant (verifies `/manifest.json` or `/api/`).
fn probe_home_assistant(base_url: &str) -> Option<String> {
    let manifest_url = format!("{base_url}/manifest.json");
    if let Ok(out) = Command::new("curl")
        .args(["-sS", "-m", "2", "-w", "\n%{http_code}", &manifest_url])
        .output()
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        let (body, code_str) = text.rsplit_once('\n').unwrap_or(("", text.trim()));
        if code_str.trim() == "200"
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(body)
        {
            let name = v.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let desc = v.get("description").and_then(|d| d.as_str()).unwrap_or("");
            if name.eq_ignore_ascii_case("Home Assistant")
                || desc.to_ascii_lowercase().contains("home automation")
            {
                return Some(name.to_string());
            }
        }
    }
    let api_url = format!("{base_url}/api/");
    if let Ok(out) = Command::new("curl")
        .args(["-sS", "-m", "2", "-w", "\n%{http_code}", &api_url])
        .output()
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        let (body, code_str) = text.rsplit_once('\n').unwrap_or(("", text.trim()));
        let code = code_str.trim();
        if (code == "401" && body.contains("401: Unauthorized"))
            || (code == "200" && body.contains("API running"))
        {
            return Some("Home Assistant".into());
        }
    }
    None
}

fn discover_tailscale() -> Vec<DiscoveredHa> {
    let Ok(out) = Command::new("tailscale")
        .args(["status", "--json"])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let peers = parse_tailscale_peers(&String::from_utf8_lossy(&out.stdout));
    let mut handles = Vec::with_capacity(peers.len());
    for peer in peers {
        handles.push(thread::spawn(move || {
            let label_name = peer
                .dns_name
                .split('.')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or(if peer.hostname.is_empty() {
                    "Home Assistant"
                } else {
                    &peer.hostname
                })
                .to_string();
            let ip_ref = peer.ipv4.as_deref().unwrap_or("");

            // Prefer Tailscale Serve HTTPS over MagicDNS when port 443 serves HA with a valid cert.
            if !peer.dns_name.is_empty() {
                let probe_host = if !ip_ref.is_empty() {
                    ip_ref
                } else {
                    peer.dns_name.as_str()
                };
                if tcp_port_open(probe_host, 443) {
                    let url = format!("https://{}", peer.dns_name);
                    if probe_home_assistant(&url).is_some() {
                        let detail = if !ip_ref.is_empty() {
                            format!("{ip_ref} · HTTPS")
                        } else {
                            "Tailscale HTTPS".into()
                        };
                        return Some(DiscoveredHa {
                            name: label_name,
                            url,
                            source: "Tailscale",
                            detail,
                        });
                    }
                }
            }

            // Otherwise check standard Home Assistant port 8123 on the peer's Tailscale IP.
            if !ip_ref.is_empty() && tcp_port_open(ip_ref, 8123) {
                let url = format!("http://{ip_ref}:8123");
                if probe_home_assistant(&url).is_some() {
                    let detail = if !peer.dns_name.is_empty() {
                        format!("{} · :8123", peer.dns_name)
                    } else if !peer.hostname.is_empty() {
                        format!("{} · :8123", peer.hostname)
                    } else {
                        "Tailscale :8123".into()
                    };
                    return Some(DiscoveredHa {
                        name: label_name,
                        url,
                        source: "Tailscale",
                        detail,
                    });
                }
            }

            None
        }));
    }
    handles
        .into_iter()
        .filter_map(|h| h.join().ok().flatten())
        .collect()
}

fn unescape_avahi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && bytes[i + 1..i + 4].iter().all(|b| b.is_ascii_digit())
            && let Ok(code) = std::str::from_utf8(&bytes[i + 1..i + 4])
                .unwrap_or("")
                .parse::<u8>()
        {
            out.push(code as char);
            i += 4;
            continue;
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

fn parse_avahi_line(line: &str) -> Option<DiscoveredHa> {
    if !line.starts_with("=;") {
        return None;
    }
    let parts: Vec<&str> = line.split(';').collect();
    if parts.len() < 10 {
        return None;
    }
    let raw_name = unescape_avahi(parts[3]);
    let addr = parts[7].trim();
    let port = parts[8].trim();
    let txt = parts[9];
    if addr.is_empty() || port.is_empty() {
        return None;
    }
    let mut location_name = None;
    let mut version = None;
    for chunk in txt.split('"') {
        if let Some(v) = chunk.strip_prefix("location_name=")
            && !v.trim().is_empty()
        {
            location_name = Some(v.trim().to_string());
        } else if let Some(v) = chunk.strip_prefix("version=")
            && !v.trim().is_empty()
        {
            version = Some(v.trim().to_string());
        }
    }
    let url = if addr.parse::<Ipv6Addr>().is_ok() {
        format!("http://[{addr}]:{port}")
    } else {
        format!("http://{addr}:{port}")
    };
    let name = location_name.unwrap_or_else(|| {
        if raw_name.is_empty() {
            "Home Assistant".into()
        } else {
            raw_name
        }
    });
    let detail = match version {
        Some(v) => format!("v{v}"),
        None => "Local mDNS".into(),
    };
    Some(DiscoveredHa {
        name,
        url,
        source: "Local",
        detail,
    })
}

fn discover_mdns() -> Vec<DiscoveredHa> {
    let Ok(out) = Command::new("avahi-browse")
        .args(["-t", "-r", "-p", "_home-assistant._tcp"])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(item) = parse_avahi_line(line)
            && seen.insert(item.url.clone())
        {
            found.push(item);
        }
    }
    found
}

/// Discover Home Assistant instances on Tailscale and the local network in parallel.
pub fn discover() -> Vec<DiscoveredHa> {
    let ts_handle = thread::spawn(discover_tailscale);
    let mdns_handle = thread::spawn(discover_mdns);
    let mut results = Vec::new();
    if let Ok(ts) = ts_handle.join() {
        results.extend(ts);
    }
    if let Ok(local) = mdns_handle.join() {
        results.extend(local);
    }
    let mut seen = HashSet::new();
    results.retain(|item| seen.insert(item.url.clone()));
    results.sort_by(|a, b| {
        let rank = |s: &str| if s == "Tailscale" { 0 } else { 1 };
        rank(a.source)
            .cmp(&rank(b.source))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.url.cmp(&b.url))
    });
    results
}

fn curl_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], "")
}

fn curl_request(
    cfg: &HaConfig,
    method: &str,
    endpoint: &str,
    body: Option<&str>,
) -> Result<(u16, String), String> {
    let base = normalize_url(&cfg.url);
    if base.is_empty() {
        return Err("Missing Home Assistant URL".into());
    }
    let url = format!("{base}{endpoint}");
    let mut config = format!(
        "url = \"{}\"\nheader = \"Authorization: Bearer {}\"\nheader = \"Content-Type: application/json\"\n",
        curl_escape(&url),
        curl_escape(cfg.token.trim()),
    );
    if let Some(json) = body {
        config.push_str(&format!("data-raw = \"{}\"\n", curl_escape(json)));
    }

    let mut child = Command::new("curl")
        .args([
            "-sS",
            "-m",
            "5",
            "-X",
            method,
            "-w",
            "\n%{http_code}",
            "-K",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not run curl: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(config.as_bytes());
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("Request failed: {e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "Could not reach Home Assistant".into()
        } else {
            err
        });
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let (payload, code_str) = text.rsplit_once('\n').unwrap_or(("", text.trim()));
    let code = code_str.trim().parse::<u16>().unwrap_or(0);
    Ok((code, payload.to_string()))
}

fn fetch_states(cfg: &HaConfig) -> Result<Vec<HaEntity>, String> {
    let (code, body) = curl_request(cfg, "GET", "/api/states", None)?;
    match code {
        200 => parse_states(&body),
        401 | 403 => Err("Unauthorized: check your Long-Lived Access Token".into()),
        404 => Err("API not found: check your Home Assistant URL".into()),
        c => Err(format!("Home Assistant returned HTTP {c}")),
    }
}

fn call_service(
    cfg: &HaConfig,
    domain: &str,
    service: &str,
    entity_id: &str,
) -> Result<(), String> {
    let body = if entity_id.is_empty() {
        "{}".to_string()
    } else {
        serde_json::json!({ "entity_id": entity_id }).to_string()
    };
    let endpoint = format!("/api/services/{domain}/{service}");
    let (code, _) = curl_request(cfg, "POST", &endpoint, Some(&body))?;
    if (200..300).contains(&code) {
        Ok(())
    } else {
        Err(format!("Service call returned HTTP {code}"))
    }
}

fn parse_states(raw: &str) -> Result<Vec<HaEntity>, String> {
    let items: Vec<serde_json::Value> = serde_json::from_str(raw)
        .map_err(|_| "Unexpected response from Home Assistant".to_string())?;
    let entities: Vec<HaEntity> = items
        .into_iter()
        .filter_map(|v| {
            let entity_id = v.get("entity_id")?.as_str()?.to_string();
            let domain = entity_id.split('.').next()?.to_string();
            let state = v
                .get("state")
                .and_then(|s| s.as_str())
                .unwrap_or("unknown")
                .to_string();
            let attrs = v.get("attributes");
            let name = attrs
                .and_then(|a| a.get("friendly_name"))
                .and_then(|n| n.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&entity_id)
                .to_string();
            let unit = attrs
                .and_then(|a| a.get("unit_of_measurement"))
                .and_then(|u| u.as_str())
                .unwrap_or("")
                .to_string();
            let icon = attrs
                .and_then(|a| a.get("icon"))
                .and_then(|i| i.as_str())
                .unwrap_or("")
                .to_string();
            let device_class = attrs
                .and_then(|a| a.get("device_class"))
                .and_then(|d| d.as_str())
                .unwrap_or("")
                .to_string();
            let brightness = attrs
                .and_then(|a| a.get("brightness"))
                .and_then(|b| b.as_u64())
                .map(|b| ((b.min(255) as f32 / 255.) * 100.).round() as u8);
            let percentage = attrs
                .and_then(|a| a.get("percentage"))
                .and_then(|p| p.as_u64())
                .map(|p| p.min(100) as u8);
            let rgb_color = attrs
                .and_then(|a| a.get("rgb_color"))
                .and_then(|c| c.as_array())
                .filter(|arr| arr.len() == 3)
                .and_then(|arr| {
                    let r = arr[0].as_u64()?.min(255) as u32;
                    let g = arr[1].as_u64()?.min(255) as u32;
                    let b = arr[2].as_u64()?.min(255) as u32;
                    Some((r << 16) | (g << 8) | b)
                });
            let is_momentary = attrs.is_some_and(|a| {
                a.get("mode").and_then(|m| m.as_str()).is_some()
                    && a.get("current").and_then(|c| c.as_u64()).is_some()
            });
            let resolved_mdi = strip_mdi_prefix(&icon).map(str::to_string);
            let resolved_state = format_state_fallback(&state, &unit, brightness, percentage, None);
            let search_key = format!("{name} {entity_id}").to_lowercase();
            Some(HaEntity {
                entity_id,
                domain,
                name,
                card_name: None,
                state,
                unit,
                icon,
                device_class,
                brightness,
                percentage,
                rgb_color,
                is_momentary,
                platform: String::new(),
                translation_key: String::new(),
                resolved_mdi,
                resolved_state,
                resolved_color: rgb_color,
                stateless_colored: false,
                action: HaAction::None,
                search_key,
            })
        })
        .collect();
    Ok(entities)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_url_trims_and_adds_scheme() {
        assert_eq!(
            normalize_url("100.64.0.10"),
            "http://100.64.0.10:8123"
        );
        assert_eq!(
            normalize_url("192.0.2.50:8123/"),
            "http://192.0.2.50:8123"
        );
        assert_eq!(
            normalize_url("192.0.2.50:8080"),
            "http://192.0.2.50:8080"
        );
        assert_eq!(
            normalize_url("fd7a:115c:a1e0::1"),
            "http://[fd7a:115c:a1e0::1]:8123"
        );
        assert_eq!(
            normalize_url("homeassistant.local"),
            "http://homeassistant.local:8123"
        );
        assert_eq!(
            normalize_url("homeassistant.local:8123/"),
            "http://homeassistant.local:8123"
        );
        assert_eq!(
            normalize_url("homeassistant.tail1234.ts.net"),
            "http://homeassistant.tail1234.ts.net:8123"
        );
        assert_eq!(
            normalize_url("https://homeassistant.tail1234.ts.net/"),
            "https://homeassistant.tail1234.ts.net"
        );
        assert_eq!(
            normalize_url(" https://ha.example.com/// "),
            "https://ha.example.com"
        );
        assert_eq!(normalize_url(""), "");
    }

    #[test]
    fn parses_tailscale_peers_and_avahi_lines() {
        let ts_json = r#"{
            "Self": {"HostName": "workstation", "DNSName": "workstation.tail.ts.net.", "TailscaleIPs": ["100.64.0.2"]},
            "Peer": {
                "a": {"HostName": "homeserver", "DNSName": "homeassistant.tail.ts.net.", "TailscaleIPs": ["100.64.0.10", "fd7a::1"], "Online": true},
                "b": {"HostName": "offline-box", "DNSName": "off.tail.ts.net.", "TailscaleIPs": ["100.64.0.99"], "Online": false}
            }
        }"#;
        let peers = parse_tailscale_peers(ts_json);
        assert_eq!(peers.len(), 2);
        assert!(peers.iter().any(|p| p.dns_name == "homeassistant.tail.ts.net"
            && p.ipv4.as_deref() == Some("100.64.0.10")));

        let line = r#"=;eth0;IPv4;My\032House;_home-assistant._tcp;local;ha.local;192.0.2.10;8123;"location_name=My House" "version=2026.12.2""#;
        let item = parse_avahi_line(line).unwrap();
        assert_eq!(item.name, "My House");
        assert_eq!(item.url, "http://192.0.2.10:8123");
        assert_eq!(item.source, "Local");
        assert_eq!(item.detail, "v2026.12.2");
    }

    #[test]
    fn metadata_enriches_icons_states_colors_and_services() {
        let services_json = r#"[
            {"domain": "light", "services": {"toggle": {}, "turn_on": {}, "turn_off": {}}},
            {"domain": "switch", "services": {"toggle": {}, "turn_on": {}, "turn_off": {}}},
            {"domain": "fan", "services": {"toggle": {}, "turn_on": {}, "turn_off": {}}},
            {"domain": "script", "services": {"toggle": {}, "turn_on": {}, "turn_off": {}}},
            {"domain": "button", "services": {"press": {}}},
            {"domain": "lock", "services": {"lock": {}, "unlock": {}}}
        ]"#;
        let icons_val: serde_json::Value = serde_json::from_str(
            r#"{
                "resources": {
                    "fan": {"_": {"default": "mdi:fan", "state": {"off": "mdi:fan-off"}}},
                    "switch": {"_": {"default": "mdi:toggle-switch-variant", "state": {"off": "mdi:toggle-switch-variant-off"}}},
                    "sensor": {"battery": {"default": "mdi:battery-unknown", "range": {"0": "mdi:battery-alert", "50": "mdi:battery-50", "90": "mdi:battery-90"}}}
                }
            }"#,
        )
        .unwrap();
        let tr_val: serde_json::Value = serde_json::from_str(
            r#"{
                "resources": {
                    "component.script.entity_component._.state.off": "Off",
                    "component.fan.entity_component._.state.off": "Off",
                    "component.lock.entity_component._.state.locked": "Locked"
                }
            }"#,
        )
        .unwrap();
        let lovelace_val: serde_json::Value = serde_json::from_str(
            r#"{
                "views": [{"sections": [{"cards": [
                    {"type": "tile", "entity": "switch.arcade", "name": "Arcade", "icon": "mdi:controller", "color": "yellow", "tap_action": {"action": "toggle"}},
                    {"type": "tile", "entity": "button.ac_power", "name": "Power", "icon": "mdi:power", "color": "red", "tap_action": {"action": "perform-action", "perform_action": "button.press"}}
                ]}]}]
            }"#,
        )
        .unwrap();

        let mut meta = HaMetadata {
            services: parse_services(services_json),
            component_icons: parse_component_icons(&icons_val),
            ..Default::default()
        };
        parse_translations(&tr_val, &mut meta.translations);
        collect_lovelace_cards(&lovelace_val, &mut meta.cards);

        let states_json = r#"[
            {"entity_id": "switch.arcade", "state": "off", "attributes": {"friendly_name": "Arcade Machine"}},
            {"entity_id": "switch.plug", "state": "on", "attributes": {"friendly_name": "Smart Plug"}},
            {"entity_id": "fan.tower", "state": "off", "attributes": {"friendly_name": "Tower Fan", "percentage": 100}},
            {"entity_id": "script.ac", "state": "off", "attributes": {"friendly_name": "Air Conditioner", "icon": "mdi:air-conditioner", "mode": "single", "current": 0}},
            {"entity_id": "button.ac_power", "state": "2026-01-01T00:00:00+00:00", "attributes": {"friendly_name": "IR AC Power"}},
            {"entity_id": "lock.front", "state": "locked", "attributes": {"friendly_name": "Front Door"}},
            {"entity_id": "light.desk", "state": "on", "attributes": {"friendly_name": "Desk", "brightness": 128, "rgb_color": [255, 100, 50]}},
            {"entity_id": "sensor.phone_bat", "state": "62", "attributes": {"friendly_name": "Battery", "device_class": "battery", "unit_of_measurement": "%"}}
        ]"#;

        let mut list = parse_states(states_json).unwrap();
        for ent in &mut list {
            meta.enrich(ent);
        }
        let find = |id: &str| list.iter().find(|e| e.entity_id == id).unwrap();

        // Lovelace card overrides (name, icon, color, tap_action)
        assert_eq!(find("switch.arcade").tile_name(), "Arcade");
        assert_eq!(find("switch.arcade").mdi_icon_name(), Some("controller"));
        assert_eq!(find("switch.arcade").accent_color(), 0xffeb3b);
        assert!(!find("switch.arcade").is_colored(0));
        assert!(find("switch.arcade").is_toggleable());

        // Real HA component icons from frontend/get_icons
        assert_eq!(find("switch.plug").mdi_icon_name(), Some("toggle-switch-variant"));
        assert_eq!(find("fan.tower").mdi_icon_name(), Some("fan-off"));
        assert_eq!(find("fan.tower").display_state(), "Off");
        assert_eq!(find("sensor.phone_bat").mdi_icon_name(), Some("battery-50"));
        assert_eq!(find("sensor.phone_bat").display_state(), "62 %");
        assert!(!find("sensor.phone_bat").is_interactive());

        // Script shows real translated state ("Off") and momentary Run action
        assert_eq!(find("script.ac").mdi_icon_name(), Some("air-conditioner"));
        assert_eq!(find("script.ac").display_state(), "Off");
        assert!(find("script.ac").is_activatable());

        // Stateless button shows relative timestamp and card color
        assert_eq!(find("button.ac_power").tile_name(), "Power");
        assert_eq!(find("button.ac_power").accent_color(), 0xf44336);
        assert!(find("button.ac_power").is_colored(0));
        assert!(find("button.ac_power").display_state().contains("ago"));
        assert_eq!(
            resolve_service("", Some(find("button.ac_power"))),
            Some(("button".into(), "press".into()))
        );

        // Lock derives unlock dynamically from /api/services
        assert_eq!(find("lock.front").display_state(), "Locked");
        assert_eq!(
            resolve_service("", Some(find("lock.front"))),
            Some(("lock".into(), "unlock".into()))
        );

        // Light honors rgb_color and brightness
        assert_eq!(find("light.desk").accent_color(), 0xff6432);
        assert_eq!(find("light.desk").display_state(), "50%");
        assert_eq!(
            resolve_service("light.turn_on", Some(find("light.desk"))),
            Some(("light".into(), "turn_on".into()))
        );
    }

    #[test]
    fn curl_escape_and_mdi_helpers_work() {
        assert_eq!(curl_escape("a\"b\\c\nd"), "a\\\"b\\\\cd");
        let meta = r#"{"version":"7.4.47","parts":[{"file":"p0"},{"start":"fan","file":"p1"},{"start":"power","file":"p2"}]}"#;
        let parts = parse_mdi_metadata(meta).unwrap();
        assert_eq!(find_mdi_part(&parts, "air-conditioner").as_deref(), Some("p0"));
        assert_eq!(find_mdi_part(&parts, "fan-off").as_deref(), Some("p1"));
        assert_eq!(find_mdi_part(&parts, "power-plug").as_deref(), Some("p2"));
        assert!(build_mdi_svg("M1 2L3 4Z").is_some());
        assert!(build_mdi_svg("M1\"><script>").is_none());
        assert_eq!(parse_ha_color("#ff00aa"), Some(0xff00aa));
        assert_eq!(parse_ha_color("rgb(255, 193, 7)"), Some(0xffc107));
        assert_eq!(parse_ha_color("cyan"), Some(0x00bcd4));
        assert_eq!(
            parse_ws_target("http://100.64.0.10:8123"),
            Some((false, "100.64.0.10".into(), 8123, "/api/websocket".into()))
        );
        assert_eq!(
            parse_ws_target("https://ha.example.ts.net"),
            Some((true, "ha.example.ts.net".into(), 443, "/api/websocket".into()))
        );
    }
}
