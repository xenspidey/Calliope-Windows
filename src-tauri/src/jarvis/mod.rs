//! Jarvis mode: the "jarvis" shortcut sends what you said to Jarvis (the
//! Hermes agent) instead of typing it, then reads the reply aloud or shows it.
//!
//! - Hermes is reached through its OpenAI-compatible API server
//!   (`POST /v1/chat/completions`), same as the Android jarvis-voice app.
//! - Reply mode "auto" speaks when the default output is a Bluetooth headset
//!   and shows text otherwise.
//! - Follow-ups keep context for `memory_minutes`; an exit phrase
//!   ("that's all for now, Jarvis") ends the conversation.
//!
//! Config lives in its own store (`jarvis.json`), apart from Handy's settings,
//! so this fork stays easy to merge with upstream. The API key is never logged
//! or sent back to the UI.

mod persona;
mod windows_audio;

use log::{debug, error, info, warn};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_store::StoreExt;

const STORE_FILE: &str = "jarvis.json";
const PANEL_LABEL: &str = "jarvis_panel";
const PANEL_WIDTH: f64 = 400.0;
const PANEL_HEIGHT: f64 = 300.0;
/// Scopes Hermes's long-term memory to this channel.
const SESSION_KEY: &str = "calliope-windows";
/// Say "One moment" when Jarvis takes longer than this (voice replies only).
const ONE_MOMENT_AFTER: Duration = Duration::from_secs(6);
const UI_TURNS: usize = 8;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ReplyMode {
    /// Speak when a Bluetooth headset is the default output, else text.
    Auto,
    Voice,
    Text,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct JarvisConfig {
    pub url: String,
    /// Optional; when empty the key is read from `api_key_file`.
    pub api_key: String,
    pub api_key_file: String,
    pub model: String,
    pub title: String,
    pub reply_mode: ReplyMode,
    pub exit_phrases: String,
    pub memory_minutes: u32,
    /// Part of a Windows voice name ("David", "Guy"); empty = system default.
    pub voice: String,
    pub rate: f64,
    /// Hide the reply panel after this many idle seconds (0 = keep it).
    pub panel_seconds: u32,
}

impl Default for JarvisConfig {
    fn default() -> Self {
        Self {
            url: "http://xen-jarvis:8642".into(),
            api_key: String::new(),
            api_key_file: default_key_file(),
            model: "hermes-agent".into(),
            title: "sir".into(),
            reply_mode: ReplyMode::Auto,
            exit_phrases: "that's all for now jarvis, that is all for now jarvis, goodbye jarvis"
                .into(),
            memory_minutes: 10,
            voice: String::new(),
            rate: 1.0,
            panel_seconds: 60,
        }
    }
}

fn default_key_file() -> String {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    if home.is_empty() {
        return String::new();
    }
    PathBuf::from(home)
        .join("Documents")
        .join("jarvis-api-key.txt")
        .to_string_lossy()
        .into_owned()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Message {
    role: String,
    content: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Turn {
    pub role: String, // "you" | "jarvis" | "error"
    pub text: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct PanelState {
    /// "idle" | "thinking" | "speaking"
    pub status: String,
    pub spoken: bool,
    pub turns: Vec<Turn>,
}

#[derive(Default)]
struct Inner {
    history: Vec<Message>,
    turns: Vec<Turn>,
    last_activity: Option<Instant>,
    status: String,
    spoken: bool,
}

#[derive(Default)]
pub struct JarvisState {
    inner: Mutex<Inner>,
    /// Bumped to stop any speech in progress.
    speech_gen: AtomicU64,
    /// Bumped on every update, so a stale auto-hide timer does nothing.
    ui_gen: AtomicU64,
    /// Bumped per request, so a slow old reply can't overwrite a newer one.
    request_gen: AtomicU64,
}

pub fn init(app: &AppHandle) {
    app.manage(Arc::new(JarvisState::default()));
}

fn state(app: &AppHandle) -> Arc<JarvisState> {
    Arc::clone(&app.state::<Arc<JarvisState>>())
}

// ---------- config ----------

pub fn load_config(app: &AppHandle) -> JarvisConfig {
    app.store(crate::portable::store_path(STORE_FILE))
        .ok()
        .and_then(|s| s.get("config"))
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

fn save_config(app: &AppHandle, cfg: &JarvisConfig) -> Result<(), String> {
    let store = app
        .store(crate::portable::store_path(STORE_FILE))
        .map_err(|e| e.to_string())?;
    store.set(
        "config",
        serde_json::to_value(cfg).map_err(|e| e.to_string())?,
    );
    store.save().map_err(|e| e.to_string())
}

/// Inline key if set, else the first line of the key file.
fn resolve_key(cfg: &JarvisConfig) -> Option<String> {
    let inline = cfg.api_key.trim();
    if !inline.is_empty() {
        return Some(inline.to_string());
    }
    let path = cfg.api_key_file.trim();
    if path.is_empty() {
        return None;
    }
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| s.lines().next().map(|l| l.trim().to_string()))
        .filter(|k| !k.is_empty())
}

// ---------- audio output ----------

/// (device name, is Bluetooth). Windows only; elsewhere ("", false).
pub fn output_device() -> (String, bool) {
    #[cfg(windows)]
    {
        if let Some((name, enumerator)) = windows_audio::default_output_device() {
            let bt = windows_audio::is_bluetooth_output(&name, &enumerator);
            return (name, bt);
        }
    }
    (String::new(), false)
}

fn should_speak(cfg: &JarvisConfig) -> bool {
    if !cfg!(windows) {
        return false;
    }
    match cfg.reply_mode {
        ReplyMode::Voice => true,
        ReplyMode::Text => false,
        ReplyMode::Auto => output_device().1,
    }
}

/// Stops any speech in progress. Safe to call any time.
pub fn stop_speaking(app: &AppHandle) {
    if let Some(s) = app.try_state::<Arc<JarvisState>>() {
        s.speech_gen.fetch_add(1, Ordering::SeqCst);
    }
}

/// Speaks `text` on a background thread. It stops when `stop_speaking` (or a
/// newer `speak`) bumps the speech generation.
fn speak(app: &AppHandle, cfg: &JarvisConfig, text: String, then_idle: bool) {
    let st = state(app);
    let my_gen = st.speech_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    let voice = cfg.voice.clone();
    let rate = cfg.rate;
    std::thread::Builder::new()
        .name("jarvis-speech".into())
        .spawn(move || {
            if then_idle {
                set_status(&app, "speaking");
            }
            if let Err(e) = speak_blocking(&app, &text, &voice, rate, my_gen) {
                warn!("Jarvis speech failed: {e}");
            }
            if then_idle && state(&app).speech_gen.load(Ordering::SeqCst) == my_gen {
                set_status(&app, "idle");
            }
        })
        .ok();
}

#[cfg(windows)]
fn speak_blocking(
    app: &AppHandle,
    text: &str,
    voice: &str,
    rate: f64,
    my_gen: u64,
) -> Result<(), String> {
    use rodio::cpal::traits::HostTrait;
    use rodio::DeviceSinkBuilder;

    let wav = windows_audio::synthesize_wav(text, voice, rate).map_err(|e| e.to_string())?;
    let st = state(app);
    if st.speech_gen.load(Ordering::SeqCst) != my_gen {
        return Ok(());
    }

    // Same output device choice as Handy's feedback sounds.
    let selected = crate::settings::get_settings(app).selected_output_device;
    let builder = match selected.as_deref() {
        Some(name) if name != "Default" => {
            let host = crate::audio_toolkit::get_cpal_host();
            let found = host.output_devices().ok().and_then(|mut ds| {
                ds.find(|d| {
                    crate::audio_toolkit::audio::output_device_name(d).as_deref() == Some(name)
                })
            });
            match found {
                Some(d) => DeviceSinkBuilder::from_device(d),
                None => DeviceSinkBuilder::from_default_device(),
            }
        }
        _ => DeviceSinkBuilder::from_default_device(),
    }
    .map_err(|e| e.to_string())?;
    let sink = builder
        .with_buffer_size(rodio::cpal::BufferSize::Default)
        .open_stream()
        .map_err(|e| e.to_string())?;
    let player = rodio::play(sink.mixer(), std::io::Cursor::new(wav)).map_err(|e| e.to_string())?;
    while !player.empty() {
        if st.speech_gen.load(Ordering::SeqCst) != my_gen {
            player.stop();
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    Ok(())
}

#[cfg(not(windows))]
fn speak_blocking(
    _app: &AppHandle,
    _text: &str,
    _voice: &str,
    _rate: f64,
    _my_gen: u64,
) -> Result<(), String> {
    Ok(())
}

// ---------- panel ----------

fn snapshot(st: &JarvisState) -> PanelState {
    let inner = st.inner.lock().unwrap();
    PanelState {
        status: if inner.status.is_empty() {
            "idle".into()
        } else {
            inner.status.clone()
        },
        spoken: inner.spoken,
        turns: inner.turns.clone(),
    }
}

fn emit_update(app: &AppHandle) {
    let st = state(app);
    let snap = snapshot(&st);
    let _ = app.emit("jarvis-update", snap);
    schedule_auto_hide(app);
}

fn set_status(app: &AppHandle, status: &str) {
    state(app).inner.lock().unwrap().status = status.to_string();
    emit_update(app);
}

fn push_turn(app: &AppHandle, role: &str, text: &str) {
    {
        let st = state(app);
        let mut inner = st.inner.lock().unwrap();
        inner.turns.push(Turn {
            role: role.into(),
            text: text.into(),
        });
        let excess = inner.turns.len().saturating_sub(UI_TURNS);
        inner.turns.drain(..excess);
    }
    emit_update(app);
}

fn schedule_auto_hide(app: &AppHandle) {
    let st = state(app);
    let my_gen = st.ui_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let secs = load_config(app).panel_seconds;
    if secs == 0 {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(secs as u64));
        let st = state(&app);
        let busy = st.inner.lock().unwrap().status != "idle";
        if st.ui_gen.load(Ordering::SeqCst) == my_gen && !busy {
            hide_panel(&app);
        }
    });
}

fn panel_position(app: &AppHandle) -> Option<(f64, f64)> {
    let monitor = app.primary_monitor().ok().flatten()?;
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let x = (area.position.x as f64 + area.size.width as f64) / scale - PANEL_WIDTH - 16.0;
    let y = (area.position.y as f64 + area.size.height as f64) / scale - PANEL_HEIGHT - 16.0;
    Some((x, y))
}

fn show_panel(app: &AppHandle) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        let app = app2;
        if let Some(w) = app.get_webview_window(PANEL_LABEL) {
            let _ = w.show();
            return;
        }
        let mut builder = tauri::WebviewWindowBuilder::new(
            &app,
            PANEL_LABEL,
            tauri::WebviewUrl::App("src/jarvis/index.html".into()),
        )
        .title("Jarvis")
        .inner_size(PANEL_WIDTH, PANEL_HEIGHT)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .transparent(true)
        .shadow(false)
        .accept_first_mouse(true)
        // Don't take focus from the app you're working in.
        .focused(false)
        .focusable(false)
        .visible(true);
        if let Some((x, y)) = panel_position(&app) {
            builder = builder.position(x, y);
        }
        if let Some(data_dir) = crate::portable::data_dir() {
            builder = builder.data_directory(data_dir.join("webview"));
        }
        if let Err(e) = builder.build() {
            error!("Failed to create Jarvis panel: {e}");
        }
    });
}

fn hide_panel(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(PANEL_LABEL) {
        let _ = w.hide();
    }
}

// ---------- Hermes ----------

async fn chat(cfg: &JarvisConfig, messages: &[Message]) -> Result<String, String> {
    let base = cfg.url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("No Jarvis server address set (Calliope settings, Jarvis page).".into());
    }
    let key = resolve_key(cfg).ok_or_else(|| {
        "No API key: set one on the Jarvis page, or put it in the key file.".to_string()
    })?;
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(180)) // agent turns with tools can take a while
        .build()
        .map_err(|e| e.to_string())?;
    let body = serde_json::json!({ "model": cfg.model, "messages": messages });
    let resp = client
        .post(format!("{base}/v1/chat/completions"))
        .bearer_auth(key)
        .header("X-Hermes-Session-Key", SESSION_KEY)
        .json(&body)
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                "Jarvis took too long to answer.".to_string()
            } else {
                format!("Can't reach Jarvis at {base} (home network or Tailscale?).")
            }
        })?;
    let code = resp.status();
    if code.as_u16() == 401 || code.as_u16() == 403 {
        return Err("Jarvis rejected the API key.".into());
    }
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !code.is_success() {
        let snippet: String = text.chars().take(200).collect();
        return Err(format!("Jarvis error {}: {snippet}", code.as_u16()));
    }
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(v["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string())
}

/// Called with what the user said on the Jarvis shortcut. Returns at once.
pub fn handle_utterance(app: &AppHandle, heard: String) {
    let heard = heard.trim().to_string();
    if heard.is_empty() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let cfg = load_config(&app);
        let st = state(&app);
        stop_speaking(&app);
        let spoken = should_speak(&cfg);
        let my_req = st.request_gen.fetch_add(1, Ordering::SeqCst) + 1;

        // New conversation after a quiet spell.
        let expired = {
            let mut inner = st.inner.lock().unwrap();
            let expired = inner.last_activity.map_or(true, |t| {
                t.elapsed() > Duration::from_secs(cfg.memory_minutes as u64 * 60)
            });
            if expired {
                inner.history.clear();
                inner.turns.clear();
            }
            inner.last_activity = Some(Instant::now());
            inner.spoken = spoken;
            expired
        };
        debug!("Jarvis turn (new conversation: {expired}, spoken: {spoken})");
        show_panel(&app);
        push_turn(&app, "you", &heard);

        if persona::is_exit(&heard, &cfg.exit_phrases) {
            {
                let mut inner = st.inner.lock().unwrap();
                inner.history.clear();
                inner.last_activity = None;
            }
            push_turn(&app, "jarvis", persona::goodbye());
            if spoken {
                speak(&app, &cfg, persona::goodbye().into(), true);
            } else {
                set_status(&app, "idle");
            }
            return;
        }

        set_status(&app, "thinking");
        let mut messages = vec![Message {
            role: "system".into(),
            content: persona::system_prompt(&cfg.title, spoken),
        }];
        messages.extend(st.inner.lock().unwrap().history.iter().cloned());
        messages.push(Message {
            role: "user".into(),
            content: heard.clone(),
        });

        // "One moment, sir." for slow replies.
        if spoken {
            let app2 = app.clone();
            let cfg2 = cfg.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(ONE_MOMENT_AFTER).await;
                let st = state(&app2);
                let still_waiting = st.request_gen.load(Ordering::SeqCst) == my_req
                    && st.inner.lock().unwrap().status == "thinking";
                if still_waiting {
                    let t = cfg2.title.trim();
                    let line = if t.is_empty() {
                        "One moment.".to_string()
                    } else {
                        format!("One moment, {t}.")
                    };
                    speak(&app2, &cfg2, line, false);
                }
            });
        }

        let result = chat(&cfg, &messages).await;
        if st.request_gen.load(Ordering::SeqCst) != my_req {
            debug!("Dropping a Jarvis reply superseded by a newer question");
            return;
        }
        match result {
            Ok(reply) if !reply.is_empty() => {
                {
                    let mut inner = st.inner.lock().unwrap();
                    inner.history.push(Message {
                        role: "user".into(),
                        content: heard,
                    });
                    inner.history.push(Message {
                        role: "assistant".into(),
                        content: reply.clone(),
                    });
                    inner.last_activity = Some(Instant::now());
                }
                push_turn(&app, "jarvis", &reply);
                if spoken {
                    speak(&app, &cfg, reply, true);
                } else {
                    set_status(&app, "idle");
                }
            }
            Ok(_) => {
                push_turn(&app, "error", "Jarvis sent an empty reply.");
                set_status(&app, "idle");
            }
            Err(e) => {
                info!("Jarvis request failed: {e}");
                push_turn(&app, "error", &e);
                if spoken {
                    speak(&app, &cfg, "Sorry, I couldn't reach Jarvis.".into(), true);
                } else {
                    set_status(&app, "idle");
                }
            }
        }
    });
}

