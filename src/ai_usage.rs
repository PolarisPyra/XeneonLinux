//! Official AI usage and quota-reset poller for Antigravity (`agy usage --json`)
//! and Codex (`codex app-server --stdio` JSON-RPC `account/rateLimits/read`).
use chrono::{DateTime, Local, TimeZone};
use serde_json::Value;
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const POLL_INTERVAL: Duration = Duration::from_secs(120);
const FETCH_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    Antigravity,
    Codex,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsageWindow {
    pub label: String,
    /// Remaining quota percentage (`0.0..=100.0`).
    pub remaining_pct: f32,
    /// Exact Unix timestamp (seconds) when this window resets, if known.
    pub resets_at: Option<i64>,
    /// True when the provider disables this window (for example, Antigravity's
    /// 5-hour window while the weekly quota is exhausted).
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsageGroup {
    pub provider: ProviderKind,
    pub name: String,
    pub plan: Option<String>,
    pub windows: Vec<UsageWindow>,
    /// Number of available usage reset credits reported by the provider (e.g.
    /// Codex `rateLimitResetCredits.availableCount`).
    pub reset_credits: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AiUsageSnapshot {
    pub groups: Vec<UsageGroup>,
    pub updated_at: Option<i64>,
    pub loading: bool,
    pub agy_found: bool,
    pub codex_found: bool,
    pub agy_error: Option<String>,
    pub codex_error: Option<String>,
}

impl AiUsageSnapshot {
    /// Total usage reset credits across all reported providers, if any provider
    /// reports reset-credit availability.
    pub fn total_reset_credits(&self) -> Option<u32> {
        let mut saw = false;
        let mut sum = 0u32;
        for g in &self.groups {
            if let Some(n) = g.reset_credits {
                saw = true;
                sum = sum.saturating_add(n);
            }
        }
        saw.then_some(sum)
    }
}

enum Cmd {
    SetActive(bool),
    RefreshNow,
}

struct Store {
    snapshot: Mutex<AiUsageSnapshot>,
    version: AtomicU64,
    active: AtomicBool,
    tx: Sender<Cmd>,
}

static STORE: OnceLock<Store> = OnceLock::new();

fn store() -> &'static Store {
    STORE.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Cmd>();
        let store_ref = Store {
            snapshot: Mutex::new(AiUsageSnapshot::default()),
            version: AtomicU64::new(0),
            active: AtomicBool::new(false),
            tx,
        };
        thread::spawn(move || worker_loop(rx));
        store_ref
    })
}

fn bump() {
    store().version.fetch_add(1, Ordering::Relaxed);
}

pub fn version() -> u64 {
    STORE
        .get()
        .map(|s| s.version.load(Ordering::Relaxed))
        .unwrap_or(0)
}

pub fn snapshot() -> AiUsageSnapshot {
    STORE
        .get()
        .and_then(|s| s.snapshot.lock().ok().map(|g| g.clone()))
        .unwrap_or_default()
}

/// Enable or disable background polling. Polling only runs while at least one
/// AI Usage widget exists in the layout or an explicit refresh is requested.
pub fn set_active(active: bool) {
    let s = store();
    let prev = s.active.swap(active, Ordering::Relaxed);
    if active != prev {
        let _ = s.tx.send(Cmd::SetActive(active));
    }
}

