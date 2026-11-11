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

/// The square (the circle's bounding box) to cut out of the source image,
/// in source pixels. `None` means "center, as large as fits".
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Crop {
    /// Top-left of the square, in source pixels. May be negative or run past the
    /// image: the circle can sit anywhere as long as its center is on the image.
    pub x: i32,
    pub y: i32,
    pub size: u32,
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
    /// Label color, "rrggbb".
    pub accent: String,
    /// "top" | "center" | "bottom"
    #[serde(default = "d_center")]
    pub position: String,
    /// "stacked" | "row"
    #[serde(default = "d_stacked")]
    pub layout: String,
    /// "small" | "medium" | "large"
    #[serde(default = "d_medium")]
    pub size: String,
    /// "none" | "shadow" | "soft" | "strong" — how the numbers stand out from the GIF.
    /// "shadow" draws a drop shadow with no background; soft/strong darken an area behind.
    #[serde(default = "d_shadow")]
    pub dim: String,
    /// Number color, "rrggbb".
    #[serde(default = "d_white")]
    pub number_color: String,
    #[serde(default = "d_true")]
    pub show_labels: bool,
    /// Keep every frame (smooth, uses the Kraken's slower upload path) instead of
    /// thinning the GIF to fit its ~2 MB fast image memory.
    #[serde(default = "d_true")]
    pub smooth: bool,
    #[serde(default)]
    pub crop: Option<Crop>,
}

fn d_center() -> String { "center".into() }
fn d_stacked() -> String { "stacked".into() }
fn d_medium() -> String { "medium".into() }
fn d_shadow() -> String { "shadow".into() }
fn d_white() -> String { "ffffff".into() }
fn d_true() -> bool { true }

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
            position: d_center(),
            layout: d_stacked(),
            size: d_medium(),
            dim: d_shadow(),
            number_color: d_white(),
            show_labels: true,
            smooth: true,
            crop: None,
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
    let is_hex = |h: &str| h.len() == 6 && h.chars().all(|ch| ch.is_ascii_hexdigit());
    if !is_hex(&c.accent) || !is_hex(&c.number_color) {
        return Err("Colors must be 6-digit hex values".into());
    }
    if !["top", "center", "bottom"].contains(&c.position.as_str())
        || !["stacked", "row"].contains(&c.layout.as_str())
        || !["small", "medium", "large"].contains(&c.size.as_str())
        || !["none", "shadow", "soft", "strong"].contains(&c.dim.as_str())
    {
        return Err("Unknown layout option".into());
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
    // A new name every time, so the UI (and every cache) sees a new file.
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let dst = lcd_dir().join(format!("background-{stamp}.{ext}"));
    std::fs::copy(&src, &dst).map_err(|e| e.to_string())?;
    Ok(dst.to_string_lossy().into_owned())
}

fn in_lcd_dir(path: &std::path::Path) -> bool {
    match (std::fs::canonicalize(path), std::fs::canonicalize(lcd_dir())) {
        (Ok(p), Ok(dir)) => p.starts_with(dir),
        _ => false,
    }
}

/// Delete a picked file the user cancelled (only inside Coolhub's LCD folder).
pub fn discard_image(path: &str) -> Result<(), String> {
    let p = PathBuf::from(path);
    if !in_lcd_dir(&p) {
        return Err("Only Coolhub's own LCD images can be removed".into());
    }
    std::fs::remove_file(p).map_err(|e| e.to_string())
}

/// Remove stored backgrounds other than the one in use.
pub fn cleanup_images(keep: Option<&str>) {
    // Without a known file to keep, delete nothing.
    let Some(keep) = keep.and_then(|k| std::fs::canonicalize(k).ok()) else { return };
    let keep = Some(keep);
    let Ok(entries) = std::fs::read_dir(lcd_dir()) else { return };
    for e in entries.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.starts_with("background") {
            continue;
        }
        if keep.as_ref() != std::fs::canonicalize(&path).ok().as_ref() {
            let _ = std::fs::remove_file(path);
        }
    }
}

// ---------- rendering ----------

pub struct Background {
    frames: Vec<(RgbaImage, Delay)>,
}

