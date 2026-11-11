//! Kraken LCD: built-in CoolerControl modes, plain GIF/image upload, and the
//! Coolhub "GIF + live temps" overlay, which re-renders the GIF with current
//! CPU / GPU / liquid temperatures and uploads it every few seconds.

use ab_glyph::{FontVec, PxScale};
use image::{
    codecs::gif::{GifDecoder, GifEncoder, Repeat},
    imageops::FilterType,
    AnimationDecoder, Delay, DynamicImage, Frame, ImageFormat, Rgba, RgbaImage,
};
use imageproc::drawing::{draw_text_mut, text_size};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{io::Cursor, path::PathBuf, sync::Arc, time::Duration};

const SIZE: u32 = 640;
const MAX_FRAMES: usize = 40;
const FONT: &str = "/usr/share/fonts/noto/NotoSans-Bold.ttf";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TempSource {
    pub device_uid: String,
    pub temp_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LcdConfig {
    /// "liquid" | "temp" | "image" | "overlay"
    pub mode: String,
    pub brightness: u8,
    /// Rotation the viewer sees (0 = upright), after mount correction.
    pub orientation: u16,
    /// How the pump head is physically turned. Picked once so that
    /// `orientation: 0` looks upright on this machine.
    #[serde(default)]
    pub mount_rotation: u16,
    pub temp_source: Option<TempSource>,
    /// Stored copy of the user's GIF/image (inside ~/.config/coolhub/lcd/).
    pub image: Option<String>,
    pub show_cpu: bool,
    pub show_gpu: bool,
    pub show_liquid: bool,
    pub interval_secs: u64,
    pub accent: String, // "rrggbb"
}

impl Default for LcdConfig {
    fn default() -> Self {
        Self {
            mode: "liquid".into(),
            brightness: 80,
            orientation: 0,
            mount_rotation: 0,
            temp_source: None,
            image: None,
            show_cpu: true,
            show_gpu: true,
            show_liquid: false,
            interval_secs: 5,
            accent: "c4b5fd".into(),
        }
    }
}

pub fn validate(c: &LcdConfig) -> Result<(), String> {
    if !["liquid", "temp", "image", "overlay"].contains(&c.mode.as_str()) {
        return Err(format!("Unknown LCD mode {}", c.mode));
    }
    if c.brightness > 100 {
        return Err("Brightness must be 0–100".into());
    }
    if ![0, 90, 180, 270].contains(&c.orientation) || ![0, 90, 180, 270].contains(&c.mount_rotation) {
        return Err("Rotation must be 0, 90, 180 or 270".into());
    }
    if !(3..=120).contains(&c.interval_secs) {
        return Err("Refresh interval must be 3–120 seconds".into());
    }
    if c.accent.len() != 6 || !c.accent.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err("Accent must be a 6-digit hex color".into());
    }
    if c.mode == "temp" && c.temp_source.is_none() {
        return Err("Pick a temperature to show".into());
    }
    if (c.mode == "image" || c.mode == "overlay") && c.image.is_none() {
        return Err("Pick a GIF or image first".into());
    }
    if c.mode == "overlay" && !(c.show_cpu || c.show_gpu || c.show_liquid) {
        return Err("Show at least one temperature".into());
    }
    Ok(())
}

/// The orientation CoolerControl should apply so the viewer sees `orientation`.
pub fn device_orientation(c: &LcdConfig) -> u16 {
    (c.orientation + 360 - c.mount_rotation) % 360
}

pub fn lcd_dir() -> PathBuf {
    crate::config_dir().join("lcd")
}

/// Copy the picked file into Coolhub's own folder so it survives the original moving.
pub fn store_image(src: &str) -> Result<String, String> {
    let src = PathBuf::from(src);
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .filter(|e| ["gif", "png", "jpg", "jpeg"].contains(&e.as_str()))
        .ok_or("Pick a .gif, .png or .jpg file")?;
    let meta = std::fs::metadata(&src).map_err(|e| e.to_string())?;
    if meta.len() > 20 * 1024 * 1024 {
        return Err("That file is over 20 MB — pick a smaller one".into());
    }
    std::fs::create_dir_all(lcd_dir()).map_err(|e| e.to_string())?;
    let dst = lcd_dir().join(format!("background.{ext}"));
    std::fs::copy(&src, &dst).map_err(|e| e.to_string())?;
    Ok(dst.to_string_lossy().into_owned())
}

