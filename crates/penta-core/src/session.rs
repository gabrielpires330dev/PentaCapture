//! Sessão automática: detecta a partida, mantém a captura ligada e transforma
//! highlights finalizados em clipes salvos — sem intervenção do usuário.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::capture::{CaptureConfig, Encoder, Recorder};
use crate::client::{ActivePlayer, LiveClient};
use crate::engine::normalize_name;
use crate::{EngineConfig, EngineOutput, Highlight, HighlightEngine, KillType};

#[derive(Debug, Clone)]
pub struct SessionConfig {
    pub engine: EngineConfig,
    pub capture: CaptureConfig,
    /// Segundos antes do primeiro kill.
    pub pre_roll: f64,
    /// Segundos depois do último kill.
    pub post_roll: f64,
    pub output_dir: PathBuf,
    /// Chave geral: se falso, a partida é acompanhada mas nada é gravado.
    pub recording_enabled: bool,
    /// Limite da biblioteca; os vídeos mais antigos vão para a Lixeira.
    pub storage_limit_bytes: Option<u64>,
    /// Além dos highlights, grava a partida inteira num MP4.
    pub record_full_game: bool,
}

impl Default for SessionConfig {
    fn default() -> Self {
        let home = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
        Self {
            engine: EngineConfig::default(),
            capture: CaptureConfig::default(),
            pre_roll: 15.0,
            post_roll: 15.0,
            output_dir: PathBuf::from(home).join("Videos").join("PentaCapture"),
            recording_enabled: true,
            record_full_game: false,
            storage_limit_bytes: None,
        }
    }
}

/// Eventos para a interface (log, bandeja, notificações).
#[derive(Debug, Clone)]
pub enum SessionEvent {
    WaitingForGame,
    GameDetected { player: String, champion: String, mode: String },
    RecordingStarted { encoder: Encoder, game_audio: bool, mic: bool, warnings: Vec<String> },
    RecordingFailed(String),
    /// Gravação automática desligada nas configurações.
    RecordingDisabled,
    /// Vídeos antigos enviados à Lixeira pelo limite de armazenamento.
    StorageCleaned { removed: usize },
    Engine(EngineOutput),
    ClipPending { kind: KillType, seconds_left: f64 },
    HighlightSaved { path: PathBuf, kind: KillType, seconds: f64 },
    /// Convertendo a gravação da partida completa (pode levar alguns segundos).
    FullGameSaving,
    FullGameSaved { path: PathBuf, seconds: f64 },
    SaveFailed(String),
    ConnectionLost,
    GameEnded,
}

/// Metadados gravados ao lado de cada vídeo (`.json`), usados pela biblioteca.
#[derive(Debug, Clone, Serialize)]
pub struct ClipMetadata {
    /// Partida a que o clipe pertence (ver `library::GameRecord`).
    pub game_id: String,
    pub game_started_at: String,
    pub kind: String,
    pub kills: u32,
    pub champion: String,
    pub player: String,
    pub game_mode: String,
    /// Data/hora local do salvamento (RFC 3339).
    pub recorded_at: String,
    /// Tempo de jogo (s) do primeiro e do último kill.
    pub first_kill_game_time: f64,
    pub last_kill_game_time: f64,
    pub duration_secs: f64,
}

#[derive(Debug, Clone)]
pub struct PendingClip {
    pub from: Instant,
    pub to: Instant,
    pub highlight: Highlight,
}

/// Converte tempo de jogo em instantes do relógio do vídeo e decide quando
/// cada clipe pode ser salvo. Lógica pura (testável sem o jogo).
#[derive(Debug)]
pub struct ClipPlanner {
    pre_roll: f64,
    post_roll: f64,
    /// Último par (tempo de jogo, instante local) observado.
    anchor: Option<(f64, Instant)>,
    /// Instante local em que cada kill do jogador foi visto pela primeira vez.
    /// Preferido à conversão por `gameTime`: na Ferramenta de Treino o relógio
    /// do jogo e o `EventTime` nem sempre andam juntos.
    observed: Vec<(f64, Instant)>,
    pending: Vec<PendingClip>,
}