/// Trigger an immediate refresh on the background worker.
pub fn refresh_now() {
    let s = store();
    let _ = s.tx.send(Cmd::RefreshNow);
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn worker_loop(rx: mpsc::Receiver<Cmd>) {
    let mut active = false;
    let mut has_fetched = false;

    loop {
        let should_fetch = if active && !has_fetched {
            true
        } else {
            let wait = if active {
                POLL_INTERVAL
            } else {
                Duration::from_secs(3600)
            };
            match rx.recv_timeout(wait) {
                Ok(Cmd::SetActive(a)) => {
                    active = a;
                    active && !has_fetched
                }
                Ok(Cmd::RefreshNow) => true,
                Err(RecvTimeoutError::Timeout) => active,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        };

        // Drain any queued bursts so we only fetch once per wake-up.
        while let Ok(cmd) = rx.try_recv() {
            if let Cmd::SetActive(a) = cmd {
                active = a;
            }
        }

        if !should_fetch {
            continue;
        }

        {
            if let Ok(mut snap) = store().snapshot.lock() {
                snap.loading = true;
            }
            bump();
        }

        let fetched = fetch_all();
        has_fetched = true;

        if let Ok(mut snap) = store().snapshot.lock() {
            // Preserve previous groups for a provider if a transient error occurred
            // so the Edge display never flashes empty on a hiccup.
            let mut merged = fetched;
            let mut keep_old: Vec<UsageGroup> = Vec::new();
            if merged.agy_error.is_some()
                && !merged
                    .groups
                    .iter()
                    .any(|g| g.provider == ProviderKind::Antigravity)
            {
                keep_old.extend(
                    snap.groups
                        .iter()
                        .filter(|g| g.provider == ProviderKind::Antigravity)
                        .cloned(),
                );
            }
            if merged.codex_error.is_some()
                && !merged
                    .groups
                    .iter()
                    .any(|g| g.provider == ProviderKind::Codex)
            {
                keep_old.extend(
                    snap.groups
                        .iter()
                        .filter(|g| g.provider == ProviderKind::Codex)
                        .cloned(),
                );
            }
            if !keep_old.is_empty() {
                merged.groups.extend(keep_old);
                merged
                    .groups
                    .sort_by_key(|g| matches!(g.provider, ProviderKind::Codex));
            }
            *snap = merged;
        }
        bump();
    }
}

fn fetch_all() -> AiUsageSnapshot {
    let agy_handle = thread::spawn(fetch_antigravity);
    let codex_handle = thread::spawn(fetch_codex);

    let (agy_found, agy_res) = agy_handle
        .join()
        .unwrap_or((false, Err("Antigravity worker failed".into())));
    let (codex_found, codex_res) = codex_handle
        .join()
        .unwrap_or((false, Err("Codex worker failed".into())));

    let mut groups = Vec::new();
    let agy_error = match agy_res {
        Ok(g) => {
            groups.extend(g);
            None
        }
        Err(e) => Some(e),
    };
    let codex_error = match codex_res {
        Ok(g) => {
            groups.extend(g);
            None
        }
        Err(e) => Some(e),
    };

    AiUsageSnapshot {
        groups,
        updated_at: Some(now_unix()),
        loading: false,
        agy_found,
        codex_found,
        agy_error,
        codex_error,
    }
}

fn is_executable(p: &Path) -> bool {
    fs::metadata(p)
        .map(|m| {
            use std::os::unix::fs::PermissionsExt;
            m.is_file() && (m.permissions().mode() & 0o111 != 0)
        })
        .unwrap_or(false)
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

fn find_agy() -> Option<PathBuf> {
    if let Some(p) = find_in_path("agy") {
        return Some(p);
    }
    if let Some(home) = home_dir() {
        for rel in [".local/bin/agy", ".gemini/antigravity-cli/bin/agy"] {
            let p = home.join(rel);
            if is_executable(&p) {
                return Some(p);
            }
        }
    }
    for abs in ["/usr/local/bin/agy", "/usr/bin/agy"] {
        let p = PathBuf::from(abs);
        if is_executable(&p) {
            return Some(p);
        }
    }
    None
}

fn find_codex() -> Option<PathBuf> {
    if let Some(p) = find_in_path("codex") {
        return Some(p);
    }
    if let Some(home) = home_dir() {
        for rel in [
            ".local/bin/codex",
            ".npm-global/bin/codex",
            ".bun/bin/codex",
            ".cargo/bin/codex",
        ] {
            let p = home.join(rel);
            if is_executable(&p) {
                return Some(p);
            }
        }
        // Check NVM Node installations, preferring the newest Node version.
        let nvm_dir = home.join(".nvm/versions/node");
        if let Ok(entries) = fs::read_dir(&nvm_dir) {
            let mut candidates: Vec<(Vec<u32>, PathBuf)> = entries
                .flatten()
                .filter_map(|entry| {
                    let bin = entry.path().join("bin/codex");
                    if !is_executable(&bin) {
                        return None;
                    }
                    let ver = entry
                        .file_name()
                        .to_string_lossy()
                        .trim_start_matches('v')
                        .split('.')
                        .filter_map(|s| s.parse::<u32>().ok())
                        .collect::<Vec<_>>();
                    Some((ver, bin))
                })
                .collect();
            candidates.sort_by(|a, b| a.0.cmp(&b.0));
            if let Some((_, best)) = candidates.pop() {
                return Some(best);
            }
        }
    }
    for abs in ["/usr/local/bin/codex", "/usr/bin/codex"] {
        let p = PathBuf::from(abs);
        if is_executable(&p) {
            return Some(p);
        }
    }
    None
}

fn augmented_path_for(bin: &Path) -> String {
    let mut parts: Vec<PathBuf> = Vec::new();
    if let Some(dir) = bin.parent() {
        parts.push(dir.to_path_buf());
    }
    if let Some(existing) = env::var_os("PATH") {
        parts.extend(env::split_paths(&existing));
    }
    env::join_paths(parts)
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Official Antigravity CLI quota query: `agy usage --json`.
fn fetch_antigravity() -> (bool, Result<Vec<UsageGroup>, String>) {
    let Some(bin) = find_agy() else {
        return (false, Err("agy CLI not found".into()));
    };
    let out = Command::new("timeout")
        .arg(FETCH_TIMEOUT.as_secs().to_string())
        .arg(&bin)
        .args(["usage", "--json"])
        .env("PATH", augmented_path_for(&bin))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();

    let out = match out {
        Ok(o) => o,
        Err(e) => return (true, Err(format!("Failed to run agy: {e}"))),
    };
    if !out.status.success() {
        return (true, Err("agy usage failed (check sign-in)".into()));
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let trimmed = raw.trim();
    let json_slice = trimmed
        .find('{')
        .map(|idx| &trimmed[idx..])
        .unwrap_or(trimmed);
    let v: Value = match serde_json::from_str(json_slice) {
        Ok(v) => v,
        Err(_) => return (true, Err("Invalid agy usage JSON".into())),
    };

    let groups_val = v
        .pointer("/command/data/groups")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut groups = Vec::new();
    for g in groups_val {
        let raw_name = g.get("name").and_then(Value::as_str).unwrap_or("Antigravity");
        let name = short_agy_group_name(raw_name);
        let mut windows = Vec::new();
        if let Some(buckets) = g.get("buckets").and_then(Value::as_array) {
            for b in buckets {
                let win = b.get("window").and_then(Value::as_str).unwrap_or("");
                let label = match win {
                    "5h" => "5h".to_string(),
                    "weekly" => "Weekly".to_string(),
                    other if !other.is_empty() => other.to_string(),
                    _ => b
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("Limit")
                        .to_string(),
                };
                let disabled = b.get("disabled").and_then(Value::as_bool).unwrap_or(false);
                let remaining_pct = b
                    .get("remaining_fraction")
                    .and_then(Value::as_f64)
                    .map(|f| (f as f32 * 100.0).clamp(0.0, 100.0))
                    .unwrap_or(0.0);
                let resets_at = b
                    .get("reset_time")
                    .and_then(Value::as_str)
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    .map(|dt| dt.timestamp());
                windows.push(UsageWindow {
                    label,
                    remaining_pct,
                    resets_at,
                    disabled,
                });
            }
        }
        // Put the shorter 5h window above the weekly window consistently.
        windows.sort_by_key(|w| if w.label == "5h" { 0u8 } else { 1u8 });
        if !windows.is_empty() {
            groups.push(UsageGroup {
                provider: ProviderKind::Antigravity,
                name,
                plan: None,
                windows,
                reset_credits: None,
            });
        }
    }

    if groups.is_empty() {
        return (true, Err("No Antigravity quota groups returned".into()));
    }
    (true, Ok(groups))
}

fn short_agy_group_name(raw: &str) -> String {
    let low = raw.to_ascii_lowercase();
    if low.contains("gemini") {
        "Gemini".into()
    } else if low.contains("claude") && low.contains("gpt") {
        "Claude / GPT".into()
    } else if low.contains("claude") {
        "Claude".into()
    } else {
        raw.trim().to_string()
    }
}

/// Official Codex app-server JSON-RPC query: `account/rateLimits/read`.
fn fetch_codex() -> (bool, Result<Vec<UsageGroup>, String>) {
    let Some(bin) = find_codex() else {
        return (false, Err("codex CLI not found".into()));
    };
    let mut child = match Command::new(&bin)
        .args(["app-server", "--stdio"])
        .env("PATH", augmented_path_for(&bin))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return (true, Err(format!("Failed to start codex: {e}"))),
    };

    let pid = child.id();
    let done = Arc::new(AtomicBool::new(false));
    let done_wd = Arc::clone(&done);
    thread::spawn(move || {
        thread::sleep(FETCH_TIMEOUT);
        if !done_wd.load(Ordering::Relaxed) {
            // SAFETY: killing the child we spawned by its PID after timeout.
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGKILL);
            }
        }
    });

    if let Some(mut stdin) = child.stdin.take() {
        let reqs = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"xeneonlinux","version":"0.1.0"}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","method":"initialized"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"account/rateLimits/read","params":{}}"#,
            "\n"
        );
        let _ = stdin.write_all(reqs.as_bytes());
        let _ = stdin.flush();
        // Keep stdin open until we read the response, then drop it cleanly.
        let result = read_codex_response(child.stdout.take());
        drop(stdin);
        done.store(true, Ordering::Relaxed);
        let _ = child.kill();
        let _ = child.wait();
        return (true, result);
    }

    done.store(true, Ordering::Relaxed);
    let _ = child.kill();
    let _ = child.wait();
    (true, Err("Could not open codex stdin".into()))
}