// ---------- rendering ----------

pub struct Background {
    frames: Vec<(RgbaImage, Delay)>,
}

fn square(img: DynamicImage) -> RgbaImage {
    let (w, h) = (img.width(), img.height());
    let side = w.min(h);
    let cropped = img.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    let mut out = cropped.resize_exact(SIZE, SIZE, FilterType::Triangle).to_rgba8();
    darken_center(&mut out);
    out
}

/// Darken a disc in the middle so white numbers stay readable on any GIF.
fn darken_center(img: &mut RgbaImage) {
    let c = SIZE as f32 / 2.0;
    for (x, y, p) in img.enumerate_pixels_mut() {
        let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt() / c;
        let k = if d < 0.62 { 0.45 } else if d < 0.78 { 0.45 + (d - 0.62) / 0.16 * 0.55 } else { 1.0 };
        for i in 0..3 {
            p[i] = (p[i] as f32 * k) as u8;
        }
    }
}

pub fn load_background(path: &str) -> Result<Background, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Can't read {path}: {e}"))?;
    let is_gif = path.to_lowercase().ends_with(".gif");
    let frames = if is_gif {
        let dec = GifDecoder::new(Cursor::new(&bytes)).map_err(|e| e.to_string())?;
        let all: Vec<Frame> = dec.into_frames().collect_frames().map_err(|e| e.to_string())?;
        if all.is_empty() {
            return Err("That GIF has no frames".into());
        }
        // Keep at most MAX_FRAMES, stretching delays so the speed stays the same.
        let step = all.len().div_ceil(MAX_FRAMES);
        all.into_iter()
            .step_by(step)
            .map(|f| {
                let (n, d) = f.delay().numer_denom_ms();
                let ms = (n as f32 / d.max(1) as f32 * step as f32).max(20.0);
                let delay = Delay::from_numer_denom_ms(ms as u32, 1);
                (square(DynamicImage::ImageRgba8(f.into_buffer())), delay)
            })
            .collect()
    } else {
        let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
        vec![(square(img), Delay::from_numer_denom_ms(1000, 1))]
    };
    Ok(Background { frames })
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Temps {
    pub cpu: Option<f64>,
    pub gpu: Option<f64>,
    pub liquid: Option<f64>,
}

fn hex(h: &str) -> Rgba<u8> {
    let v = u32::from_str_radix(h, 16).unwrap_or(0xc4b5fd);
    Rgba([(v >> 16) as u8, (v >> 8) as u8, v as u8, 255])
}

fn draw_centered(img: &mut RgbaImage, font: &FontVec, size: f32, cy: i32, text: &str, color: Rgba<u8>) {
    let scale = PxScale::from(size);
    let (w, h) = text_size(scale, font, text);
    draw_text_mut(img, color, (SIZE as i32 - w as i32) / 2, cy - h as i32 / 2, scale, font, text);
}

fn overlay(frame: &mut RgbaImage, font: &FontVec, cfg: &LcdConfig, t: Temps) {
    let accent = hex(&cfg.accent);
    let white = Rgba([255, 255, 255, 255]);
    let rows: Vec<(&str, Option<f64>)> = [
        (cfg.show_cpu, "CPU", t.cpu),
        (cfg.show_gpu, "GPU", t.gpu),
        (cfg.show_liquid, "LIQUID", t.liquid),
    ]
    .into_iter()
    .filter(|r| r.0)
    .map(|r| (r.1, r.2))
    .collect();
    let (big, small, gap) = match rows.len() {
        1 => (170.0, 44.0, 0),
        2 => (120.0, 34.0, 175),
        _ => (92.0, 28.0, 140),
    };
    let total = gap * (rows.len() as i32 - 1);
    let start = SIZE as i32 / 2 - total / 2 - 12;
    for (i, (label, value)) in rows.iter().enumerate() {
        let cy = start + gap * i as i32;
        let num = value.map(|v| format!("{}°", v.round() as i64)).unwrap_or_else(|| "--".into());
        draw_centered(frame, font, big, cy, &num, white);
        draw_centered(frame, font, small, cy + (big * 0.5) as i32 + 6, label, accent);
    }
}