// ---------- commands (registered outside tauri-specta; called with invoke) ----------

#[derive(Serialize)]
pub struct ConfigView {
    url: String,
    api_key_file: String,
    model: String,
    title: String,
    reply_mode: ReplyMode,
    exit_phrases: String,
    memory_minutes: u32,
    voice: String,
    rate: f64,
    panel_seconds: u32,
    /// "inline" | "file" | "none"
    key_source: String,
    voices: Vec<String>,
    output_device: String,
    output_is_bluetooth: bool,
    windows: bool,
}

#[derive(Deserialize)]
pub struct ConfigUpdate {
    url: Option<String>,
    /// Some("") clears the inline key; None keeps it.
    api_key: Option<String>,
    api_key_file: Option<String>,
    model: Option<String>,
    title: Option<String>,
    reply_mode: Option<ReplyMode>,
    exit_phrases: Option<String>,
    memory_minutes: Option<u32>,
    voice: Option<String>,
    rate: Option<f64>,
    panel_seconds: Option<u32>,
}

#[tauri::command]
pub fn jarvis_get_config(app: AppHandle) -> ConfigView {
    let cfg = load_config(&app);
    let key_source = if !cfg.api_key.trim().is_empty() {
        "inline"
    } else if resolve_key(&cfg).is_some() {
        "file"
    } else {
        "none"
    };
    #[cfg(windows)]
    let voices = windows_audio::voice_names();
    #[cfg(not(windows))]
    let voices = Vec::new();
    let (output_device, output_is_bluetooth) = output_device();
    ConfigView {
        url: cfg.url,
        api_key_file: cfg.api_key_file,
        model: cfg.model,
        title: cfg.title,
        reply_mode: cfg.reply_mode,
        exit_phrases: cfg.exit_phrases,
        memory_minutes: cfg.memory_minutes,
        voice: cfg.voice,
        rate: cfg.rate,
        panel_seconds: cfg.panel_seconds,
        key_source: key_source.into(),
        voices,
        output_device,
        output_is_bluetooth,
        windows: cfg!(windows),
    }
}

