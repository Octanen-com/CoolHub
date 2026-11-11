//! NZXT 2023 RGB Controller lighting through liquidctl.
//!
//! CoolerControl doesn't support this controller, so Coolhub drives it directly.
//! Every argument is checked against fixed lists before liquidctl runs, and no
//! shell is involved. The controller forgets its lighting on power loss, so the
//! last applied setup is saved and re-applied when Coolhub starts.

use serde::{Deserialize, Serialize};
use tokio::process::Command;

pub const DEVICE: &str = "NZXT 2023 RGB Controller";
pub const CHANNELS: &[&str] = &["led1", "led2", "led3", "sync"];
pub const SPEEDS: &[&str] = &["slowest", "slower", "normal", "faster", "fastest"];

/// (mode, min colors, max colors, uses speed)
/// "covering-marquee" is left out: liquidctl 1.16 crashes on it for this device.
pub const MODES: &[(&str, usize, usize, bool)] = &[
    ("off", 0, 0, false),
    ("fixed", 1, 1, false),
    ("breathing", 1, 8, true),
    ("fading", 2, 8, true),
    ("pulse", 1, 1, true),
    ("alternating", 2, 2, true),
    ("candle", 1, 1, false),
    ("starry-night", 1, 1, true),
    ("spectrum-wave", 0, 0, true),
    ("rainbow-flow", 0, 0, true),
    ("super-rainbow", 0, 0, true),
    ("rainbow-pulse", 0, 0, true),
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChannelLight {
    pub channel: String,
    pub mode: String,
    pub colors: Vec<String>, // "rrggbb"
    pub speed: String,
    pub backward: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LightingConfig {
    pub channels: Vec<ChannelLight>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Accessory {
    pub channel: String,
    pub name: String,
}

pub fn validate(c: &ChannelLight) -> Result<(), String> {
    if !CHANNELS.contains(&c.channel.as_str()) {
        return Err(format!("Unknown channel {}", c.channel));
    }
    let (_, min, max, _) = MODES
        .iter()
        .find(|m| m.0 == c.mode)
        .ok_or_else(|| format!("Unknown effect {}", c.mode))?;
    if c.colors.len() < *min || c.colors.len() > *max {
        return Err(format!("{} needs {}–{} colors", c.mode, min, max));
    }
    if !c.colors.iter().all(|h| h.len() == 6 && h.chars().all(|ch| ch.is_ascii_hexdigit())) {
        return Err("Colors must be 6-digit hex values".into());
    }
    if !SPEEDS.contains(&c.speed.as_str()) {
        return Err(format!("Unknown speed {}", c.speed));
    }
    Ok(())
}

async fn liquidctl(args: &[String]) -> Result<String, String> {
    let out = Command::new("liquidctl")
        .arg("--match")
        .arg(DEVICE)
        .args(args)
        .output()
        .await
        .map_err(|e| format!("Could not run liquidctl: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("liquidctl failed: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// Initialize the controller (needed after boot) and list connected accessories.
pub async fn initialize() -> Result<Vec<Accessory>, String> {
    let json = liquidctl(&["initialize".into(), "--json".into()]).await?;
    let parsed: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    let mut out = vec![];
    for dev in parsed.as_array().into_iter().flatten() {
        for s in dev["status"].as_array().into_iter().flatten() {
            let key = s["key"].as_str().unwrap_or_default();
            if let Some(n) = key.strip_prefix("LED ") {
                out.push(Accessory {
                    channel: format!("led{n}"),
                    name: s["value"].as_str().unwrap_or_default().to_string(),
                });
            }
        }
    }
    Ok(out)
}

pub async fn apply_channel(c: &ChannelLight) -> Result<(), String> {
    validate(c)?;
    let mut args: Vec<String> = vec!["set".into(), c.channel.clone(), "color".into(), c.mode.clone()];
    args.extend(c.colors.iter().map(|h| h.to_lowercase()));
    let uses_speed = MODES.iter().any(|m| m.0 == c.mode && m.3);
    if uses_speed {
        args.push("--speed".into());
        args.push(c.speed.clone());
    }
    if c.backward {
        args.push("--direction".into());
        args.push("backward".into());
    }
    liquidctl(&args).await.map(|_| ())
}

pub async fn apply(cfg: &LightingConfig) -> Result<(), String> {
    for c in &cfg.channels {
        validate(c)?;
    }
    for c in &cfg.channels {
        apply_channel(c).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(mode: &str, colors: &[&str]) -> ChannelLight {
        ChannelLight {
            channel: "led1".into(),
            mode: mode.into(),
            colors: colors.iter().map(|s| s.to_string()).collect(),
            speed: "normal".into(),
            backward: false,
        }
    }

    #[test]
    fn validation() {
        assert!(validate(&light("fixed", &["ff00aa"])).is_ok());
        assert!(validate(&light("rainbow-flow", &[])).is_ok());
        assert!(validate(&light("fixed", &[])).is_err());
        assert!(validate(&light("fixed", &["red"])).is_err());
        assert!(validate(&light("covering-marquee", &["ffffff"])).is_err());
        assert!(validate(&light("fixed", &["ff00aa; rm -rf ~"])).is_err());
        let mut bad = light("fixed", &["ffffff"]);
        bad.channel = "--help".into();
        assert!(validate(&bad).is_err());
    }
}
