//! Teste da Etapa 2: captura contínua + "salvar últimos N segundos".
//!
//! Uso:
//!   penta-cli capture                 captura a janela do LoL
//!   penta-cli capture --monitor 0     captura o monitor 0
//!   opções: --secs 60 --fps 60 --mbps 20 --height 1080 --out <pasta>
//!           --no-mic --no-game-audio --game-vol 1.0 --mic-vol 1.0
//!           --audio-exe <processo> (padrão: League of Legends.exe)

use std::io::BufRead;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use penta_core::capture::{CaptureConfig, Recorder, Source};

fn arg<T: std::str::FromStr>(args: &[String], name: &str) -> Option<T> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
}

fn default_out() -> PathBuf {
    let home = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join("Videos").join("PentaCapture")
}

pub fn run(args: &[String]) {
    let mut cfg = CaptureConfig::default();
    if let Some(m) = arg::<u32>(args, "--monitor") {
        cfg.source = Source::Monitor(m);
    }
    cfg.buffer_secs = arg(args, "--secs").unwrap_or(60);
    cfg.fps = arg(args, "--fps").unwrap_or(60);
    cfg.bitrate_mbps = arg(args, "--mbps").unwrap_or(20);
    cfg.height = arg(args, "--height");
    cfg.audio.game = !args.iter().any(|a| a == "--no-game-audio");
    cfg.audio.mic = !args.iter().any(|a| a == "--no-mic");
    cfg.audio.game_volume = arg(args, "--game-vol").unwrap_or(1.0);
    cfg.audio.mic_volume = arg(args, "--mic-vol").unwrap_or(1.0);
    if let Some(exe) = arg::<String>(args, "--audio-exe") {
        cfg.audio.game_exe = exe;
    }
    let out_dir: PathBuf = arg(args, "--out").unwrap_or_else(default_out);

    println!("PentaCapture — teste de captura");
    println!("Fonte: {:?} | {} fps | {} Mbps | buffer {}s", cfg.source, cfg.fps, cfg.bitrate_mbps, cfg.buffer_secs);

    let Some(mut rec) = start_when_ready(&mut cfg) else { return };
    println!("Encoder: {}", rec.encoder.name());
    let t = &rec.audio_tracks;
    println!(
        "Áudio: jogo {} | microfone {}",
        if t.game.is_some() { "✔" } else { "✖" },
        if t.mic.is_some() { "✔" } else { "✖" }
    );
    for w in &rec.warnings {
        println!("⚠ {w}");
    }
    println!("[Enter] salvar últimos {}s   |   q + [Enter] sair\n", cfg.buffer_secs);

    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });

    let mut n = 0;
    loop {
        if let Err(e) = rec.check() {
            if rec.buffered().0.as_secs() > 0 {
                println!("\n■ Captura encerrada (janela do jogo fechou). Salvando o buffer...");
                n += 1;
                save(&rec, cfg.buffer_secs, &out_dir, n);
            } else {
                eprintln!("\n✖ {e}");
            }
            return;
        }
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(l) if l.trim().eq_ignore_ascii_case("q") => break,
            Ok(_) => {
                n += 1;
                save(&rec, cfg.buffer_secs, &out_dir, n);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let (span, bytes) = rec.buffered();
                print!(
                    "\r  buffer: {:>3}s | {:>5.1} MB em RAM   ",
                    span.as_secs(),
                    bytes as f64 / 1_048_576.0
                );
                use std::io::Write;
                let _ = std::io::stdout().flush();
            }
            Err(_) => break,
        }
    }
    println!("\nEncerrando captura.");
}

fn save(rec: &Recorder, secs: u64, out_dir: &std::path::Path, n: u32) {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let t = std::time::Instant::now();
    match rec.save_last(secs, &out_dir.join(format!("teste_{ts}_{n}.mp4"))) {
        Ok(p) => println!("
✔ salvo em {} ({} ms)", p.display(), t.elapsed().as_millis()),
        Err(e) => eprintln!("
✖ {e}"),
    }
}

/// Tenta iniciar a captura até a janela do jogo existir.
fn start_when_ready(cfg: &mut CaptureConfig) -> Option<Recorder> {
    let mut waiting = false;
    loop {
        let mut rec = match Recorder::start(cfg) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("✖ {e}");
                return None;
            }
        };
        cfg.encoder = Some(rec.encoder); // não refaz a detecção a cada tentativa
        std::thread::sleep(Duration::from_millis(1500));
        if rec.check().is_ok() {
            if waiting {
                println!("
▶ Janela do jogo encontrada.");
            }
            return Some(rec);
        }
        if !waiting {
            println!("Aguardando a janela do jogo (entre na partida)...");
            waiting = true;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}
