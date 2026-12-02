// Sem janela de console no executável final.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod demo;
mod tray;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

use penta_core::lcu::{Lcu, MatchSummary};
use penta_core::library::{self, GameGroup, HighlightItem, LibraryStats};
use penta_core::session::{self, SessionEvent};
use penta_core::settings::Settings;
use penta_core::EngineOutput;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

/// Estado exibido na Visão geral.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// "waiting" | "in_game"
    connection: String,
    recording: bool,
    encoder: String,
    game_audio: bool,
    mic: bool,
    player: String,
    champion: String,
    mode: String,
    /// Última mensagem relevante (para o feed de atividade).
    warnings: Vec<String>,
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Activity {
    /// "info" | "kill" | "multikill" | "saved" | "warn" | "error"
    level: String,
    message: String,
}

pub struct AppState {
    pub status: Mutex<Status>,
    pub settings: Arc<RwLock<Settings>>,
    lcu: Arc<Lcu>,
    ffmpeg: PathBuf,
    /// Pede para a sessão encerrar (ao sair pelo menu da bandeja).
    pub stop: Arc<AtomicBool>,
    /// A sessão terminou de salvar tudo.
    pub session_done: Arc<AtomicBool>,
    /// Primeira vez que o app abre (ainda não há configurações salvas).
    first_run: AtomicBool,
}

impl AppState {
    pub fn output_dir(&self) -> PathBuf {
        self.settings.read().unwrap().output_dir.clone()
    }
}

fn activity(app: &AppHandle, level: &str, message: impl Into<String>) {
    let _ = app.emit("activity", Activity { level: level.into(), message: message.into() });
}