/// The crop square: centered and filling the short side by default. A custom
/// crop can be up to the long side (whole image inside the circle) and its
/// center is kept on the image; anything outside the image renders black.
pub fn crop_rect(w: u32, h: u32, crop: Option<Crop>) -> (i32, i32, u32) {
    match crop {
        Some(c) => {
            let side = c.size.clamp(16.min(w.max(h)), w.max(h));
            let half = side as i32 / 2;
            let cx = (c.x + half).clamp(0, w as i32);
            let cy = (c.y + half).clamp(0, h as i32);
            (cx - half, cy - half, side)
        }
        None => {
            let side = w.min(h);
            (((w - side) / 2) as i32, ((h - side) / 2) as i32, side)
        }
    }
}

fn square(img: DynamicImage, crop: Option<Crop>, dim: Option<&Dim>) -> RgbaImage {
    let (x, y, side) = crop_rect(img.width(), img.height(), crop);
    let mut canvas = RgbaImage::from_pixel(side, side, Rgba([0, 0, 0, 255]));
    image::imageops::overlay(&mut canvas, &img.to_rgba8(), -(x as i64), -(y as i64));
    let mut out = DynamicImage::ImageRgba8(canvas)
        .resize_exact(SIZE, SIZE, FilterType::Triangle)
        .to_rgba8();
    if let Some(d) = dim {
        d.apply(&mut out);
    }
    out
}

/// A feathered rounded rectangle darkened behind the numbers so they stay
/// readable on any GIF. Baked into the background once, not per refresh.
pub struct Dim {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    strength: f32,
}

const FEATHER: f32 = 70.0;

impl Dim {
    fn apply(&self, img: &mut RgbaImage) {
        for (x, y, p) in img.enumerate_pixels_mut() {
            let (x, y) = (x as f32, y as f32);
            let dx = (self.x0 - x).max(x - self.x1).max(0.0);
            let dy = (self.y0 - y).max(y - self.y1).max(0.0);
            let dist = (dx * dx + dy * dy).sqrt();
            if dist >= FEATHER {
                continue;
            }
            let t = dist / FEATHER; // 0 inside → 1 at the feather edge
            let k = self.strength + (1.0 - self.strength) * t * t;
            for i in 0..3 {
                p[i] = (p[i] as f32 * k) as u8;
            }
        }
    }
}

/// One temperature readout: number centered at (cx, cy), label beneath.
#[derive(Debug, Clone, Copy)]
pub struct Slot {
    pub cx: i32,
    pub cy: i32,
    pub big: f32,
    pub small: f32,
}

fn rows(cfg: &LcdConfig) -> Vec<&'static str> {
    [(cfg.show_cpu, "CPU"), (cfg.show_gpu, "GPU"), (cfg.show_liquid, "LIQUID")]
        .into_iter()
        .filter(|r| r.0)
        .map(|r| r.1)
        .collect()
}

/// Work out where each readout goes for the chosen position / layout / size.
pub fn layout(cfg: &LcdConfig, count: usize) -> Vec<Slot> {
    let n = count.clamp(1, 3);
    let scale = match cfg.size.as_str() {
        "small" => 0.72_f32,
        "large" => 1.25,
        _ => 1.0,
    };
    let label = if cfg.show_labels { 1.0 } else { 0.0 };
    let (big, gap_x, gap_y) = if cfg.layout == "row" {
        let big = [150.0, 105.0, 78.0][n - 1] * scale;
        (big, [0.0, 250.0, 175.0][n - 1] * scale.min(1.12), 0.0)
    } else {
        let big = [170.0, 120.0, 92.0][n - 1] * scale;
        (big, 0.0, big * (1.05 + 0.4 * label))
    };
    let small = (big * 0.34).max(22.0);
    let item_h = big * 0.82 + label * (small + 8.0);
    let block_h = item_h + gap_y * (n as f32 - 1.0);
    let c = SIZE as f32 / 2.0;
    let center_y = match cfg.position.as_str() {
        "top" => (110.0 + block_h / 2.0).min(c),
        "bottom" => (530.0 - block_h / 2.0).max(c),
        _ => c,
    };
    // cy is the number's center; shift up so number + label are centered as a block.
    let first_cy = center_y - block_h / 2.0 + big * 0.41;
    (0..n)
        .map(|i| {
            let offset = i as f32 - (n as f32 - 1.0) / 2.0;
            Slot {
                cx: (c + offset * gap_x) as i32,
                cy: (first_cy + i as f32 * gap_y) as i32,
                big,
                small,
            }
        })
        .collect()
}