impl ClipPlanner {
    pub fn new(pre_roll: f64, post_roll: f64) -> Self {
        Self { pre_roll, post_roll, anchor: None, observed: Vec::new(), pending: Vec::new() }
    }

    /// Registra o instante em que um kill (pelo `EventTime`) foi observado.
    pub fn observe_kill(&mut self, event_time: f64, now: Instant) {
        if self.observed.len() > 64 {
            self.observed.remove(0);
        }
        self.observed.push((event_time, now));
    }

    fn kill_instant(&self, event_time: f64) -> Option<Instant> {
        self.observed
            .iter()
            .rev()
            .find(|(t, _)| (t - event_time).abs() < 0.01)
            .map(|(_, at)| *at)
            .or_else(|| self.to_instant(event_time))
    }

    pub fn sync(&mut self, game_time: f64, now: Instant) {
        self.anchor = Some((game_time, now));
    }

    pub fn to_instant(&self, game_time: f64) -> Option<Instant> {
        let (g, at) = self.anchor?;
        let d = game_time - g;
        if d >= 0.0 {
            Some(at + Duration::from_secs_f64(d))
        } else {
            at.checked_sub(Duration::from_secs_f64(-d))
        }
    }

    /// Agenda o clipe de um highlight finalizado (se for para salvar).
    pub fn schedule(&mut self, h: &Highlight) -> bool {
        if !h.save {
            return false;
        }
        let pre = Duration::from_secs_f64(self.pre_roll);
        let post = Duration::from_secs_f64(self.post_roll);
        let (Some(from), Some(to)) = (
            self.kill_instant(h.first_kill_time).map(|i| i.checked_sub(pre).unwrap_or(i)),
            self.kill_instant(h.last_kill_time).map(|i| i + post),
        ) else {
            return false;
        };
        self.pending.push(PendingClip { from, to, highlight: h.clone() });
        true
    }

    /// Clipes cujo pós-roll já terminou.
    pub fn take_due(&mut self, now: Instant) -> Vec<PendingClip> {
        let (due, rest) = self.pending.drain(..).partition(|c| c.to <= now);
        self.pending = rest;
        due
    }

    /// Todos os clipes pendentes (fim de jogo / conexão perdida).
    pub fn take_all(&mut self) -> Vec<PendingClip> {
        std::mem::take(&mut self.pending)
    }

    pub fn pending(&self) -> &[PendingClip] {
        &self.pending
    }

    /// Quantos segundos o buffer precisa reter agora para não perder o
    /// pré-roll de sequências em aberto ou clipes pendentes.
    pub fn required_buffer_secs(&self, now: Instant, active_seq_start: Option<f64>) -> u64 {
        let mut need = self.pre_roll;
        let mut consider = |from: Option<Instant>| {
            if let Some(f) = from {
                need = need.max(now.saturating_duration_since(f).as_secs_f64());
            }
        };
        for c in &self.pending {
            consider(Some(c.from));
        }
        let pre = Duration::from_secs_f64(self.pre_roll);
        consider(
            active_seq_start
                .and_then(|t| self.kill_instant(t))
                .and_then(|i| i.checked_sub(pre)),
        );
        need.ceil() as u64 + 2
    }
}


fn clip_path(folder: &Path, kind: KillType) -> PathBuf {
    let hl = folder.join(crate::library::HIGHLIGHTS_DIR);
    let _ = std::fs::create_dir_all(&hl);
    let at = chrono::Local::now().format("%Hh%Mm%Ss");
    crate::library::unique(hl.join(format!("{at} {}.mp4", kind.label())))
}

fn champion_of(client: &LiveClient, me: &ActivePlayer) -> String {
    let names: Vec<String> = me.names().iter().map(|n| normalize_name(n)).collect();
    client
        .player_list()
        .ok()
        .and_then(|list| {
            list.into_iter().find(|p| {
                names.contains(&normalize_name(&p.riot_id))
                    || names.contains(&normalize_name(&p.summoner_name))
            })
        })
        .map(|p| p.champion_name)
        .unwrap_or_else(|| "Desconhecido".into())
}