fn fmt_time(t: f64) -> String {
    let s = t.max(0.0) as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn on_session_event(app: &AppHandle, ev: SessionEvent) {
    let state = app.state::<AppState>();
    {
        let mut s = state.status.lock().unwrap();
        match &ev {
            SessionEvent::WaitingForGame => {
                *s = Status {
                    connection: "waiting".into(),
                    error: penta_core::capture::ffmpeg_ready(&state.ffmpeg).err(),
                    ..Default::default()
                };
            }
            SessionEvent::GameDetected { player, champion, mode } => {
                s.connection = "in_game".into();
                s.player = player.clone();
                s.champion = champion.clone();
                s.mode = mode.clone();
            }
            SessionEvent::RecordingStarted { encoder, game_audio, mic, warnings } => {
                s.recording = true;
                s.encoder = encoder.name().into();
                s.game_audio = *game_audio;
                s.mic = *mic;
                s.warnings = warnings.clone();
                s.error = None;
            }
            SessionEvent::RecordingFailed(e) => {
                s.recording = false;
                s.error = Some(e.clone());
            }
            SessionEvent::RecordingDisabled => {
                s.recording = false;
                s.error = None;
            }
            SessionEvent::GameEnded | SessionEvent::ConnectionLost => {
                s.recording = false;
            }
            SessionEvent::CaptureRestarted => {
                s.recording = true;
                s.error = None;
            }
            _ => {}
        }
        let _ = app.emit("status", s.clone());
    }
    tray::update(app);

    match ev {
        SessionEvent::WaitingForGame => activity(app, "phase", "Aguardando partida"),
        SessionEvent::GameDetected { champion, mode, .. } => {
            activity(app, "phase", format!("Partida detectada — {champion} ({})", mode_label(&mode)))
        }
        SessionEvent::RecordingStarted { encoder, .. } => {
            activity(app, "info", format!("Gravação iniciada ({})", encoder.name()))
        }
        SessionEvent::RecordingFailed(e) => activity(app, "error", format!("Falha na gravação: {e}")),
        SessionEvent::RecordingDisabled => {
            activity(app, "warn", "Gravação automática desligada nas configurações")
        }
        SessionEvent::StorageCleaned { removed } => {
            activity(app, "warn", format!("{removed} vídeo(s) antigo(s) enviados à Lixeira (limite de armazenamento)"));
            let _ = app.emit("library-changed", "");
        }
        SessionEvent::Engine(EngineOutput::PlayerKill { time, victim }) => {
            activity(app, "kill", format!("[{}] Kill em {victim}", fmt_time(time)))
        }
        SessionEvent::Engine(EngineOutput::PlayerMultikill { time, kind }) => {
            activity(app, "multikill", format!("[{}] {}!", fmt_time(time), kind.label()))
        }
        SessionEvent::Engine(EngineOutput::Finalized(h)) if !h.save => {
            activity(app, "skip", format!("{} não gravado (tipo desativado)", h.kind.label()))
        }
        SessionEvent::ClipPending { kind, seconds_left } => activity(
            app,
            "info",
            format!("{} — salvando em ~{:.0}s", kind.label(), seconds_left),
        ),
        SessionEvent::HighlightSaved { kind, path, .. } => {
            activity(app, "saved", format!("{} salvo", kind.label()));
            let _ = app.emit("library-changed", path.to_string_lossy().to_string());
        }
        SessionEvent::SaveFailed(e) => activity(app, "error", format!("Falha ao salvar: {e}")),
        SessionEvent::FullGameSaving => activity(app, "info", "Salvando a partida completa..."),
        SessionEvent::FullGameSaved { path, seconds } => {
            activity(app, "saved", format!("Partida completa salva ({:.0} min)", seconds / 60.0));
            let _ = app.emit("library-changed", path.to_string_lossy().to_string());
        }
        SessionEvent::ConnectionLost => activity(app, "warn", "Conexão com o jogo perdida"),
        SessionEvent::GameEnded => activity(app, "phase", "Partida encerrada"),
        SessionEvent::LowDisk { free_bytes, full_game_stopped } => activity(
            app,
            "warn",
            if full_game_stopped {
                format!("Disco quase cheio ({:.1} GB livres): a partida completa não está sendo gravada", free_bytes as f64 / 1e9)
            } else {
                format!("Disco quase cheio: {:.1} GB livres", free_bytes as f64 / 1e9)
            },
        ),
        SessionEvent::CaptureRestarted => activity(app, "warn", "A captura parou e foi retomada"),
        SessionEvent::FullGameRecovered { path } => {
            activity(app, "saved", "Partida interrompida recuperada e salva");
            let _ = app.emit("library-changed", path.to_string_lossy().to_string());
        }
        _ => {}
    }
}

/// Nome do modo de jogo para exibir (o mesmo de `modeLabel` na interface).
fn mode_label(mode: &str) -> &str {
    match mode {
        "CLASSIC" => "Summoner's Rift",
        "KIWI" => "ARAM: Desordem",
        "PRACTICETOOL" => "Modo treino",
        "CHERRY" => "Arena",
        "ONEFORALL" => "Um por Todos",
        "NEXUSBLITZ" => "Nexus Blitz",
        "STRAWBERRY" => "Swarm",
        "" => "Partida",
        other => other,
    }
}

#[tauri::command]
fn get_status(state: State<AppState>) -> Status {
    state.status.lock().unwrap().clone()
}

#[tauri::command]
fn get_output_dir(state: State<AppState>) -> String {
    state.output_dir().to_string_lossy().to_string()
}

#[tauri::command]
async fn list_highlights(state: State<'_, AppState>) -> Result<Vec<HighlightItem>, String> {
    let dir = state.output_dir();
    tauri::async_runtime::spawn_blocking(move || library::list(&dir))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_games(state: State<'_, AppState>) -> Result<Vec<GameGroup>, String> {
    let dir = state.output_dir();
    tauri::async_runtime::spawn_blocking(move || library::list_games(&dir))
        .await
        .map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryEntry {
    #[serde(flatten)]
    m: MatchSummary,
    /// Partida com highlights gravados pelo PentaCapture, se houver.
    recorded_game_id: Option<String>,
}

#[tauri::command]
async fn match_history(state: State<'_, AppState>) -> Result<Vec<HistoryEntry>, String> {
    let dir = state.output_dir();
    let lcu = state.lcu.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let list = lcu.match_history(20)?;
        let games = library::list_games(&dir);
        Ok(list
            .into_iter()
            .map(|m| HistoryEntry {
                recorded_game_id: library::find_recorded_game(&games, m.creation_ms, m.duration_secs),
                m,
            })
            .collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn library_stats(state: State<'_, AppState>) -> Result<LibraryStats, String> {
    let dir = state.output_dir();
    tauri::async_runtime::spawn_blocking(move || library::stats(&dir))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn thumbnail(state: State<'_, AppState>, path: String) -> Result<String, String> {
    let (ff, dir) = (state.ffmpeg.clone(), state.output_dir());
    tauri::async_runtime::spawn_blocking(move || {
        library::thumbnail(&ff, &dir, Path::new(&path)).map(|p| p.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn delete_highlight(state: State<AppState>, path: String) -> Result<(), String> {
    library::delete(&state.output_dir(), Path::new(&path))
}

#[tauri::command]
fn show_in_folder(state: State<AppState>, path: Option<String>) -> Result<(), String> {
    let mut cmd = std::process::Command::new("explorer");
    match path {
        Some(p) => {
            if !Path::new(&p).starts_with(state.output_dir()) {
                return Err("arquivo fora da biblioteca".into());
            }
            cmd.arg(format!("/select,{p}"))
        }
        None => {
            let dir = state.output_dir();
            let _ = std::fs::create_dir_all(&dir);
            cmd.arg(dir)
        }
    };
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Estimate {
    bitrate_mbps: u32,
    buffer_ram_mb: u32,
    /// MB por minuto de vídeo salvo.
    mb_per_minute: u32,
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Settings {
    state.settings.read().unwrap().clone()
}

#[tauri::command]
fn default_settings() -> Settings {
    Settings::default()
}

/// Apps com som tocando agora (para escolher quais gravar além do jogo).
#[tauri::command]
async fn audio_apps() -> Vec<penta_core::capture::audio::AppEntry> {
    tauri::async_runtime::spawn_blocking(penta_core::capture::audio::audio_apps)
        .await
        .unwrap_or_default()
}

/// Mostrar a tela de boas-vindas (primeira abertura).
#[tauri::command]
fn first_run(state: State<AppState>) -> bool {
    state.first_run.load(std::sync::atomic::Ordering::Relaxed)
}

#[tauri::command]
fn finish_first_run(state: State<AppState>) {
    state.first_run.store(false, std::sync::atomic::Ordering::Relaxed);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    version: String,
    ffmpeg: String,
}

#[tauri::command]
fn app_info(app: AppHandle, state: State<AppState>) -> AppInfo {
    let ffmpeg = std::process::Command::new(&state.ffmpeg)
        .arg("-version")
        .creation_flags_no_window()
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(String::from))
        .and_then(|l| l.split_whitespace().nth(2).map(String::from))
        .unwrap_or_else(|| "não encontrado".into());
    AppInfo { version: app.package_info().version.to_string(), ffmpeg }
}

/// Abre a pasta com as licenças de terceiros (FFmpeg etc.).
#[tauri::command]
fn open_licenses(app: AppHandle) -> Result<(), String> {
    let dir = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("licenses");
    // Em desenvolvimento os arquivos ficam no projeto.
    let dir = if dir.is_dir() {
        dir
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("licenses")
    };
    std::process::Command::new("explorer").arg(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
}

trait NoWindow {
    fn creation_flags_no_window(&mut self) -> &mut Self;
}

impl NoWindow for std::process::Command {
    fn creation_flags_no_window(&mut self) -> &mut Self {
        use std::os::windows::process::CommandExt;
        self.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
    }
}

#[tauri::command]
fn estimate(settings: Settings) -> Estimate {
    let s = settings.sanitized();
    let b = s.bitrate_mbps();
    Estimate {
        bitrate_mbps: b,
        buffer_ram_mb: s.buffer_ram_mb(),
        mb_per_minute: ((b as f64 + 0.5) / 8.0 * 60.0).round() as u32,
    }
}

/// Libera a pasta da biblioteca para o player/miniaturas (protocolo asset).
fn allow_library(app: &AppHandle, dir: &Path) {
    let _ = app.asset_protocol_scope().allow_directory(dir, true);
}

/// Organiza gravações antigas (soltas na pasta) em uma pasta por partida.
fn migrate_in_background(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let dir = app.state::<AppState>().output_dir();
        let moved = library::migrate_legacy(&dir);
        if moved > 0 {
            activity(&app, "info", format!("{moved} vídeo(s) antigo(s) organizados em pastas por partida"));
            let _ = app.emit("library-changed", "");
        }
    });
}

#[tauri::command]
fn save_settings(app: AppHandle, state: State<AppState>, settings: Settings) -> Result<Settings, String> {
    let s = settings.sanitized();
    std::fs::create_dir_all(&s.output_dir)
        .map_err(|e| format!("não foi possível usar a pasta: {e}"))?;
    s.save()?;
    allow_library(&app, &s.output_dir);
    *state.settings.write().unwrap() = s.clone();
    tray::update(&app);
    migrate_in_background(&app);
    Ok(s)
}

fn main() {
    let is_first_run = !Settings::path().exists();
    let settings = Arc::new(RwLock::new(Settings::load()));
    let ffmpeg = settings.read().unwrap().to_session_config().capture.ffmpeg;
    let stop = Arc::new(AtomicBool::new(false));

    let lcu = Arc::new(Lcu::new());
    let lcu_proto = lcu.clone();
    let session_done = Arc::new(AtomicBool::new(false));
    let minimized = std::env::args().any(|a| a == "--minimized");
    // Partida roteirizada para gravar vídeos de demonstração (não grava nada).
    let demo = std::env::args().any(|a| a == "--demo");
    if demo {
        // Todos os tipos acesos no painel, só na memória (nada é salvo).
        let mut s = settings.write().unwrap();
        s.events = penta_core::settings::Events { kill: true, double: true, triple: true, quadra: true, penta: true };
        s.auto_record = true;
        // --demo-dir <pasta>: biblioteca usada na demo (também só na memória).
        let args: Vec<String> = std::env::args().collect();
        if let Some(dir) = args.iter().position(|a| a == "--demo-dir").and_then(|i| args.get(i + 1)) {
            s.output_dir = PathBuf::from(dir);
        }
    }

    tauri::Builder::default()
        // Abrir o app de novo só traz a janela existente (evita dois gravadores).
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::show_main(app)))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        // Fechar a janela só esconde; o app continua na bandeja.
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        // Imagens do cliente do LoL (campeões, itens, feitiços): lcu://localhost/<caminho LCU>
        // A senha do cliente fica no backend; só caminhos de assets são aceitos.
        .register_asynchronous_uri_scheme_protocol("lcu", move |_ctx, req, responder| {
            let lcu = lcu_proto.clone();
            let path = req.uri().path().to_string();
            std::thread::spawn(move || {
                let resp = if path.starts_with("/lol-game-data/assets/") {
                    match lcu.get_bytes(&path) {
                        Ok((bytes, ct)) => tauri::http::Response::builder()
                            .header("Content-Type", ct)
                            .header("Cache-Control", "max-age=86400")
                            .body(bytes),
                        Err(_) => tauri::http::Response::builder().status(502).body(Vec::new()),
                    }
                } else {
                    tauri::http::Response::builder().status(403).body(Vec::new())
                };
                responder.respond(resp.unwrap());
            });
        })
        .manage(AppState {
            status: Mutex::new(Status {
                connection: "waiting".into(),
                error: penta_core::capture::ffmpeg_ready(&ffmpeg).err(),
                ..Default::default()
            }),
            settings: settings.clone(),
            lcu: lcu.clone(),
            ffmpeg,
            stop: stop.clone(),
            session_done: session_done.clone(),
            first_run: AtomicBool::new(is_first_run),
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            allow_library(&handle, &settings.read().unwrap().output_dir);
            tray::build(&handle)?;
            migrate_in_background(&handle);
            if demo {
                if let Some(w) = handle.get_webview_window("main") {
                    let _ = w.set_size(tauri::LogicalSize::new(1280.0, 1000.0));
                    let _ = w.center();
                }
            }
            if !minimized {
                tray::show_main(&handle);
            }
            let stop = stop.clone();
            let settings = settings.clone();
            let done = session_done.clone();
            std::thread::Builder::new().name("session".into()).spawn(move || {
                if demo {
                    let dir = settings.read().unwrap().output_dir.clone();
                    let nav_app = handle.clone();
                    demo::run(&stop, dir, |ev| on_session_event(&handle, ev), move |n| {
                        let _ = match n {
                            demo::Nav::OpenGame(id) => nav_app.emit("demo-open-game", id),
                            demo::Nav::Play(p) => nav_app.emit("demo-play", p.to_string_lossy().to_string()),
                        };
                    });
                } else {
                    session::run(
                        || settings.read().unwrap().to_session_config(),
                        &stop,
                        |ev| on_session_event(&handle, ev),
                    );
                }
                done.store(true, std::sync::atomic::Ordering::Relaxed);
            })?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_status,
            get_output_dir,
            list_highlights,
            list_games,
            match_history,
            library_stats,
            thumbnail,
            delete_highlight,
            show_in_folder,
            get_settings,
            default_settings,
            save_settings,
            estimate,
            audio_apps,
            first_run,
            finish_first_run,
            app_info,
            open_licenses
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o PentaCapture");
}