fn read_codex_response(
    stdout: Option<std::process::ChildStdout>,
) -> Result<Vec<UsageGroup>, String> {
    let Some(stdout) = stdout else {
        return Err("Could not read codex stdout".into());
    };
    let reader = BufReader::new(stdout);
    for line in reader.lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if msg.get("id").and_then(Value::as_i64) != Some(2) {
            continue;
        }
        if let Some(err) = msg.get("error") {
            let emsg = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Codex rate-limit error");
            return Err(emsg.to_string());
        }
        let Some(res) = msg.get("result") else {
            return Err("Empty Codex rate-limit response".into());
        };
        return parse_codex_result(res);
    }
    Err("Timed out reading Codex rate limits".into())
}

fn parse_codex_result(res: &Value) -> Result<Vec<UsageGroup>, String> {
    let reset_credits = res
        .pointer("/rateLimitResetCredits/availableCount")
        .and_then(Value::as_u64)
        .map(|n| n.min(u32::MAX as u64) as u32);

    let mut groups = Vec::new();
    if let Some(rl) = res.get("rateLimits")
        && let Some(g) = parse_codex_limit_block("Codex", rl, reset_credits)
    {
        groups.push(g);
    }

    if let Some(map) = res.get("rateLimitsByLimitId").and_then(Value::as_object) {
        let primary_id = res
            .pointer("/rateLimits/limitId")
            .and_then(Value::as_str)
            .unwrap_or("codex");
        for (limit_id, rl) in map {
            if limit_id == primary_id {
                continue;
            }
            let display = rl
                .get("limitName")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("Codex · {limit_id}"));
            if let Some(g) = parse_codex_limit_block(&display, rl, None) {
                groups.push(g);
            }
        }
    }

    if groups.is_empty() {
        return Err("No Codex usage windows returned".into());
    }
    Ok(groups)
}