struct GameInfo {
    /// Identificador da partida (data/hora local de início).
    id: String,
    started_at: String,
    started: chrono::DateTime<chrono::Local>,
    player: String,
    champion: String,
    mode: String,
    /// Pasta da partida, criada só quando o primeiro vídeo é salvo.
    folder: std::cell::OnceCell<PathBuf>,
}

impl GameInfo {
    fn folder(&self, dir: &Path) -> PathBuf {
        self.folder
            .get_or_init(|| {
                let name = crate::library::game_folder_name(&self.champion, &self.started);
                crate::library::create_game_folder(dir, &name).unwrap_or_else(|_| dir.join(name))
            })
            .clone()
    }
}

fn save_clip(
    rec: &Recorder,
    clip: &PendingClip,
    info: &GameInfo,
    dir: &Path,
    limit: Option<u64>,
    emit: &mut impl FnMut(SessionEvent),
) {
    let h = &clip.highlight;
    let path = clip_path(&info.folder(dir), h.kind);
    // Duração real: o buffer pode não cobrir todo o pré-roll (início da
    // partida) nem todo o pós-roll (jogo fechou antes).
    let start = rec.buffer_start().map_or(clip.from, |b| b.max(clip.from));
    let end = clip.to.min(rec.buffer_end().unwrap_or(clip.to));
    match rec.save_range(clip.from, clip.to, &path) {
        Ok(p) => {
            let secs = end.saturating_duration_since(start).as_secs_f64().round();
            let meta = ClipMetadata {
                game_id: info.id.clone(),
                game_started_at: info.started_at.clone(),
                kind: h.kind.label().into(),
                kills: h.kills,
                champion: info.champion.clone(),
                player: info.player.clone(),
                game_mode: info.mode.clone(),
                recorded_at: chrono::Local::now().to_rfc3339(),
                first_kill_game_time: h.first_kill_time,
                last_kill_game_time: h.last_kill_time,
                duration_secs: secs,
            };
            if let Ok(json) = serde_json::to_string_pretty(&meta) {
                let _ = crate::library::write_meta(&p, &json);
            }
            emit(SessionEvent::HighlightSaved { path: p.clone(), kind: h.kind, seconds: secs });
            if let Some(limit) = limit {
                match crate::library::enforce_limit(dir, limit, &p) {
                    Ok(0) => {}
                    Ok(n) => emit(SessionEvent::StorageCleaned { removed: n }),
                    Err(e) => emit(SessionEvent::SaveFailed(format!("limite de armazenamento: {e}"))),
                }
            }
        }
        Err(e) => emit(SessionEvent::SaveFailed(e.to_string())),
    }
}

/// Converte a gravação contínua (`.ts`) no MP4 da partida completa.
fn finish_full_game(
    cfg: &SessionConfig,
    info: &GameInfo,
    ts: &Path,
    titles: &[&str],
    elapsed: Duration,
    emit: &mut impl FnMut(SessionEvent),
) {
    let size = std::fs::metadata(ts).map(|m| m.len()).unwrap_or(0);
    if size < 1024 * 1024 {
        let _ = std::fs::remove_file(ts);
        return;
    }
    emit(SessionEvent::FullGameSaving);
    let out = crate::library::unique(
        info.folder(&cfg.output_dir).join(format!("{}.mp4", crate::library::FULL_GAME_KIND)),
    );
    match crate::capture::remux_file(&cfg.capture.ffmpeg, ts, &out, titles) {
        Ok(p) => {
            let _ = std::fs::remove_file(ts);
            if let Some(d) = ts.parent() {
                let _ = std::fs::remove_dir(d); // só remove se estiver vazia
            }
            let secs = elapsed.as_secs_f64().round();
            let meta = ClipMetadata {
                game_id: info.id.clone(),
                game_started_at: info.started_at.clone(),
                kind: crate::library::FULL_GAME_KIND.into(),
                kills: 0,
                champion: info.champion.clone(),
                player: info.player.clone(),
                game_mode: info.mode.clone(),
                recorded_at: chrono::Local::now().to_rfc3339(),
                first_kill_game_time: 0.0,
                last_kill_game_time: 0.0,
                duration_secs: secs,
            };
            if let Ok(json) = serde_json::to_string_pretty(&meta) {
                let _ = crate::library::write_meta(&p, &json);
            }
            emit(SessionEvent::FullGameSaved { path: p.clone(), seconds: secs });
            if let Some(limit) = cfg.storage_limit_bytes {
                if let Ok(n) = crate::library::enforce_limit(&cfg.output_dir, limit, &p) {
                    if n > 0 {
                        emit(SessionEvent::StorageCleaned { removed: n });
                    }
                }
            }
        }
        // O .ts fica na pasta `.recording` para não perder a partida.
        Err(e) => emit(SessionEvent::SaveFailed(format!("partida completa: {e}"))),
    }
}

