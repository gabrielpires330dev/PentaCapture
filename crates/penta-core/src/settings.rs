//! Configurações do usuário, salvas em `%APPDATA%\PentaCapture\settings.json`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::capture::{AudioConfig, CaptureConfig};
use crate::session::SessionConfig;
use crate::{EngineConfig, KillType};

pub const PRE_ROLL_RANGE: (u32, u32) = (5, 120);
pub const POST_ROLL_RANGE: (u32, u32) = (5, 60);
pub const FPS_OPTIONS: [u32; 4] = [30, 60, 120, 144];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Events {
    pub kill: bool,
    pub double: bool,
    pub triple: bool,
    pub quadra: bool,
    pub penta: bool,
}

impl Default for Events {
    fn default() -> Self {
        Self { kill: true, double: true, triple: true, quadra: true, penta: true }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Low,
    Medium,
    High,
    Ultra,
}

/// App favorito para gravar o som, com seu próprio liga/desliga.
/// Aceita o formato antigo (só o nome do executável) ao ler o arquivo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "OtherAppRaw")]
pub struct OtherApp {
    pub exe: String,
    pub enabled: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OtherAppRaw {
    Name(String),
    Full {
        exe: String,
        #[serde(default = "yes")]
        enabled: bool,
    },
}

fn yes() -> bool {
    true
}

impl From<OtherAppRaw> for OtherApp {
    fn from(r: OtherAppRaw) -> Self {
        match r {
            OtherAppRaw::Name(exe) => OtherApp { exe, enabled: true },
            OtherAppRaw::Full { exe, enabled } => OtherApp { exe, enabled },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Chave geral da gravação automática.
    pub auto_record: bool,
    pub events: Events,
    /// Segundos antes do primeiro kill / depois do último.
    pub pre_roll: u32,
    pub post_roll: u32,
    /// Altura do vídeo (None = resolução do jogo).
    pub resolution: Option<u32>,
    pub fps: u32,
    pub quality: Quality,
    pub game_audio: bool,
    /// Volume em % (0–200).
    pub game_volume: u32,
    pub mic: bool,
    pub mic_volume: u32,
    /// Grava também o som de outros apps (Discord, TeamSpeak...).
    pub other_apps_audio: bool,
    /// Executáveis escolhidos (ex.: "Discord.exe"). Só valem com a opção ligada.
    pub other_apps: Vec<OtherApp>,
    pub output_dir: PathBuf,
    /// Limite da biblioteca em GB (None = sem limite).
    pub storage_limit_gb: Option<f64>,
    /// Grava também a partida inteira (além dos highlights).
    pub record_full_game: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_record: true,
            events: Events::default(),
            pre_roll: 15,
            post_roll: 15,
            resolution: None,
            fps: 60,
            quality: Quality::High,
            game_audio: true,
            game_volume: 100,
            mic: true,
            mic_volume: 100,
            other_apps_audio: false,
            other_apps: Vec::new(),
            output_dir: SessionConfig::default().output_dir,
            storage_limit_gb: None,
            record_full_game: false,
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
        PathBuf::from(base).join("PentaCapture").join("settings.json")
    }

    /// Carrega do disco; usa os padrões se não existir ou estiver inválido.
    pub fn load() -> Settings {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str::<Settings>(&s).ok())
            .map(Settings::sanitized)
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path();
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // escrita atômica
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    /// Ajusta valores fora dos limites permitidos.
    pub fn sanitized(mut self) -> Settings {
        self.pre_roll = self.pre_roll.clamp(PRE_ROLL_RANGE.0, PRE_ROLL_RANGE.1);
        self.post_roll = self.post_roll.clamp(POST_ROLL_RANGE.0, POST_ROLL_RANGE.1);
        if !FPS_OPTIONS.contains(&self.fps) {
            self.fps = 60;
        }
        if let Some(h) = self.resolution {
            if !(360..=2160).contains(&h) {
                self.resolution = None;
            }
        }
        self.game_volume = self.game_volume.min(200);
        self.mic_volume = self.mic_volume.min(200);
        // Nomes de executável limpos, sem repetição e sem o próprio jogo.
        let mut apps: Vec<OtherApp> = Vec::new();
        for OtherApp { exe, enabled } in self.other_apps.drain(..) {
            let a = exe.trim().to_string();
            let valid = !a.is_empty()
                && a.len() <= 260
                && !a.contains(['\\', '/', ':'])
                && !a.eq_ignore_ascii_case("League of Legends.exe");
            if valid && !apps.iter().any(|x: &OtherApp| x.exe.eq_ignore_ascii_case(&a)) {
                apps.push(OtherApp { exe: a, enabled });
            }
        }
        apps.truncate(16);
        self.other_apps = apps;
        if let Some(gb) = self.storage_limit_gb {
            if !(gb.is_finite() && gb >= 1.0) {
                self.storage_limit_gb = None;
            }
        }
        if self.output_dir.as_os_str().is_empty() {
            self.output_dir = Settings::default().output_dir;
        }
        self
    }

    /// Bitrate (Mbps) pela qualidade, ajustado à resolução e ao FPS.
    /// Referência 1080p60: baixa 8, média 14, alta 20, ultra 35.
    pub fn bitrate_mbps(&self) -> u32 {
        let base = match self.quality {
            Quality::Low => 8.0,
            Quality::Medium => 14.0,
            Quality::High => 20.0,
            Quality::Ultra => 35.0,
        };
        let h = self.resolution.unwrap_or(1080) as f64;
        let pixels = (h / 1080.0).powi(2);
        // FPS maior precisa de mais bits, mas não linearmente
        let fps = (self.fps as f64 / 60.0).powf(0.7);
        ((base * pixels * fps).round() as u32).clamp(3, 120)
    }

    /// RAM aproximada do buffer (MB) com o pré-roll configurado.
    pub fn buffer_ram_mb(&self) -> u32 {
        (self.bitrate_mbps() as f64 / 8.0 * (self.pre_roll + 2) as f64 * 1.1).round() as u32
    }

    pub fn enabled_types(&self) -> Vec<KillType> {
        let e = &self.events;
        [
            (e.kill, KillType::Kill),
            (e.double, KillType::Double),
            (e.triple, KillType::Triple),
            (e.quadra, KillType::Quadra),
            (e.penta, KillType::Penta),
        ]
        .into_iter()
        .filter_map(|(on, k)| on.then_some(k))
        .collect()
    }

    pub fn to_session_config(&self) -> SessionConfig {
        let base = SessionConfig::default();
        SessionConfig {
            recording_enabled: self.auto_record,
            engine: EngineConfig { enabled: self.enabled_types().into_iter().collect(), ..base.engine },
            capture: CaptureConfig {
                fps: self.fps,
                bitrate_mbps: self.bitrate_mbps(),
                height: self.resolution,
                audio: AudioConfig {
                    game: self.game_audio,
                    game_volume: self.game_volume as f32 / 100.0,
                    mic: self.mic,
                    mic_volume: self.mic_volume as f32 / 100.0,
                    extra_apps: if self.other_apps_audio {
                        self.other_apps.iter().filter(|a| a.enabled).map(|a| a.exe.clone()).collect()
                    } else {
                        Vec::new()
                    },
                    ..base.capture.audio
                },
                ..base.capture
            },
            pre_roll: self.pre_roll as f64,
            post_roll: self.post_roll as f64,
            output_dir: self.output_dir.clone(),
            storage_limit_bytes: self.storage_limit_gb.map(|gb| (gb * 1024f64.powi(3)) as u64),
            record_full_game: self.record_full_game,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_project_spec() {
        let s = Settings::default();
        assert_eq!((s.pre_roll, s.post_roll, s.fps), (15, 15, 60));
        assert_eq!(s.bitrate_mbps(), 20);
        assert_eq!(s.enabled_types().len(), 5);
    }

    #[test]
    fn sanitizes_out_of_range_values() {
        let s = Settings { pre_roll: 999, post_roll: 0, fps: 75, game_volume: 900, ..Default::default() }
            .sanitized();
        assert_eq!((s.pre_roll, s.post_roll, s.fps, s.game_volume), (120, 5, 60, 200));
    }

    #[test]
    fn bitrate_scales_with_resolution_and_fps() {
        let s = Settings { resolution: Some(720), ..Default::default() };
        assert!(s.bitrate_mbps() < 20);
        let s = Settings { fps: 144, ..Default::default() };
        assert!(s.bitrate_mbps() > 20);
    }

    #[test]
    fn partial_json_keeps_defaults() {
        let s: Settings = serde_json::from_str(r#"{"preRoll": 20, "events": {"kill": false}}"#).unwrap();
        assert_eq!(s.pre_roll, 20);
        assert_eq!(s.post_roll, 15);
        assert!(!s.events.kill && s.events.penta);
    }

    #[test]
    fn maps_to_session_config() {
        let s = Settings {
            events: Events { kill: false, ..Default::default() },
            game_volume: 150,
            storage_limit_gb: Some(2.0),
            ..Default::default()
        };
        let c = s.to_session_config();
        assert!(!c.engine.enabled.contains(&KillType::Kill));
        assert_eq!(c.capture.audio.game_volume, 1.5);
        assert_eq!(c.storage_limit_bytes, Some(2 * 1024 * 1024 * 1024));
    }

    #[test]
    fn other_apps_only_apply_when_enabled() {
        let mut s = Settings {
            other_apps: [" Discord.exe ", "discord.exe", "League of Legends.exe", "a\\b.exe", "", "Spotify.exe"]
                .iter()
                .map(|e| OtherApp { exe: e.to_string(), enabled: true })
                .collect(),
            ..Settings::default()
        }
        .sanitized();
        s.other_apps[1].enabled = false; // Spotify favorito, mas desligado
        let names: Vec<_> = s.other_apps.iter().map(|a| a.exe.as_str()).collect();
        assert_eq!(names, ["Discord.exe", "Spotify.exe"]);
        assert!(s.to_session_config().capture.audio.extra_apps.is_empty());
        s.other_apps_audio = true;
        assert_eq!(s.to_session_config().capture.audio.extra_apps, ["Discord.exe"]);
    }

    #[test]
    fn reads_old_and_new_other_apps_format() {
        let s: Settings = serde_json::from_str(
            r#"{"otherApps":["Discord.exe",{"exe":"Spotify.exe","enabled":false}]}"#,
        )
        .unwrap();
        assert_eq!(
            s.other_apps,
            [
                OtherApp { exe: "Discord.exe".into(), enabled: true },
                OtherApp { exe: "Spotify.exe".into(), enabled: false },
            ]
        );
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains(r#"{"exe":"Spotify.exe","enabled":false}"#));
    }
}
