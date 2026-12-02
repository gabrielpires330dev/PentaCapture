//! Modo demonstração (`pentacapture.exe --demo`): em vez de acompanhar o jogo,
//! reproduz uma partida roteirizada — kills, um multikill e o clipe salvo — e
//! depois abre o clipe em Meus highlights, para gravar vídeos de apresentação.
//! Nada é gravado de verdade e as configurações salvas não mudam.
//!
//! Se a biblioteca tiver um Quadra/Penta real, a demo usa a partida dele
//! (campeão, modo e o próprio vídeo); senão, usa dados de exemplo.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use penta_core::capture::Encoder;
use penta_core::library;
use penta_core::session::SessionEvent;
use penta_core::{EngineOutput, KillType};

/// Ação de navegação na interface durante a demo.
pub enum Nav {
    /// Abre a partida em Meus highlights.
    OpenGame(String),
    /// Toca o vídeo.
    Play(PathBuf),
}

fn wait(stop: &AtomicBool, secs: f64) -> bool {
    let end = std::time::Instant::now() + Duration::from_secs_f64(secs);
    while std::time::Instant::now() < end {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// Melhor highlight real da biblioteca (maior tipo, mais recente).
fn best_clip(dir: &Path) -> Option<library::HighlightItem> {
    library::list(dir)
        .into_iter()
        .filter(|h| h.kind_rank >= 3)
        .max_by_key(|h| (h.kind_rank, h.modified_ms))
}

/// `--demo-victims "Vayne,Ashe,..."` e `--demo-times "992.7,995.8,..."`
/// (tempo de jogo em segundos): os abates reais do clipe, para o feed bater
/// com o vídeo. Sem eles, usa nomes e tempos de exemplo.
fn arg_list(name: &str) -> Vec<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(|v| v.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect())
        .unwrap_or_default()
}

pub fn run(
    stop: &AtomicBool,
    output_dir: PathBuf,
    mut emit: impl FnMut(SessionEvent),
    mut nav: impl FnMut(Nav),
) {
    use EngineOutput::{PlayerKill, PlayerMultikill};
    use SessionEvent::*;

    let clip = best_clip(&output_dir);
    let kind = match clip.as_ref().map(|c| c.kind_rank) {
        Some(5) => KillType::Penta,
        Some(4) => KillType::Quadra,
        Some(3) => KillType::Triple,
        _ => KillType::Penta,
    };
    let champion = clip.as_ref().map(|c| c.champion.clone()).unwrap_or_else(|| "Jinx".into());
    let mode = clip.as_ref().map(|c| c.game_mode.clone()).unwrap_or_else(|| "ARAM".into());
    let t0 = 993.0;

    let mut victims = arg_list("--demo-victims");
    for v in ["Ashe", "Lux", "Garen", "Yasuo", "Thresh"] {
        victims.push(v.into());
    }
    let times: Vec<f64> = arg_list("--demo-times").iter().filter_map(|t| t.parse().ok()).collect();
    let mut script: Vec<(f64, SessionEvent)> = vec![
        (0.3, WaitingForGame),
        (1.5, GameDetected { player: "Você".into(), champion: champion.clone(), mode }),
        (0.8, RecordingStarted { encoder: Encoder::Nvenc, game_audio: true, mic: true, warnings: vec![] }),
    ];
    let multis = [KillType::Double, KillType::Triple, KillType::Quadra, KillType::Penta];
    for i in 0..(kind as usize) {
        let t = times.get(i).copied().unwrap_or(t0 + i as f64 * 3.5);
        script.push((if i == 0 { 2.5 } else { 1.8 }, Engine(PlayerKill { time: t, victim: victims[i].clone() })));
        if i >= 1 {
            script.push((0.0, Engine(PlayerMultikill { time: t, kind: multis[i - 1] })));
        }
    }
    script.push((1.2, ClipPending { kind, seconds_left: 5.0 }));
    script.push((4.0, HighlightSaved {
        path: clip.as_ref().map(|c| PathBuf::from(&c.path)).unwrap_or_else(|| output_dir.join("demo.mp4")),
        kind,
        seconds: clip.as_ref().map(|c| c.duration_secs).unwrap_or(30.0),
    }));

    for (delay, ev) in script {
        if !wait(stop, delay) {
            return;
        }
        emit(ev);
    }

    // Abre o clipe real em Meus highlights.
    if let Some(c) = clip {
        if !wait(stop, 2.5) {
            return;
        }
        nav(Nav::OpenGame(c.game_id.clone()));
        if !wait(stop, 3.0) {
            return;
        }
        nav(Nav::Play(PathBuf::from(&c.path)));
    }

    // Continua "gravando" (ícone vermelho na bandeja) até o app ser fechado.
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(200));
    }
}
