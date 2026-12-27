use std::{process::Command, thread, time::Duration};
pub const CODES: [&str; 7] = ["10", "12", "87", "16", "18", "1A", "14"];
pub const MAX: [u16; 7] = [100, 100, 4, 255, 255, 255, 11];
pub const PRESETS: [(u16, &str); 7] = [
    (1, "sRGB"),
    (2, "Native"),
    (4, "5000 K"),
    (5, "6500 K"),
    (6, "7500 K"),
    (8, "9300 K"),
    (11, "Custom"),
];
pub type Picture = [u16; 7];
pub type Result<T> = std::result::Result<T, String>;
fn ddc(args: &[&str]) -> Result<String> {
    let out = Command::new("timeout")
        .args([
            "12",
            "ddcutil",
            "--mfg",
            "CRX",
            "--model",
            "XENEON EDGE",
            "-t",
        ])
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        eprintln!("{}", String::from_utf8_lossy(&out.stderr));
        return Err("Edge unavailable. Check DDC/CI and cable.".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into())
}
fn parse(s: &str, code: &str) -> Result<u16> {
    for l in s.lines() {
        let v: Vec<_> = l.split_whitespace().collect();
        if v.first() == Some(&"VCP") && v.get(1) == Some(&code) {
            let n = match v.get(2).copied() {
                Some("C") => v.get(3).and_then(|x| x.parse().ok()),
                Some("SNC" | "CNC") => v
                    .last()
                    .and_then(|x| u16::from_str_radix(x.strip_prefix('x')?, 16).ok()),
                _ => None,
            };
            if let Some(n) = n {
                return Ok(n);
            }
        }
    }
    Err(format!("Missing reading for {code}"))
}
pub fn power() -> Result<bool> {
    match parse(&ddc(&["getvcp", "D6"])?, "D6")? {
        1 => Ok(true),
        2..=5 => Ok(false),
        _ => Err("Unknown power state".into()),
    }
}
pub fn switch(on: bool) -> Result<()> {
    ddc(&["--noverify", "setvcp", "D6", if on { "01" } else { "04" }])?;
    for wait in [0, 80, 120, 200, 300, 500, 800, 1000] {
        if wait > 0 {
            thread::sleep(Duration::from_millis(wait));
        }
        if power() == Ok(on) {
            return Ok(());
        }
    }
    Err("Power change unconfirmed".into())
}
/// Ask the monitor to restore its full factory defaults (VCP 04) and wait for it to respond again.
pub fn factory_reset() -> Result<()> {
    ddc(&["--noverify", "setvcp", "04", "01"])?;
    let mut last = String::from("Display did not respond after factory reset");
    for wait in [1, 2, 4] {
        thread::sleep(Duration::from_secs(wait));
        match read() {
            Ok(_) => return Ok(()),
            Err(e) => last = e,
        }
    }
    Err(last)
}
fn picture(s: &str) -> Result<Picture> {
    let mut a = [0; 7];
    for i in 0..7 {
        a[i] = parse(s, CODES[i])?;
    }
    validate(a)?;
    Ok(a)
}
pub fn read() -> Result<Picture> {
    picture(&ddc(&["getvcp", "10", "12", "87", "16", "18", "1A", "14"])?)
}
/// Read power and picture together in one ddcutil invocation for faster refreshes.
pub fn state() -> Result<Option<Picture>> {
    let s = ddc(&["getvcp", "D6", "10", "12", "87", "16", "18", "1A", "14"])?;
    match parse(&s, "D6")? {
        1 => Ok(Some(picture(&s)?)),
        2..=5 => Ok(None),
        _ => Err("Unknown power state".into()),
    }
}
fn validate(a: Picture) -> Result<()> {
    if a.iter().zip(MAX).any(|(x, m)| *x > m) || !PRESETS.iter().any(|p| p.0 == a[6]) {
        return Err("Unsupported picture values".into());
    }
    Ok(())
}
pub fn apply(a: Picture) -> Result<()> {
    validate(a)?;
    let mut old = read()?;
    if old[6] != a[6] {
        ddc(&["setvcp", "14", &a[6].to_string()])?;
        old = read()?;
    }
    for i in 0..if a[6] == 11 { 6 } else { 3 } {
        if old[i] != a[i] {
            ddc(&["setvcp", CODES[i], &a[i].to_string()])?;
        }
    }
    let n = if a[6] == 11 { 7 } else { 3 };
    let actual = read()?;
    if actual[..n] != a[..n] || actual[6] != a[6] {
        return Err("Some changes were rejected. Refresh to check.".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readings() {
        let s = "VCP 10 C 95 100\nVCP 14 CNC x00 x0b x00 x0b\nVCP D6 SNC x02";
        assert_eq!(parse(s, "14"), Ok(11));
        assert_eq!(parse(s, "10"), Ok(95));
        assert_eq!(parse(s, "D6"), Ok(2));
        assert!(parse(s, "12").is_err());
    }
    #[test]
    fn limits() {
        assert!(validate([101, 0, 0, 0, 0, 0, 11]).is_err());
        assert!(validate([95, 50, 2, 151, 127, 139, 11]).is_ok());
        assert!(validate([0; 7]).is_err());
    }
}
