//! Coolhub backend: a small, safety-checked bridge to the CoolerControl daemon,
//! plus the tray icon. The UI never sees the access token.

mod lcd;
mod rgb;

use base64::Engine;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::{path::PathBuf, time::Duration};
use tauri::async_runtime::JoinHandle;
use tokio::sync::Mutex;
use tauri::{
    menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, State, WindowEvent, Wry,
};

pub(crate) const API: &str = "http://127.0.0.1:11987";
const TRAY_ID: &str = "coolhub-tray";

/// Write requests may only touch cooling settings. Everything else
/// (daemon settings, tokens, plugins, overclocking) is read-only from Coolhub.
const WRITE_PREFIXES: &[&str] = &["/profiles", "/functions", "/devices/", "/modes"];

struct Cc {
    http: reqwest::Client,
    /// The running "GIF + temps" LCD loop, if any.
    lcd_task: Mutex<Option<JoinHandle<()>>>,
    /// liquidctl calls must not overlap.
    rgb_lock: Mutex<()>,
}

pub(crate) fn config_dir() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config/coolhub")
}

fn load_json<T: DeserializeOwned + Default>(name: &str) -> T {
    std::fs::read_to_string(config_dir().join(name))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_json<T: Serialize>(name: &str, value: &T) -> Result<(), String> {
    std::fs::create_dir_all(config_dir()).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(config_dir().join(name), text).map_err(|e| e.to_string())
}

pub(crate) fn token() -> Result<String, String> {
    let home = std::env::var("HOME").map_err(|_| "HOME is not set".to_string())?;
    let path = format!("{home}/.config/coolhub/token");
    let token = std::fs::read_to_string(&path)
        .map_err(|_| format!("No CoolerControl access token found at {path}"))?;
    Ok(token.trim().to_string())
}

fn allowed(method: &str, path: &str) -> bool {
    if !path.starts_with('/') || path.contains("..") {
        return false;
    }
    match method {
        "GET" => true,
        "POST" if path == "/status" => true,
        "POST" | "PUT" | "DELETE" => WRITE_PREFIXES.iter().any(|p| path.starts_with(p)),
        _ => false,
    }
}

pub(crate) async fn request(
    http: &reqwest::Client,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Result<Value, String> {
    if !allowed(method, path) {
        return Err(format!("Blocked by Coolhub safety rules: {method} {path}"));
    }
    let m = reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?;
    let mut req = http.request(m, format!("{API}{path}")).bearer_auth(token()?);
    if let Some(b) = body {
        req = req.json(&b);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("CoolerControl is not reachable: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("CoolerControl returned {}: {}", status.as_u16(), text.trim()));
    }
    if text.trim().is_empty() {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
}

/// Generic CoolerControl API call from the UI.
#[tauri::command]
async fn cc(
    state: State<'_, Cc>,
    method: String,
    path: String,
    body: Option<Value>,
) -> Result<Value, String> {
    request(&state.http, &method.to_uppercase(), &path, body).await
}

// ---------- lighting ----------

#[tauri::command]
async fn rgb_init(state: State<'_, Cc>) -> Result<Vec<rgb::Accessory>, String> {
    let _guard = state.rgb_lock.lock().await;
    rgb::initialize().await
}

#[tauri::command]
fn rgb_get() -> rgb::LightingConfig {
    load_json("lighting.json")
}

#[tauri::command]
async fn rgb_apply(state: State<'_, Cc>, config: rgb::LightingConfig) -> Result<(), String> {
    let _guard = state.rgb_lock.lock().await;
    rgb::apply(&config).await?;
    save_json("lighting.json", &config)
}

// ---------- LCD ----------

#[tauri::command]
fn lcd_get() -> lcd::LcdConfig {
    load_json("lcd.json")
}

#[tauri::command]
fn lcd_store_image(path: String) -> Result<String, String> {
    lcd::store_image(&path)
}

#[tauri::command]
fn lcd_discard_image(path: String) -> Result<(), String> {
    lcd::discard_image(&path)
}

#[tauri::command]
async fn lcd_source(path: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || lcd::source_data_url(&path))
        .await
        .map_err(|e| e.to_string())?
}

/// Data URL showing what the LCD will look like (image/overlay modes):
/// the same animated GIF the Kraken gets, or a PNG for still images.
#[tauri::command]
async fn lcd_preview(state: State<'_, Cc>, config: lcd::LcdConfig) -> Result<String, String> {
    let path = config.image.clone().ok_or("No image picked")?;
    let temps = lcd::read_temps(&state.http).await.unwrap_or_default();
    let is_gif = path.to_lowercase().ends_with(".gif");
    let bytes = tokio::task::spawn_blocking(move || {
        let mut bg = lcd::load_background(&path, &config)?;
        let font = lcd::load_font()?;
        if is_gif {
            // Same frame thinning the Kraken gets, so the preview is honest.
            lcd::fit_to_budget(&mut bg, &font, &config, temps)
        } else {
            lcd::render_preview(&bg, &font, &config, temps)
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    let mime = if is_gif { "image/gif" } else { "image/png" };
    Ok(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

async fn stop_overlay(state: &Cc) {
    if let Some(task) = state.lcd_task.lock().await.take() {
        task.abort();
    }
}

async fn apply_lcd(state: &Cc, config: &lcd::LcdConfig) -> Result<(), String> {
    lcd::validate(config)?;
    stop_overlay(state).await;
    match config.mode.as_str() {
        "liquid" | "temp" => lcd::set_builtin(&state.http, config).await?,
        "image" => {
            // Render ourselves so the chosen crop is used (CoolerControl would center-crop).
            let cfg = config.clone();
            let (bytes, mime) = tokio::task::spawn_blocking(move || lcd::render_image_mode(&cfg))
                .await
                .map_err(|e| e.to_string())??;
            lcd::upload(&state.http, config, bytes, mime, true).await?;
        }
        _ => {
            let task = tauri::async_runtime::spawn(lcd::run_overlay(state.http.clone(), config.clone()));
            *state.lcd_task.lock().await = Some(task);
        }
    }
    Ok(())
}

#[tauri::command]
async fn lcd_apply(state: State<'_, Cc>, config: lcd::LcdConfig) -> Result<(), String> {
    apply_lcd(&state, &config).await?;
    save_json("lcd.json", &config)?;
    lcd::cleanup_images(config.image.as_deref());
    Ok(())
}

#[derive(Deserialize)]
struct Preset {
    uid: String,
    name: String,
}

/// Rebuild the tray menu with the current presets (CoolerControl modes).
#[tauri::command]
fn set_tray_presets(app: AppHandle, presets: Vec<Preset>, active: Option<String>) -> Result<(), String> {
    let menu = build_menu(&app, &presets, active.as_deref()).map_err(|e| e.to_string())?;
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        tray.set_menu(Some(menu)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn build_menu(app: &AppHandle, presets: &[Preset], active: Option<&str>) -> tauri::Result<Menu<Wry>> {
    let open = MenuItem::with_id(app, "open", "Open Coolhub", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Coolhub", true, None::<&str>)?;
    let preset_items = presets
        .iter()
        .map(|p| {
            CheckMenuItem::with_id(
                app,
                format!("preset:{}", p.uid),
                &p.name,
                true,
                active == Some(p.uid.as_str()),
                None::<&str>,
            )
        })
        .collect::<tauri::Result<Vec<_>>>()?;

    let mut items: Vec<&dyn IsMenuItem<Wry>> = vec![&open, &sep1];
    items.extend(preset_items.iter().map(|i| i as &dyn IsMenuItem<Wry>));
    items.push(&sep2);
    items.push(&quit);
    Menu::with_items(app, &items)
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

pub fn run() {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("HTTP client");

    tauri::Builder::default()
        .manage(Cc {
            http,
            lcd_task: Mutex::new(None),
            rgb_lock: Mutex::new(()),
        })
        // Opening Coolhub again (menu, autostart) focuses the running copy.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            cc,
            set_tray_presets,
            rgb_init,
            rgb_get,
            rgb_apply,
            lcd_get,
            lcd_store_image,
            lcd_source,
            lcd_discard_image,
            lcd_preview,
            lcd_apply
        ])
        .setup(|app| {
            // The window starts invisible; show it unless started at login
            // with --hidden, in which case Coolhub waits in the tray.
            if !std::env::args().any(|a| a == "--hidden") {
                show_main(app.handle());
            }
            let handle = app.handle();
            let menu = build_menu(handle, &[], None)?;
            TrayIconBuilder::with_id(TRAY_ID)
                .icon(app.default_window_icon().cloned().expect("app icon"))
                .tooltip("Coolhub")
                .menu(&menu)
                .on_menu_event(|app, event| {
                    let id = event.id.as_ref().to_string();
                    match id.as_str() {
                        "open" => show_main(app),
                        "quit" => {
                            // Don't leave frozen temperatures on the LCD: hand it back
                            // to CoolerControl's live liquid screen before exiting.
                            let state = app.state::<Cc>();
                            tauri::async_runtime::block_on(async {
                                if state.lcd_task.lock().await.is_some() {
                                    stop_overlay(&state).await;
                                    let mut cfg: lcd::LcdConfig = load_json("lcd.json");
                                    cfg.mode = "liquid".into();
                                    let _ = tokio::time::timeout(
                                        Duration::from_secs(5),
                                        lcd::set_builtin(&state.http, &cfg),
                                    )
                                    .await;
                                }
                            });
                            app.exit(0)
                        }
                        _ => {
                            if let Some(uid) = id.strip_prefix("preset:") {
                                let app = app.clone();
                                let uid = uid.to_string();
                                tauri::async_runtime::spawn(async move {
                                    let http = app.state::<Cc>().http.clone();
                                    let path = format!("/modes-active/{uid}");
                                    let result = request(&http, "POST", &path, None).await;
                                    let _ = app.emit("preset-changed", result.err());
                                });
                            }
                        }
                    }
                })
                .build(app)?;

            // Re-apply saved lighting (the controller forgets it on power loss)
            // and restart the LCD overlay if it was on.
            let app2 = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let state = app2.state::<Cc>();
                let lighting: rgb::LightingConfig = load_json("lighting.json");
                {
                    let _guard = state.rgb_lock.lock().await;
                    if let Err(e) = rgb::initialize().await {
                        eprintln!("coolhub rgb: {e}");
                    } else if !lighting.channels.is_empty() {
                        if let Err(e) = rgb::apply(&lighting).await {
                            eprintln!("coolhub rgb: {e}");
                        }
                    }
                }
                let lcd_cfg: lcd::LcdConfig = load_json("lcd.json");
                if lcd_cfg.mode == "overlay" {
                    if let Err(e) = apply_lcd(&state, &lcd_cfg).await {
                        eprintln!("coolhub lcd: {e}");
                    }
                }
            });
            Ok(())
        })
        // Closing the window keeps Coolhub in the tray; "Quit" exits.
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Coolhub");
}

#[cfg(test)]
mod tests {
    use super::allowed;

    #[test]
    fn safety_rules() {
        assert!(allowed("GET", "/devices"));
        assert!(allowed("POST", "/status"));
        assert!(allowed("PUT", "/profiles"));
        assert!(allowed("PUT", "/devices/abc/settings/pump/profile"));
        assert!(allowed("POST", "/modes-active/123"));
        assert!(!allowed("POST", "/tokens"));
        assert!(!allowed("PUT", "/settings"));
        assert!(!allowed("POST", "/amd-gpu-overdrive"));
        assert!(!allowed("PUT", "/profiles/../settings"));
        assert!(!allowed("GET", "devices"));
    }
}