pub fn dim_for(cfg: &LcdConfig) -> Option<Dim> {
    let strength = match cfg.dim.as_str() {
        "soft" => 0.55,
        "strong" => 0.35,
        _ => return None,
    };
    let slots = layout(cfg, rows(cfg).len());
    let pad = 10.0;
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for s in &slots {
        let half_w = s.big * 0.72;
        x0 = x0.min(s.cx as f32 - half_w);
        x1 = x1.max(s.cx as f32 + half_w);
        y0 = y0.min(s.cy as f32 - s.big * 0.45);
        let bottom = if cfg.show_labels { s.big * 0.5 + 8.0 + s.small } else { s.big * 0.45 };
        y1 = y1.max(s.cy as f32 + bottom);
    }
    Some(Dim { x0: x0 - pad, y0: y0 - pad, x1: x1 + pad, y1: y1 + pad, strength })
}

pub fn load_background(path: &str, cfg: &LcdConfig) -> Result<Background, String> {
    let dim = if cfg.mode == "overlay" { dim_for(cfg) } else { None };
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
                (square(DynamicImage::ImageRgba8(f.into_buffer()), cfg.crop, dim.as_ref()), delay)
            })
            .collect()
    } else {
        let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
        vec![(square(img, cfg.crop, dim.as_ref()), Delay::from_numer_denom_ms(1000, 1))]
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
    let v = u32::from_str_radix(h, 16).unwrap_or(0xffffff);
    Rgba([(v >> 16) as u8, (v >> 8) as u8, v as u8, 255])
}

fn draw_centered(img: &mut RgbaImage, font: &FontVec, size: f32, cx: i32, cy: i32, text: &str, color: Rgba<u8>, shadow: bool) {
    let scale = PxScale::from(size);
    let (w, h) = text_size(scale, font, text);
    let (x, y) = (cx - w as i32 / 2, cy - h as i32 / 2);
    if shadow {
        // A dark halo: offset copies around the text, strongest down-right.
        let d = (size / 28.0).round().max(2.0) as i32;
        let r = (d / 2).max(1);
        let halo = Rgba([0, 0, 0, 255]);
        for (ox, oy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            draw_text_mut(img, halo, x + ox * r, y + oy * r, scale, font, text);
        }
        draw_text_mut(img, halo, x + d, y + d, scale, font, text);
    }
    draw_text_mut(img, color, x, y, scale, font, text);
}

fn overlay(frame: &mut RgbaImage, font: &FontVec, cfg: &LcdConfig, t: Temps) {
    let accent = hex(&cfg.accent);
    let number = hex(&cfg.number_color);
    let labels = rows(cfg);
    let slots = layout(cfg, labels.len());
    for (label, slot) in labels.iter().zip(slots) {
        let value = match *label {
            "CPU" => t.cpu,
            "GPU" => t.gpu,
            _ => t.liquid,
        };
        let num = value.map(|v| format!("{}°", v.round() as i64)).unwrap_or_else(|| "--".into());
        let shadow = cfg.dim == "shadow";
        draw_centered(frame, font, slot.big, slot.cx, slot.cy, &num, number, shadow);
        if cfg.show_labels {
            let ly = slot.cy + (slot.big * 0.5) as i32 + 6 + (slot.small * 0.5) as i32;
            draw_centered(frame, font, slot.small, slot.cx, ly, label, accent, shadow);
        }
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
            if cfg.mode == "overlay" {
                overlay(&mut f, font, cfg, t);
            }
            enc.encode_frame(Frame::from_parts(f, 0, 0, *delay)).map_err(|e| e.to_string())?;
        }
    }
    Ok(buf)
}

/// The Kraken's fast image memory is ~2 MB; bigger GIFs take liquidctl's slower
/// upload path (normal for GIFs). "Fit" mode stays comfortably under it.
pub const FIT_BUDGET: usize = 1_500_000;
/// Smooth mode keeps frames unless the GIF gets unreasonably large
/// (the Kraken accepts up to ~24 MB; uploads get slow long before that).
pub const SMOOTH_BUDGET: usize = 8_000_000;

