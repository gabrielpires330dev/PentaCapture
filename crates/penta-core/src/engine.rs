//! HighlightEngine: transforma eventos da partida em decisões de highlight.
//!
//! Regras:
//! - Só kills cujo `KillerName` é o jogador local contam.
//! - Eventos já processados (por `EventID`) são ignorados → sem duplicidade.
//! - Kills próximos formam uma *sequência*. A sequência é finalizada uma única
//!   vez (penta, janela expirada ou fim de jogo) e gera no máximo um highlight,
//!   classificado pelo maior multikill atingido.

use std::collections::HashSet;

use crate::events::{GameEvent, RawEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KillType {
    Kill = 1,
    Double = 2,
    Triple = 3,
    Quadra = 4,
    Penta = 5,
}

impl KillType {
    pub fn from_streak(n: u8) -> KillType {
        match n {
            0 | 1 => KillType::Kill,
            2 => KillType::Double,
            3 => KillType::Triple,
            4 => KillType::Quadra,
            _ => KillType::Penta,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            KillType::Kill => "Kill",
            KillType::Double => "Double Kill",
            KillType::Triple => "Triple Kill",
            KillType::Quadra => "Quadra Kill",
            KillType::Penta => "Penta Kill",
        }
    }

    pub const ALL: [KillType; 5] = [
        KillType::Kill,
        KillType::Double,
        KillType::Triple,
        KillType::Quadra,
        KillType::Penta,
    ];
}

#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Tipos que o usuário quer gravar.
    pub enabled: HashSet<KillType>,
    /// Janela entre kills para continuar a sequência (double..quadra).
    pub multikill_window: f64,
    /// Janela após um quadra para o penta.
    pub penta_window: f64,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            enabled: KillType::ALL.into_iter().collect(),
            multikill_window: 10.0,
            penta_window: 30.0,
        }
    }
}

/// Sequência finalizada.
#[derive(Debug, Clone, PartialEq)]
pub struct Highlight {
    pub kind: KillType,
    pub kills: u32,
    /// Tempo de jogo (s) do primeiro e do último kill da sequência.
    pub first_kill_time: f64,
    pub last_kill_time: f64,
    /// `true` se o tipo está habilitado e deve virar um clipe.
    pub save: bool,
}

#[derive(Debug, Clone)]
struct Sequence {
    first: f64,
    last: f64,
    kills: u32,
    max_streak: u8,
}

impl Sequence {
    fn kind(&self) -> KillType {
        KillType::from_streak(self.max_streak.max(1))
    }
}

/// Eventos observados de interesse (para log/UI).
#[derive(Debug, Clone, PartialEq)]
pub enum EngineOutput {
    PlayerKill { time: f64, victim: String },
    PlayerMultikill { time: f64, kind: KillType },
    Finalized(Highlight),
    GameEnded,
}

pub struct HighlightEngine {
    config: EngineConfig,
    player_names: Vec<String>,
    next_event_id: u64,
    current: Option<Sequence>,
}

pub fn normalize_name(s: &str) -> String {
    s.trim().to_lowercase()
}

impl HighlightEngine {
    /// `player_names`: variantes do nome do jogador (Riot ID completo, game name,
    /// summoner name). Comparação sem diferenciar maiúsculas.
    pub fn new(config: EngineConfig, player_names: &[&str]) -> Self {
        Self {
            config,
            player_names: player_names
                .iter()
                .filter(|n| !n.trim().is_empty())
                .map(|n| normalize_name(n))
                .collect(),
            next_event_id: 0,
            current: None,
        }
    }