/// Inicia a captura, tentando por até `timeout` (a janela do jogo pode
/// demorar a aparecer após a API responder).
fn start_recorder(cfg: &mut CaptureConfig, timeout: Duration, stop: &AtomicBool) -> Result<Recorder, String> {
    let deadline = Instant::now() + timeout;
    loop {
        let mut rec = Recorder::start(cfg).map_err(|e| e.to_string())?;
        cfg.encoder = Some(rec.encoder);
        sleep(Duration::from_millis(1500));
        match rec.check() {
            Ok(()) => return Ok(rec),
            Err(e) if Instant::now() >= deadline || stop.load(Ordering::Relaxed) => {
                return Err(e.to_string())
            }
            Err(_) => sleep(Duration::from_secs(2)),
        }
    }
}

/// Loop principal. Roda até `stop` ser sinalizado.
/// `config` é consultada no início de cada partida, então mudanças nas
/// configurações valem a partir da próxima partida.
pub fn run(
    config: impl Fn() -> SessionConfig,
    stop: &AtomicBool,
    mut emit: impl FnMut(SessionEvent),
) {
    let client = LiveClient::new();
    while !stop.load(Ordering::Relaxed) {
        emit(SessionEvent::WaitingForGame);
        let me = loop {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            match client.active_player() {
                Ok(p) if !p.names().is_empty() => break p,
                _ => sleep(Duration::from_secs(2)),
            }
        };
        let mut cfg = config();
        let now = chrono::Local::now();
        let info = GameInfo {
            id: now.format("%Y%m%d-%H%M%S").to_string(),
            started_at: now.to_rfc3339(),
            started: now,
            folder: std::cell::OnceCell::new(),
            player: if me.riot_id.is_empty() { me.summoner_name.clone() } else { me.riot_id.clone() },
            champion: champion_of(&client, &me),
            mode: client.game_stats().map(|s| s.game_mode).unwrap_or_default(),
        };
        emit(SessionEvent::GameDetected {
            player: info.player.clone(),
            champion: info.champion.clone(),
            mode: info.mode.clone(),
        });

        cfg.capture.buffer_secs = cfg.pre_roll.ceil() as u64;
        let full_ts = (cfg.recording_enabled && cfg.record_full_game)
            .then(|| cfg.output_dir.join(".recording").join(format!("{}.ts", info.id)));
        cfg.capture.full_recording = full_ts.clone();
        let rec_started = Instant::now();
        let started = if cfg.recording_enabled {
            Some(start_recorder(&mut cfg.capture, Duration::from_secs(90), stop))
        } else {
            emit(SessionEvent::RecordingDisabled);
            None
        };
        let mut rec = match started {
            None => None,
            Some(r) => match r {
            Ok(r) => {
                emit(SessionEvent::RecordingStarted {
                    encoder: r.encoder,
                    game_audio: r.audio_tracks.game.is_some(),
                    mic: r.audio_tracks.mic.is_some(),
                    warnings: r.warnings.clone(),
                });
                Some(r)
            }
            Err(e) => {
                emit(SessionEvent::RecordingFailed(e));
                None
            }
            },
        };

        let enabled = || config().recording_enabled;
        let result = play_game(&cfg, &client, &mut rec, &info, stop, &enabled, &mut emit);
        let titles = rec.as_ref().map(|r| r.audio_tracks.titles()).unwrap_or_default();
        drop(rec); // libera o buffer, encerra o FFmpeg e fecha o arquivo da partida
        if let Some(ts) = full_ts {
            finish_full_game(&cfg, &info, &ts, &titles, rec_started.elapsed(), &mut emit);
        }
        // Resumo da partida (só se algo foi gravado: a pasta existe).
        if let Some(folder) = info.folder.get() {
            let _ = crate::library::write_game_record(
                folder,
                &crate::library::GameRecord {
                    id: info.id.clone(),
                    champion: info.champion.clone(),
                    game_mode: info.mode.clone(),
                    started_at: info.started_at.clone(),
                    ended_at: chrono::Local::now().to_rfc3339(),
                    result,
                },
            );
        }

        // Espera a API sair do ar para não reprocessar a mesma partida.
        while client.game_stats().is_ok() && !stop.load(Ordering::Relaxed) {
            sleep(Duration::from_secs(2));
        }
    }
}

