//! Coolhub backend: a small, safety-checked bridge to the CoolerControl daemon,
//! plus the tray icon. The UI never sees the access token.

use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;
use tauri::{
    menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, State, WindowEvent, Wry,
};

const API: &str = "http://127.0.0.1:11987";
const TRAY_ID: &str = "coolhub-tray";

/// Write requests may only touch cooling settings. Everything else
/// (daemon settings, tokens, plugins, overclocking) is read-only from Coolhub.
const WRITE_PREFIXES: &[&str] = &["/profiles", "/functions", "/devices/", "/modes"];

struct Cc {
    http: reqwest::Client,
}

fn token() -> Result<String, String> {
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

async fn request(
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
        .manage(Cc { http })
        .invoke_handler(tauri::generate_handler![cc, set_tray_presets])
        .setup(|app| {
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
                        "quit" => app.exit(0),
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
