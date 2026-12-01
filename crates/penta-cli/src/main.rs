//! PentaCapture (CLI). Modo padrão: gravação automática de highlights.
//!
//!   penta-cli                       gravação automática
//!   penta-cli --types double,penta  só esses tipos (kill,double,triple,quadra,penta)
//!   penta-cli --pre 15 --post 15    tempos antes/depois
//!   penta-cli --no-mic --no-game-audio --game-vol 1.0 --mic-vol 1.0
//!   penta-cli capture [...]         teste de captura manual (Etapa 2/3)

mod capture_test;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use penta_core::session::{self, SessionConfig, SessionEvent};
use penta_core::{EngineOutput, KillType};

fn arg<T: std::str::FromStr>(args: &[String], name: &str) -> Option<T> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
}

fn fmt_time(t: f64) -> String {
    let s = t.max(0.0) as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn parse_types(s: &str) -> Vec<KillType> {
    s.split(',')
        .filter_map(|t| match t.trim().to_lowercase().as_str() {
            "kill" => Some(KillType::Kill),
            "double" => Some(KillType::Double),
            "triple" => Some(KillType::Triple),
            "quadra" => Some(KillType::Quadra),
            "penta" => Some(KillType::Penta),
            _ => None,
        })
        .collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("measure") {
        // penta-cli measure <exe> [segundos]
        let exe = args.get(1).cloned().unwrap_or_default();
        let secs: f64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(5.0);
        let Some(pid) = penta_core::capture::audio::find_process_roots(&exe).first().copied() else {
            eprintln!("{exe} não encontrado");
            return;
        };
        match penta_core::capture::audio::measure(pid, secs) {
            Ok((p, r)) => println!("{exe} (pid {pid}): pico {p:.1} dBFS, RMS {r:.1} dBFS"),
            Err(e) => eprintln!("erro: {e}"),
        }
        return;
    }
    if args.first().map(String::as_str) == Some("apps") {
        // Lista os apps com sessão de áudio aberta agora.
        for a in penta_core::capture::audio::audio_apps() {
            println!("{}{}", a.exe, if a.audio { "  (com áudio)" } else { "" });
        }
        return;
    }
    if args.first().map(String::as_str) == Some("organize") {
        let dir = std::path::PathBuf::from(args.get(1).expect("uso: penta-cli organize <pasta>"));
        println!("{} vídeo(s) movidos para pastas por partida", penta_core::library::migrate_legacy(&dir));
        return;
    }
    if args.first().map(String::as_str) == Some("history") {
        match penta_core::lcu::Lcu::new().match_history(5) {
            Ok(list) => {
                for m in list {
                    println!(
                        "{} | {} | {} | campeão {} nv{} | {}/{}/{} | {} cs | {} ouro | {}s | itens {}",
                        if m.win { "VITÓRIA" } else { "DERROTA" },
                        m.queue_name, m.map_name, m.champion_id, m.champ_level,
                        m.kills, m.deaths, m.assists, m.cs, m.gold, m.duration_secs,
                        m.items.iter().filter(|i| !i.is_empty()).count()
                    );
                }
            }
            Err(e) => eprintln!("✖ {e}"),
        }
        return;
    }
    if args.first().map(String::as_str) == Some("capture") {
        capture_test::run(&args[1..]);
        return;
    }

    let mut cfg = SessionConfig::default();
    if let Some(t) = arg::<String>(&args, "--types") {
        cfg.engine.enabled = parse_types(&t).into_iter().collect();
    }
    cfg.pre_roll = arg(&args, "--pre").unwrap_or(15.0);
    cfg.post_roll = arg(&args, "--post").unwrap_or(15.0);
    cfg.capture.audio.game = !args.iter().any(|a| a == "--no-game-audio");
    cfg.capture.audio.mic = !args.iter().any(|a| a == "--no-mic");
    cfg.capture.audio.game_volume = arg(&args, "--game-vol").unwrap_or(1.0);
    cfg.capture.audio.mic_volume = arg(&args, "--mic-vol").unwrap_or(1.0);
    cfg.record_full_game = args.iter().any(|a| a == "--full-game");
    if let Some(m) = arg::<u32>(&args, "--monitor") {
        cfg.capture.source = penta_core::capture::Source::Monitor(m);
    }
    if let Some(o) = arg::<String>(&args, "--out") {
        cfg.output_dir = o.into();
    }

    let mut types: Vec<_> = cfg.engine.enabled.iter().copied().collect();
    types.sort();
    println!("PentaCapture — gravação automática (Ctrl+C para sair)");
    println!(
        "Gravando: {} | {}s antes, {}s depois | pasta: {}",
        types.iter().map(|t| t.label()).collect::<Vec<_>>().join(", "),
        cfg.pre_roll,
        cfg.post_roll,
        cfg.output_dir.display()
    );

    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    let _ = ctrlc::set_handler(move || {
        println!("\nEncerrando (salvando clipes pendentes)...");
        s.store(true, Ordering::Relaxed);
    });

    session::run(move || cfg.clone(), &stop, report);
    println!("Até mais!");
}

fn report(ev: SessionEvent) {
    match ev {
        SessionEvent::WaitingForGame => println!("\nAguardando partida do League of Legends..."),
        SessionEvent::GameDetected { player, champion, mode } => {
            println!("▶ Partida detectada — jogador: {player} | campeão: {champion} | modo: {mode}")
        }
        SessionEvent::RecordingStarted { encoder, game_audio, mic, warnings } => {
            println!(
                "● Gravando em segundo plano ({}) | áudio do jogo {} | microfone {}",
                encoder.name(),
                if game_audio { "✔" } else { "✖" },
                if mic { "✔" } else { "✖" }
            );
            for w in warnings {
                println!("  ⚠ {w}");
            }
        }
        SessionEvent::RecordingFailed(e) => println!("✖ Não foi possível gravar: {e}"),
        SessionEvent::RecordingDisabled => println!("○ Gravação automática desligada"),
        SessionEvent::StorageCleaned { removed } => {
            println!("  ♻ {removed} vídeo(s) antigo(s) enviados à Lixeira (limite de armazenamento)")
        }
        SessionEvent::Engine(o) => match o {
            EngineOutput::PlayerKill { time, victim } => {
                println!("  [{}] Kill em {victim}", fmt_time(time))
            }
            EngineOutput::PlayerMultikill { time, kind } => {
                println!("  [{}] {}!", fmt_time(time), kind.label())
            }
            EngineOutput::Finalized(h) if !h.save => {
                println!("  · {} não gravado (tipo desativado)", h.kind.label())
            }
            EngineOutput::Finalized(h) => println!(
                "  ★ {} ({} kill{}) — gravando...",
                h.kind.label(),
                h.kills,
                if h.kills == 1 { "" } else { "s" }
            ),
            EngineOutput::GameEnded => {}
        },
        SessionEvent::ClipPending { seconds_left, .. } => {
            println!("    salvando em ~{:.0}s (pós-roll)", seconds_left)
        }
        SessionEvent::HighlightSaved { path, kind, seconds } => println!(
            "  ✔ {} salvo ({:.0}s): {}",
            kind.label(),
            seconds,
            path.display()
        ),
        SessionEvent::SaveFailed(e) => println!("  ✖ {e}"),
        SessionEvent::FullGameSaving => println!("  … salvando a partida completa"),
        SessionEvent::FullGameSaved { path, seconds } => println!(
            "  ✔ Partida completa salva ({:.0} min): {}",
            seconds / 60.0,
            path.display()
        ),
        SessionEvent::ConnectionLost => println!("⚠ Conexão com o jogo perdida."),
        SessionEvent::GameEnded => println!("■ Partida encerrada."),
        SessionEvent::LowDisk { free_bytes, full_game_stopped } => println!(
            "⚠ Disco quase cheio ({:.1} GB livres){}",
            free_bytes as f64 / 1e9,
            if full_game_stopped { ": partida completa desligada" } else { "" }
        ),
        SessionEvent::CaptureRestarted => println!("↻ Captura reiniciada"),
        SessionEvent::FullGameRecovered { path } => {
            println!("✔ Partida interrompida recuperada: {}", path.display())
        }
    }
}