impl Background {
    /// Drop every other frame, doubling delays so playback speed stays the same.
    fn thin(&mut self) {
        let frames = std::mem::take(&mut self.frames);
        self.frames = frames
            .chunks(2)
            .map(|pair| {
                let ms: u32 = pair
                    .iter()
                    .map(|(_, d)| {
                        let (n, dd) = d.numer_denom_ms();
                        n / dd.max(1)
                    })
                    .sum();
                (pair[0].0.clone(), Delay::from_numer_denom_ms(ms.max(20), 1))
            })
            .collect();
    }
}

/// Thin the background until a rendered GIF fits in the Kraken's memory.
/// Returns the final GIF so callers can use it straight away.
pub fn fit_to_budget(bg: &mut Background, font: &FontVec, cfg: &LcdConfig, t: Temps) -> Result<Vec<u8>, String> {
    loop {
        let gif = render_gif(bg, font, cfg, t)?;
        let budget = if cfg.smooth { SMOOTH_BUDGET } else { FIT_BUDGET };
        if gif.len() <= budget || bg.frames.len() <= 1 {
            return Ok(gif);
        }
        bg.thin();
    }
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

/// What to send for "GIF / image" mode: the cropped GIF (all frames, no temps)
/// or the cropped still image as PNG.
pub fn render_image_mode(cfg: &LcdConfig) -> Result<(Vec<u8>, &'static str), String> {
    let path = cfg.image.as_deref().ok_or("Pick a GIF or image first")?;
    let mut bg = load_background(path, cfg)?;
    let font = load_font()?;
    if path.to_lowercase().ends_with(".gif") {
        Ok((fit_to_budget(&mut bg, &font, cfg, Temps::default())?, "image/gif"))
    } else {
        Ok((render_preview(&bg, &font, cfg, Temps::default())?, "image/png"))
    }
}

/// The stored source file as a data URL, for the crop editor.
pub fn source_data_url(path: &str) -> Result<String, String> {
    use base64::Engine;
    let p = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
    let dir = std::fs::canonicalize(lcd_dir()).map_err(|e| e.to_string())?;
    if !p.starts_with(&dir) {
        return Err("Only Coolhub's own LCD images can be opened".into());
    }
    let bytes = std::fs::read(&p).map_err(|e| e.to_string())?;
    Ok(format!(
        "data:{};base64,{}",
        mime_for(path),
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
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
    let cfg_bg = cfg.clone();
    let prepared = tokio::task::spawn_blocking(move || -> Result<_, String> {
        Ok((Arc::new(load_background(&path, &cfg_bg)?), Arc::new(load_font()?)))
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
    // Fit the GIF to the Kraken's memory once, up front.
    let mut bg = match Arc::try_unwrap(bg) {
        Ok(b) => b,
        Err(_) => return,
    };
    let first_temps = read_temps(&http).await.unwrap_or_default();
    let (bg, first_gif) = {
        let (font2, cfg2) = (font.clone(), cfg.clone());
        match tokio::task::spawn_blocking(move || {
            let gif = fit_to_budget(&mut bg, &font2, &cfg2, first_temps);
            (bg, gif)
        })
        .await
        {
            Ok((bg, Ok(gif))) => (Arc::new(bg), gif),
            Ok((_, Err(e))) => {
                eprintln!("coolhub lcd: {e}");
                return;
            }
            Err(e) => {
                eprintln!("coolhub lcd: {e}");
                return;
            }
        }
    };

    let mut shown: Option<Temps> = None;
    let mut shown_at = std::time::Instant::now();
    if upload(&http, &cfg, first_gif, "image/gif", false).await.is_ok() {
        shown = Some(first_temps);
    }

    loop {
        tokio::time::sleep(Duration::from_secs(cfg.interval_secs)).await;
        let t = match read_temps(&http).await {
            Ok(t) => t,
            Err(e) => {
                eprintln!("coolhub lcd: {e}");
                continue;
            }
        };
        if !needs_refresh(&cfg, shown, t, shown_at.elapsed()) {
            continue;
        }
        let (bg2, font2, cfg2) = (bg.clone(), font.clone(), cfg.clone());
        match tokio::task::spawn_blocking(move || render_gif(&bg2, &font2, &cfg2, t)).await {
            Ok(Ok(bytes)) => match upload(&http, &cfg, bytes, "image/gif", false).await {
                Ok(()) => {
                    shown = Some(t);
                    shown_at = std::time::Instant::now();
                }
                Err(e) => eprintln!("coolhub lcd: {e}"),
            },
            Ok(Err(e)) => eprintln!("coolhub lcd: {e}"),
            Err(e) => eprintln!("coolhub lcd: {e}"),
        }
    }
}

/// Re-upload only for real changes: a shown number moved by 2 °C or more, or
/// it has been 30 s and something differs at all. Each upload rewrites the
/// Kraken's image memory, so small CPU flickers shouldn't trigger one.
pub fn needs_refresh(cfg: &LcdConfig, shown: Option<Temps>, now: Temps, age: Duration) -> bool {
    let Some(old) = shown else { return true };
    let pairs = [
        (cfg.show_cpu, old.cpu, now.cpu),
        (cfg.show_gpu, old.gpu, now.gpu),
        (cfg.show_liquid, old.liquid, now.liquid),
    ];
    let mut differs = false;
    for (on, a, b) in pairs {
        if !on {
            continue;
        }
        match (a, b) {
            (Some(a), Some(b)) => {
                let (a, b) = (a.round(), b.round());
                if (a - b).abs() >= 2.0 {
                    return true;
                }
                differs |= a != b;
            }
            (None, None) => {}
            _ => return true,
        }
    }
    differs && age >= Duration::from_secs(30)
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

    #[test]
    fn crop_is_clamped() {
        assert_eq!(crop_rect(400, 240, None), (80, 0, 240));
        assert_eq!(crop_rect(400, 240, Some(Crop { x: 10, y: 20, size: 100 })), (10, 20, 100));
        // up to the long side: the whole wide image fits inside the circle
        assert_eq!(crop_rect(400, 240, Some(Crop { x: 0, y: -80, size: 400 })), (0, -80, 400));
        assert_eq!(crop_rect(400, 240, Some(Crop { x: 0, y: 0, size: 999 })), (0, 0, 400));
        // circle may hang over the edge, but its center stays on the image
        assert_eq!(crop_rect(400, 240, Some(Crop { x: -30, y: 0, size: 100 })), (-30, 0, 100));
        assert_eq!(crop_rect(400, 240, Some(Crop { x: -500, y: 900, size: 100 })), (-50, 190, 100));
        assert_eq!(crop_rect(400, 240, Some(Crop { x: 0, y: 0, size: 1 })), (0, 0, 16));
    }

    #[test]
    fn crop_outside_image_is_black() {
        let img = DynamicImage::ImageRgba8(RgbaImage::from_pixel(100, 200, Rgba([255, 0, 0, 255])));
        // tall image, circle = long side: left and right quarters are outside the image
        let out = square(img, Some(Crop { x: -50, y: 0, size: 200 }), None);
        assert_eq!(out.get_pixel(5, 320).0, [0, 0, 0, 255]);
        assert_eq!(out.get_pixel(320, 320).0, [255, 0, 0, 255]);
    }

    #[test]
    fn refresh_hysteresis() {
        let cfg = LcdConfig { show_liquid: true, ..Default::default() };
        let t = |c: f64, g: f64, l: f64| Temps { cpu: Some(c), gpu: Some(g), liquid: Some(l) };
        let s = Duration::from_secs;
        assert!(needs_refresh(&cfg, None, t(50.0, 45.0, 33.0), s(0)));
        // 1 °C flicker: wait for the 30 s staleness limit
        assert!(!needs_refresh(&cfg, Some(t(50.0, 45.0, 33.0)), t(51.0, 45.0, 33.0), s(5)));
        assert!(needs_refresh(&cfg, Some(t(50.0, 45.0, 33.0)), t(51.0, 45.0, 33.0), s(31)));
        // 2 °C jump: right away
        assert!(needs_refresh(&cfg, Some(t(50.0, 45.0, 33.0)), t(52.0, 45.0, 33.0), s(5)));
        // nothing changed: never
        assert!(!needs_refresh(&cfg, Some(t(50.2, 45.0, 33.0)), t(49.8, 45.0, 33.0), s(300)));
        // hidden sensors don't count
        let cpu_only = LcdConfig { show_gpu: false, ..Default::default() };
        assert!(!needs_refresh(&cpu_only, Some(t(50.0, 45.0, 33.0)), t(50.0, 60.0, 33.0), s(5)));
    }

    #[test]
    fn thinning_keeps_speed() {
        let frames = (0..5)
            .map(|_| (RgbaImage::new(4, 4), Delay::from_numer_denom_ms(50, 1)))
            .collect();
        let mut bg = Background { frames };
        bg.thin();
        assert_eq!(bg.frames.len(), 3);
        let total: u32 = bg.frames.iter().map(|(_, d)| d.numer_denom_ms().0).sum();
        assert_eq!(total, 250);
    }

    #[test]
    fn layouts_stay_on_screen() {
        for position in ["top", "center", "bottom"] {
            for layout_kind in ["stacked", "row"] {
                for size in ["small", "medium", "large"] {
                    for n in 1..=3 {
                        let cfg = LcdConfig {
                            position: position.into(),
                            layout: layout_kind.into(),
                            size: size.into(),
                            ..Default::default()
                        };
                        for s in layout(&cfg, n) {
                            // number fully inside the round screen (radius 320)
                            let r = (((s.cx - 320).pow(2) + (s.cy - 320).pow(2)) as f32).sqrt();
                            assert!(r + s.big * 0.5 < 330.0, "{position} {layout_kind} {size} n={n}: {s:?}");
                        }
                        let _ = dim_for(&cfg);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod dump {
    use super::*;

    /// Writes preview PNGs for eyeballing layouts:
    /// COOLHUB_DUMP=/some/dir cargo test dump_previews -- --ignored
    #[test]
    #[ignore]
    fn dump_previews() {
        let dir = std::env::var("COOLHUB_DUMP").expect("set COOLHUB_DUMP");
        let bgpath = format!("{}/.config/coolhub/lcd/background.gif", std::env::var("HOME").unwrap());
        let font = load_font().unwrap();
        let t = Temps { cpu: Some(53.0), gpu: Some(45.0), liquid: Some(33.0) };
        let combos = [
            ("center", "stacked", "medium", "none", true),
            ("center", "stacked", "medium", "shadow", true),
            ("center", "stacked", "medium", "soft", true),
            ("bottom", "row", "medium", "shadow", true),
            ("top", "row", "small", "shadow", true),
        ];
        for (i, (position, layout, size, dim, labels)) in combos.iter().enumerate() {
            let cfg = LcdConfig {
                mode: "overlay".into(),
                show_liquid: true,
                position: position.to_string(),
                layout: layout.to_string(),
                size: size.to_string(),
                dim: dim.to_string(),
                show_labels: *labels,
                ..Default::default()
            };
            let bg = load_background(&bgpath, &cfg).unwrap();
            let png = render_preview(&bg, &font, &cfg, t).unwrap();
            std::fs::write(format!("{dir}/{i}-{position}-{layout}-{dim}.png"), png).unwrap();
        }
    }
}

#[cfg(test)]
mod timing {
    use super::*;

    /// cargo test --release preview_timing -- --ignored --nocapture
    #[test]
    #[ignore]
    fn preview_timing() {
        let path = format!("{}/.config/coolhub/lcd/background.gif", std::env::var("HOME").unwrap());
        let cfg = LcdConfig { mode: "overlay".into(), image: Some(path.clone()), show_liquid: true, ..Default::default() };
        let t0 = std::time::Instant::now();
        let bg = load_background(&path, &cfg).unwrap();
        let font = load_font().unwrap();
        let t1 = t0.elapsed();
        let mut bg = bg;
        let gif = fit_to_budget(&mut bg, &font, &cfg, Temps { cpu: Some(50.0), gpu: Some(45.0), liquid: Some(33.0) }).unwrap();
        println!("frames={} load={:?} render={:?} size={}KB", bg.frames.len(), t1, t0.elapsed() - t1, gif.len() / 1024);
    }
}