#[tauri::command]
pub fn jarvis_set_config(app: AppHandle, update: ConfigUpdate) -> Result<(), String> {
    let mut cfg = load_config(&app);
    if let Some(v) = update.url {
        cfg.url = v.trim().trim_end_matches('/').to_string();
    }
    if let Some(v) = update.api_key {
        cfg.api_key = v.trim().to_string();
    }
    if let Some(v) = update.api_key_file {
        cfg.api_key_file = v.trim().to_string();
    }
    if let Some(v) = update.model {
        let v = v.trim();
        cfg.model = if v.is_empty() {
            "hermes-agent".into()
        } else {
            v.into()
        };
    }
    if let Some(v) = update.title {
        cfg.title = v.trim().to_string();
    }
    if let Some(v) = update.reply_mode {
        cfg.reply_mode = v;
    }
    if let Some(v) = update.exit_phrases {
        cfg.exit_phrases = v;
    }
    if let Some(v) = update.memory_minutes {
        cfg.memory_minutes = v.min(24 * 60);
    }
    if let Some(v) = update.voice {
        cfg.voice = v;
    }
    if let Some(v) = update.rate {
        cfg.rate = v.clamp(0.5, 3.0);
    }
    if let Some(v) = update.panel_seconds {
        cfg.panel_seconds = v.min(3600);
    }
    save_config(&app, &cfg)
}