fn play_game(
    cfg: &SessionConfig,
    client: &LiveClient,
    rec: &mut Option<Recorder>,
    info: &GameInfo,
    stop: &AtomicBool,
    enabled: &dyn Fn() -> bool,
    emit: &mut impl FnMut(SessionEvent),
) -> Option<String> {
    let names = [info.player.as_str()];
    let mut result: Option<String> = None;
    let mut engine = HighlightEngine::new(cfg.engine.clone(), &names);
    let mut planner = ClipPlanner::new(cfg.pre_roll, cfg.post_roll);
    let mut failures = 0;
    let mut last_keep = 0;

    let flush_all = |planner: &mut ClipPlanner, rec: &Option<Recorder>, emit: &mut dyn FnMut(SessionEvent)| {
        let mut e = |ev| emit(ev);
        for c in planner.take_all() {
            if let Some(r) = rec {
                save_clip(r, &c, info, &cfg.output_dir, cfg.storage_limit_bytes, &mut e);
            }
        }
    };

    loop {
        if stop.load(Ordering::Relaxed) {
            for o in engine.flush() {
                if let EngineOutput::Finalized(h) = &o {
                    planner.schedule(h);
                }
            }
            flush_all(&mut planner, rec, emit);
            return result;
        }

        // Gravação pausada no meio da partida (bandeja / painel): salva o que
        // já estava pendente e encerra a captura agora.
        if rec.is_some() && !enabled() {
            for o in engine.flush() {
                if let EngineOutput::Finalized(h) = &o {
                    planner.schedule(h);
                }
            }
            flush_all(&mut planner, rec, emit);
            *rec = None;
            emit(SessionEvent::RecordingDisabled);
        }

        // Captura caiu (ex.: janela do jogo fechou) → salva o que der.
        if let Some(r) = rec.as_mut() {
            if r.check().is_err() {
                for o in engine.flush() {
                    if let EngineOutput::Finalized(h) = &o {
                        planner.schedule(h);
                    }
                    emit(SessionEvent::Engine(o));
                }
                flush_all(&mut planner, rec, emit);
                emit(SessionEvent::GameEnded);
                return result;
            }
        }

        let res = client.game_stats().and_then(|s| client.event_data().map(|e| (s, e)));
        let now = Instant::now();
        let (stats, data) = match res {
            Ok(v) => {
                failures = 0;
                v
            }
            Err(_) => {
                failures += 1;
                if failures >= 5 {
                    emit(SessionEvent::ConnectionLost);
                    for o in engine.flush() {
                        if let EngineOutput::Finalized(h) = &o {
                            planner.schedule(h);
                        }
                        emit(SessionEvent::Engine(o));
                    }
                    flush_all(&mut planner, rec, emit);
                    return result;
                }
                sleep(Duration::from_secs(1));
                continue;
            }
        };
        planner.sync(stats.game_time, now);
        if let Some(r) = data
            .events
            .iter()
            .rev()
            .find(|e| e.name == "GameEnd")
            .and_then(|e| e.result.clone())
        {
            result = Some(r);
        }

        let mut ended = false;
        for o in engine.process(&data.events, stats.game_time) {
            match &o {
                EngineOutput::PlayerKill { time, .. } => planner.observe_kill(*time, now),
                EngineOutput::Finalized(h) => {
                    if planner.schedule(h) {
                        let left = planner
                            .pending()
                            .last()
                            .map(|c| c.to.saturating_duration_since(now).as_secs_f64())
                            .unwrap_or(0.0);
                        emit(SessionEvent::Engine(o.clone()));
                        emit(SessionEvent::ClipPending { kind: h.kind, seconds_left: left });
                        continue;
                    }
                }
                EngineOutput::GameEnded => ended = true,
                _ => {}
            }
            emit(SessionEvent::Engine(o));
        }

        // Ajusta a retenção do buffer para cobrir sequências em andamento.
        if let Some(r) = rec.as_ref() {
            let keep = planner.required_buffer_secs(now, engine.active_sequence_start());
            if keep != last_keep {
                r.set_buffer_secs(keep);
                last_keep = keep;
            }
            let mut e = |ev| emit(ev);
            for c in planner.take_due(now) {
                save_clip(r, &c, info, &cfg.output_dir, cfg.storage_limit_bytes, &mut e);
            }
        }

        if ended {
            flush_all(&mut planner, rec, emit);
            emit(SessionEvent::GameEnded);
            return result;
        }
        sleep(Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hl(first: f64, last: f64, save: bool) -> Highlight {
        Highlight { kind: KillType::Double, kills: 2, first_kill_time: first, last_kill_time: last, save }
    }

    #[test]
    fn maps_game_time_to_clock() {
        let t0 = Instant::now() + Duration::from_secs(1000);
        let mut p = ClipPlanner::new(60.0, 30.0);
        p.sync(500.0, t0);
        assert_eq!(p.to_instant(490.0), Some(t0 - Duration::from_secs(10)));
        assert_eq!(p.to_instant(530.0), Some(t0 + Duration::from_secs(30)));
    }

    #[test]
    fn clip_is_due_only_after_post_roll() {
        let t0 = Instant::now() + Duration::from_secs(1000);
        let mut p = ClipPlanner::new(60.0, 30.0);
        p.sync(300.0, t0);
        assert!(p.schedule(&hl(290.0, 295.0, true)));
        assert!(!p.schedule(&hl(290.0, 295.0, false)));
        // fim = 295 + 30 = 325 → t0 + 25s
        assert!(p.take_due(t0 + Duration::from_secs(24)).is_empty());
        let due = p.take_due(t0 + Duration::from_secs(25));
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].from, t0 - Duration::from_secs(70));
        assert!(p.pending().is_empty());
    }

    #[test]
    fn buffer_grows_to_hold_pre_roll_of_open_sequence() {
        let t0 = Instant::now() + Duration::from_secs(1000);
        let mut p = ClipPlanner::new(60.0, 30.0);
        p.sync(400.0, t0);
        assert_eq!(p.required_buffer_secs(t0, None), 62);
        // sequência começou há 40s → precisa de 60 + 40
        assert_eq!(p.required_buffer_secs(t0, Some(360.0)), 102);
    }

    #[test]
    fn observed_kill_time_wins_over_game_clock() {
        let t0 = Instant::now() + Duration::from_secs(1000);
        let mut p = ClipPlanner::new(60.0, 30.0);
        // gameTime atrasado 20s em relação ao EventTime
        p.sync(85.0, t0);
        p.observe_kill(105.0, t0);
        p.observe_kill(107.0, t0 + Duration::from_secs(2));
        assert!(p.schedule(&hl(105.0, 107.0, true)));
        let c = &p.pending()[0];
        assert_eq!(c.from, t0 - Duration::from_secs(60));
        assert_eq!(c.to, t0 + Duration::from_secs(32));
    }

}