fn parse_codex_limit_block(
    name: &str,
    rl: &Value,
    reset_credits: Option<u32>,
) -> Option<UsageGroup> {
    let plan = rl
        .get("planType")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(capitalize_plan);
    let mut windows = Vec::new();
    for key in ["primary", "secondary"] {
        if let Some(w) = rl.get(key)
            && !w.is_null()
        {
            let used = w.get("usedPercent").and_then(Value::as_f64).unwrap_or(0.0);
            let mins = w
                .get("windowDurationMins")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let resets_at = w.get("resetsAt").and_then(Value::as_i64);
            let label = format_window_mins(mins, key == "primary");
            windows.push(UsageWindow {
                label,
                remaining_pct: (100.0 - used as f32).clamp(0.0, 100.0),
                resets_at,
                disabled: false,
            });
        }
    }
    if windows.is_empty() {
        return None;
    }
    Some(UsageGroup {
        provider: ProviderKind::Codex,
        name: name.to_string(),
        plan,
        windows,
        reset_credits,
    })
}

fn capitalize_plan(s: &str) -> String {
    let mut chars = s.trim().chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn format_window_mins(mins: u64, is_primary: bool) -> String {
    match mins {
        300 => "5h".into(),
        10080 => "Weekly".into(),
        m if m >= 1440 && m.is_multiple_of(1440) => format!("{}d", m / 1440),
        m if m >= 60 && m.is_multiple_of(60) => format!("{}h", m / 60),
        m if m > 0 => format!("{m}m"),
        _ => {
            if is_primary {
                "5h".into()
            } else {
                "Weekly".into()
            }
        }
    }
}

/// Human-readable countdown until `resets_at` (e.g. `4h 28m`, `5d 5h`, `12m`, `Now`).
pub fn fmt_countdown(resets_at: Option<i64>, now_ts: i64) -> String {
    let Some(ts) = resets_at else {
        return String::new();
    };
    let rem = ts - now_ts;
    if rem <= 30 {
        return "Resetting".into();
    }
    let total_mins = (rem + 59) / 60;
    let days = total_mins / (60 * 24);
    let hours = (total_mins % (60 * 24)) / 60;
    let mins = total_mins % 60;
    if days > 0 {
        if hours > 0 {
            format!("{days}d {hours}h")
        } else {
            format!("{days}d")
        }
    } else if hours > 0 {
        if mins > 0 {
            format!("{hours}h {mins}m")
        } else {
            format!("{hours}h")
        }
    } else {
        format!("{mins}m")
    }
}

/// Concise local reset clock string (e.g. `10:13 PM` if within 24h, else `Jan 3, 11:22 PM`).
pub fn fmt_reset_local(resets_at: Option<i64>, now: DateTime<Local>) -> String {
    let Some(ts) = resets_at else {
        return String::new();
    };
    let Some(dt) = Local.timestamp_opt(ts, 0).single() else {
        return String::new();
    };
    let secs = ts - now.timestamp();
    if secs < 24 * 3600 && dt.date_naive() == now.date_naive() {
        dt.format("%-I:%M %p").to_string()
    } else if secs < 24 * 3600 {
        format!("Tmrw {}", dt.format("%-I:%M %p"))
    } else {
        dt.format("%b %-d, %-I:%M %p").to_string()
    }
}