    pub fn config(&self) -> &EngineConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: EngineConfig) {
        self.config = config;
    }

    fn is_player(&self, name: &str) -> bool {
        let n = normalize_name(name);
        if n.is_empty() {
            return false;
        }
        self.player_names.iter().any(|p| {
            *p == n
                // "Nome#TAG" vs "Nome"
                || p.split('#').next() == Some(n.as_str())
                || n.split('#').next() == Some(p.as_str())
        })
    }

    /// Processa a lista completa de eventos retornada pela API (ela sempre
    /// devolve todos os eventos da partida) e o tempo de jogo atual.
    pub fn process(&mut self, events: &[RawEvent], game_time: f64) -> Vec<EngineOutput> {
        let mut out = Vec::new();

        for ev in events {
            if ev.id < self.next_event_id {
                continue; // já processado
            }
            self.next_event_id = ev.id + 1;

            // Antes de aplicar o evento, fecha a sequência se ela já expirou.
            self.expire(ev.time, &mut out);

            match ev.parse() {
                GameEvent::ChampionKill { killer, victim } if self.is_player(&killer) => {
                    out.push(EngineOutput::PlayerKill { time: ev.time, victim });
                    match &mut self.current {
                        Some(seq) => {
                            seq.kills += 1;
                            seq.last = ev.time;
                        }
                        None => {
                            self.current = Some(Sequence {
                                first: ev.time,
                                last: ev.time,
                                kills: 1,
                                max_streak: 1,
                            })
                        }
                    }
                }
                GameEvent::Multikill { killer, streak } if self.is_player(&killer) => {
                    let kind = KillType::from_streak(streak);
                    out.push(EngineOutput::PlayerMultikill { time: ev.time, kind });
                    let seq = self.current.get_or_insert(Sequence {
                        first: ev.time,
                        last: ev.time,
                        kills: streak as u32,
                        max_streak: streak,
                    });
                    seq.max_streak = seq.max_streak.max(streak);
                    seq.last = seq.last.max(ev.time);
                    if seq.max_streak >= 5 {
                        self.finalize(&mut out);
                    }
                }
                GameEvent::GameEnd => {
                    self.finalize(&mut out);
                    out.push(EngineOutput::GameEnded);
                }
                _ => {}
            }
        }

        self.expire(game_time, &mut out);
        out
    }

    /// Tempo de jogo do primeiro kill da sequência em aberto, se houver.
    pub fn active_sequence_start(&self) -> Option<f64> {
        self.current.as_ref().map(|s| s.first)
    }

    /// Força o fechamento da sequência atual (ex.: conexão com o jogo perdida).
    pub fn flush(&mut self) -> Vec<EngineOutput> {
        let mut out = Vec::new();
        self.finalize(&mut out);
        out
    }

    /// Reinicia o estado para uma nova partida.
    pub fn reset(&mut self) {
        self.next_event_id = 0;
        self.current = None;
    }

    fn window_for(&self, seq: &Sequence) -> f64 {
        if seq.max_streak == 4 {
            self.config.penta_window
        } else {
            self.config.multikill_window
        }
    }

    fn expire(&mut self, now: f64, out: &mut Vec<EngineOutput>) {
        if let Some(seq) = &self.current {
            if now > seq.last + self.window_for(seq) {
                self.finalize(out);
            }
        }
    }

    fn finalize(&mut self, out: &mut Vec<EngineOutput>) {
        if let Some(seq) = self.current.take() {
            let kind = seq.kind();
            out.push(EngineOutput::Finalized(Highlight {
                kind,
                kills: seq.kills,
                first_kill_time: seq.first,
                last_kill_time: seq.last,
                save: self.config.enabled.contains(&kind),
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Feed {
        events: Vec<RawEvent>,
    }

    impl Feed {
        fn new() -> Self {
            Self { events: vec![] }
        }
        fn push(&mut self, name: &str, time: f64, killer: Option<&str>, streak: Option<u8>) {
            let id = self.events.len() as u64;
            self.events.push(RawEvent {
                id,
                name: name.into(),
                time,
                killer: killer.map(Into::into),
                victim: Some("Victim".into()),
                kill_streak: streak,
                result: None,
            });
        }
        fn kill(&mut self, t: f64, who: &str) {
            self.push("ChampionKill", t, Some(who), None);
        }
        fn multi(&mut self, t: f64, who: &str, n: u8) {
            self.push("Multikill", t, Some(who), Some(n));
        }
    }

    fn engine() -> HighlightEngine {
        HighlightEngine::new(EngineConfig::default(), &["Penta#BR1", "Penta"])
    }

    fn finalized(out: &[EngineOutput]) -> Vec<Highlight> {
        out.iter()
            .filter_map(|o| match o {
                EngineOutput::Finalized(h) => Some(h.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn single_kill_finalizes_after_window() {
        let mut e = engine();
        let mut f = Feed::new();
        f.kill(100.0, "Penta");
        assert!(finalized(&e.process(&f.events, 101.0)).is_empty());
        let h = finalized(&e.process(&f.events, 111.0));
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].kind, KillType::Kill);
        assert!(h[0].save);
    }

    #[test]
    fn penta_generates_exactly_one_highlight() {
        let mut e = engine();
        let mut f = Feed::new();
        let mut all = vec![];
        f.kill(100.0, "Penta");
        all.extend(e.process(&f.events, 100.5));
        f.kill(103.0, "Penta");
        f.multi(103.0, "Penta", 2);
        all.extend(e.process(&f.events, 103.5));
        f.kill(106.0, "Penta");
        f.multi(106.0, "Penta", 3);
        all.extend(e.process(&f.events, 106.5));
        f.kill(110.0, "Penta");
        f.multi(110.0, "Penta", 4);
        all.extend(e.process(&f.events, 110.5));
        // penta 25s depois do quadra (dentro da janela de 30s)
        all.extend(e.process(&f.events, 130.0));
        f.kill(135.0, "Penta");
        f.multi(135.0, "Penta", 5);
        all.extend(e.process(&f.events, 135.5));
        // polls repetidos não duplicam
        all.extend(e.process(&f.events, 200.0));
        all.extend(e.process(&f.events, 300.0));

        let h = finalized(&all);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].kind, KillType::Penta);
        assert_eq!(h[0].kills, 5);
        assert_eq!(h[0].first_kill_time, 100.0);
        assert_eq!(h[0].last_kill_time, 135.0);
    }

    #[test]
    fn ignores_other_players_kills() {
        let mut e = engine();
        let mut f = Feed::new();
        f.kill(100.0, "Ally");
        f.kill(101.0, "Enemy");
        f.multi(101.0, "Enemy", 2);
        f.kill(102.0, "Turret_T1_C_05_A");
        let out = e.process(&f.events, 500.0);
        assert!(out.is_empty());
    }

    #[test]
    fn disabled_type_is_not_saved() {
        let mut cfg = EngineConfig::default();
        cfg.enabled = [KillType::Penta].into_iter().collect();
        let mut e = HighlightEngine::new(cfg, &["Penta"]);
        let mut f = Feed::new();
        f.kill(100.0, "Penta");
        f.kill(102.0, "Penta");
        f.multi(102.0, "Penta", 2);
        let h = finalized(&e.process(&f.events, 200.0));
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].kind, KillType::Double);
        assert!(!h[0].save);
    }

    #[test]
    fn separate_sequences_are_separate_highlights() {
        let mut e = engine();
        let mut f = Feed::new();
        f.kill(100.0, "Penta");
        f.kill(200.0, "Penta");
        let h = finalized(&e.process(&f.events, 300.0));
        assert_eq!(h.len(), 2);
    }

    #[test]
    fn game_end_flushes_sequence() {
        let mut e = engine();
        let mut f = Feed::new();
        f.kill(100.0, "Penta");
        f.push("GameEnd", 101.0, None, None);
        let out = e.process(&f.events, 101.0);
        assert_eq!(finalized(&out).len(), 1);
        assert!(out.contains(&EngineOutput::GameEnded));
    }

    #[test]
    fn name_matching_is_case_and_tag_insensitive() {
        let e = HighlightEngine::new(EngineConfig::default(), &["Penta#BR1"]);
        assert!(e.is_player("penta"));
        assert!(e.is_player("PENTA#BR1"));
        assert!(!e.is_player("Pentagon"));
        assert!(!e.is_player(""));
    }
}
