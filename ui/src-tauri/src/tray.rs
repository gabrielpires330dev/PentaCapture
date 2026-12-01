//! Ícone na bandeja do Windows: mostra o estado (aguardando / gravando /
//! pausado) e dá acesso rápido a abrir, pausar, pasta dos vídeos e sair.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};

use crate::AppState;

const TRAY_ID: &str = "main";
const ICON_IDLE: &[u8] = include_bytes!("../icons/tray-idle.png");
const ICON_REC: &[u8] = include_bytes!("../icons/tray-rec.png");
const ICON_OFF: &[u8] = include_bytes!("../icons/tray-off.png");

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Abrir PentaCapture", true, None::<&str>)?;
    let toggle = MenuItem::with_id(app, "toggle", "Pausar gravação", true, None::<&str>)?;
    let folder = MenuItem::with_id(app, "folder", "Abrir pasta dos vídeos", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &toggle, &sep1, &folder, &sep2, &quit_item])?;

    // Guarda o item para trocar o texto (Pausar/Retomar) depois.
    app.manage(TrayToggle(toggle));

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(Image::from_bytes(ICON_IDLE)?)
        .tooltip("PentaCapture")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "open" => show_main(app),
            "toggle" => toggle_recording(app),
            "folder" => {
                let dir = app.state::<AppState>().output_dir();
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::process::Command::new("explorer").arg(dir).spawn();
            }
            "quit" => quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    update(app);
    Ok(())
}

pub struct TrayToggle(MenuItem<tauri::Wry>);

/// Atualiza ícone, dica e menu conforme o estado atual.
pub fn update(app: &AppHandle) {
    let state = app.state::<AppState>();
    let enabled = state.settings.read().unwrap().auto_record;
    let status = state.status.lock().unwrap().clone();

    let (icon, tip) = if !enabled {
        (ICON_OFF, "PentaCapture — gravação pausada".to_string())
    } else if status.recording {
        (ICON_REC, format!("PentaCapture — gravando ({})", status.champion))
    } else if status.connection == "in_game" {
        (ICON_IDLE, format!("PentaCapture — partida detectada ({})", status.champion))
    } else {
        (ICON_IDLE, "PentaCapture — aguardando partida".to_string())
    };

    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if let Ok(img) = Image::from_bytes(icon) {
            let _ = tray.set_icon(Some(img));
        }
        let _ = tray.set_tooltip(Some(tip));
    }
    if let Some(t) = app.try_state::<TrayToggle>() {
        let _ = t.0.set_text(if enabled { "Pausar gravação" } else { "Retomar gravação" });
    }
}

fn toggle_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    let next = {
        let mut s = state.settings.write().unwrap();
        s.auto_record = !s.auto_record;
        let _ = s.save();
        s.clone()
    };
    let _ = app.emit("settings-changed", next);
    update(app);
}

/// Sai de verdade: pede para a sessão salvar o que estiver pendente
/// (clipes e partida completa) e espera um pouco antes de encerrar.
pub fn quit(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.stop.store(true, Ordering::Relaxed);
    let done = state.session_done.clone();
    let app = app.clone();
    std::thread::spawn(move || {
        // Salvar a partida completa de um jogo longo pode levar mais de 30 s.
        let deadline = Instant::now() + Duration::from_secs(120);
        while !done.load(Ordering::Relaxed) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        app.exit(0);
    });
}