/// Checks the server answers and the key works. Uses GET /health and
/// GET /v1/models, so it doesn't start an agent turn.
#[tauri::command]
pub async fn jarvis_test(app: AppHandle) -> Result<String, String> {
    let cfg = load_config(&app);
    let base = cfg.url.trim().trim_end_matches('/').to_string();
    if base.is_empty() {
        return Err("No server address set.".into());
    }
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| e.to_string())?;
    client
        .get(format!("{base}/health"))
        .send()
        .await
        .map_err(|_| format!("Can't reach {base}. On the road? Check Tailscale."))?;
    let Some(key) = resolve_key(&cfg) else {
        return Err("Server is up, but no API key is set.".into());
    };
    let resp = client
        .get(format!("{base}/v1/models"))
        .bearer_auth(key)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    match resp.status().as_u16() {
        200..=299 => Ok("Connected: Jarvis accepted the key.".into()),
        401 | 403 => Err("Server is up, but it rejected the key.".into()),
        code => Ok(format!(
            "Server is up (key not checked: /v1/models answered {code})."
        )),
    }
}

#[tauri::command]
pub fn jarvis_speak_test(app: AppHandle) {
    let mut cfg = load_config(&app);
    // Always speak the test, whatever the reply mode.
    cfg.reply_mode = ReplyMode::Voice;
    let t = cfg.title.trim();
    let line = if t.is_empty() {
        "Voice check. Calliope is ready.".to_string()
    } else {
        format!("Voice check. Calliope is ready, {t}.")
    };
    speak(&app, &cfg, line, false);
}

#[tauri::command]
pub fn jarvis_stop_speaking(app: AppHandle) {
    stop_speaking(&app);
    set_status(&app, "idle");
}

#[tauri::command]
pub fn jarvis_hide_panel(app: AppHandle) {
    hide_panel(&app);
}

#[tauri::command]
pub fn jarvis_get_state(app: AppHandle) -> PanelState {
    snapshot(&state(&app))
}

/// Forgets the conversation (the next question starts fresh).
#[tauri::command]
pub fn jarvis_new_conversation(app: AppHandle) {
    {
        let st = state(&app);
        let mut inner = st.inner.lock().unwrap();
        inner.history.clear();
        inner.turns.clear();
        inner.last_activity = None;
    }
    emit_update(&app);
}

/// Commands handled here, kept apart from Handy's generated bindings.
pub fn is_jarvis_command(name: &str) -> bool {
    name.starts_with("jarvis_")
}

#[allow(dead_code)] // used by the wake-word conversation (next step)
pub fn greeting(app: &AppHandle) -> String {
    persona::greeting(&load_config(app).title)
}