pub fn load_font() -> Result<FontVec, String> {
    let data = std::fs::read(FONT).map_err(|_| format!("Font not found at {FONT}"))?;
    FontVec::try_from_vec(data).map_err(|e| e.to_string())
}

/// Render the background with temps drawn on every frame, as GIF bytes.
pub fn render_gif(bg: &Background, font: &FontVec, cfg: &LcdConfig, t: Temps) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    {
        let mut enc = GifEncoder::new_with_speed(&mut buf, 30);
        enc.set_repeat(Repeat::Infinite).map_err(|e| e.to_string())?;
        for (img, delay) in &bg.frames {
            let mut f = img.clone();
            overlay(&mut f, font, cfg, t);
            enc.encode_frame(Frame::from_parts(f, 0, 0, *delay)).map_err(|e| e.to_string())?;
        }
    }
    Ok(buf)
}

/// First frame with temps as a PNG, for the preview in the UI.
pub fn render_preview(bg: &Background, font: &FontVec, cfg: &LcdConfig, t: Temps) -> Result<Vec<u8>, String> {
    let mut f = bg.frames[0].0.clone();
    if cfg.mode == "overlay" {
        overlay(&mut f, font, cfg, t);
    }
    let mut buf = Vec::new();
    DynamicImage::ImageRgba8(f)
        .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

// ---------- CoolerControl calls ----------

pub async fn kraken_uid(http: &reqwest::Client) -> Result<String, String> {
    let devices = crate::request(http, "GET", "/devices", None).await?;
    devices["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|d| d["name"].as_str().unwrap_or_default().contains("Kraken"))
        .and_then(|d| d["uid"].as_str().map(String::from))
        .ok_or_else(|| "Kraken not found in CoolerControl".into())
}

/// Current CPU, GPU and liquid temperatures from CoolerControl.
pub async fn read_temps(http: &reqwest::Client) -> Result<Temps, String> {
    let devices = crate::request(http, "GET", "/devices", None).await?;
    let status = crate::request(http, "POST", "/status", Some(json!({}))).await?;
    let list = devices["devices"].as_array().cloned().unwrap_or_default();
    let uid_of = |pred: &dyn Fn(&Value) -> bool| {
        list.iter().find(|d| pred(d)).and_then(|d| d["uid"].as_str().map(String::from))
    };
    let cpu = uid_of(&|d| d["type"] == "CPU");
    let gpu = uid_of(&|d| d["type"] == "GPU");
    let kraken = uid_of(&|d| d["name"].as_str().unwrap_or_default().contains("Kraken"));
    let temp = |uid: &Option<String>, name: Option<&str>| -> Option<f64> {
        let uid = uid.as_ref()?;
        let dev = status["devices"].as_array()?.iter().find(|d| d["uid"] == uid.as_str())?;
        let last = dev["status_history"].as_array()?.last()?;
        let temps = last["temps"].as_array()?;
        let t = match name {
            Some(n) => temps.iter().find(|t| t["name"] == n)?,
            None => temps.first()?,
        };
        t["temp"].as_f64()
    };
    Ok(Temps {
        cpu: temp(&cpu, Some("temp1")).or_else(|| temp(&cpu, None)),
        gpu: temp(&gpu, Some("GPU Temp")),
        liquid: temp(&kraken, Some("liquid")),
    })
}

pub async fn upload(http: &reqwest::Client, cfg: &LcdConfig, bytes: Vec<u8>, mime: &str, log: bool) -> Result<(), String> {
    let uid = kraken_uid(http).await?;
    let ext = if mime == "image/gif" { "gif" } else if mime == "image/png" { "png" } else { "jpg" };
    let part = reqwest::multipart::Part::bytes(bytes)
        .file_name(format!("coolhub.{ext}"))
        .mime_str(mime)
        .map_err(|e| e.to_string())?;
    let form = reqwest::multipart::Form::new()
        .text("mode", "image")
        .text("brightness", cfg.brightness.to_string())
        .text("orientation", device_orientation(cfg).to_string())
        .part("images[]", part);
    let url = format!("{}/devices/{uid}/settings/lcd/lcd/images?log={log}", crate::API);
    let resp = http
        .put(url)
        .bearer_auth(crate::token()?)
        .multipart(form)
        .send()
        .await
        .map_err(|e| format!("CoolerControl is not reachable: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("LCD upload failed: {}", resp.text().await.unwrap_or_default()));
    }
    Ok(())
}

/// Built-in CoolerControl LCD modes (no upload needed).
pub async fn set_builtin(http: &reqwest::Client, cfg: &LcdConfig) -> Result<(), String> {
    let uid = kraken_uid(http).await?;
    let mut body = json!({
        "mode": cfg.mode,
        "brightness": cfg.brightness,
        "orientation": device_orientation(cfg),
        "colors": [],
    });
    if cfg.mode == "temp" {
        body["temp_source"] = serde_json::to_value(&cfg.temp_source).unwrap();
    }
    crate::request(http, "PUT", &format!("/devices/{uid}/settings/lcd/lcd"), Some(body))
        .await
        .map(|_| ())
}

pub fn mime_for(path: &str) -> &'static str {
    let p = path.to_lowercase();
    if p.ends_with(".gif") {
        "image/gif"
    } else if p.ends_with(".png") {
        "image/png"
    } else {
        "image/jpeg"
    }
}

/// The overlay loop: render + upload whenever the shown temps change, at most
/// once per `interval_secs`. Runs until aborted.
pub async fn run_overlay(http: reqwest::Client, cfg: LcdConfig) {
    let path = cfg.image.clone().unwrap_or_default();
    let prepared = tokio::task::spawn_blocking(move || -> Result<_, String> {
        Ok((Arc::new(load_background(&path)?), Arc::new(load_font()?)))
    })
    .await;
    let (bg, font) = match prepared {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => {
            eprintln!("coolhub lcd: {e}");
            return;
        }
        Err(e) => {
            eprintln!("coolhub lcd: {e}");
            return;
        }
    };
    let mut last: Option<(Option<i64>, Option<i64>, Option<i64>)> = None;
    loop {
        match read_temps(&http).await {
            Ok(t) => {
                let shown = (
                    t.cpu.map(|v| v.round() as i64),
                    t.gpu.map(|v| v.round() as i64),
                    t.liquid.map(|v| v.round() as i64),
                );
                if last != Some(shown) {
                    let (bg2, font2, cfg2) = (bg.clone(), font.clone(), cfg.clone());
                    let gif = tokio::task::spawn_blocking(move || render_gif(&bg2, &font2, &cfg2, t)).await;
                    match gif {
                        Ok(Ok(bytes)) => match upload(&http, &cfg, bytes, "image/gif", false).await {
                            Ok(()) => last = Some(shown),
                            Err(e) => eprintln!("coolhub lcd: {e}"),
                        },
                        Ok(Err(e)) => eprintln!("coolhub lcd: {e}"),
                        Err(e) => eprintln!("coolhub lcd: {e}"),
                    }
                }
            }
            Err(e) => eprintln!("coolhub lcd: {e}"),
        }
        tokio::time::sleep(Duration::from_secs(cfg.interval_secs)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_validation() {
        let mut c = LcdConfig::default();
        assert!(validate(&c).is_ok());
        c.mode = "overlay".into();
        assert!(validate(&c).is_err()); // no image yet
        c.image = Some("/x.gif".into());
        assert!(validate(&c).is_ok());
        c.interval_secs = 1;
        assert!(validate(&c).is_err());
        c.interval_secs = 5;
        c.orientation = 45;
        assert!(validate(&c).is_err());
        c.orientation = 0;
        c.mount_rotation = 90;
        assert!(validate(&c).is_ok());
        assert_eq!(device_orientation(&c), 270);
        c.orientation = 90;
        assert_eq!(device_orientation(&c), 0);
    }

    #[test]
    fn renders_overlay_gif() {
        let Ok(font) = load_font() else { return };
        let frames = (0..3)
            .map(|i| (RgbaImage::from_pixel(SIZE, SIZE, Rgba([i * 60, 40, 90, 255])), Delay::from_numer_denom_ms(50, 1)))
            .collect();
        let bg = Background { frames };
        let cfg = LcdConfig { mode: "overlay".into(), show_liquid: true, ..Default::default() };
        let t = Temps { cpu: Some(51.4), gpu: Some(42.0), liquid: Some(33.6) };
        let gif = render_gif(&bg, &font, &cfg, t).unwrap();
        assert!(gif.starts_with(b"GIF89a"));
        let png = render_preview(&bg, &font, &cfg, t).unwrap();
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
    }
}
