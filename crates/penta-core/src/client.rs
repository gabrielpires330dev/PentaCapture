//! Cliente da Live Client Data API do League of Legends.
//! Disponível somente durante a partida em https://127.0.0.1:2999.

use std::time::Duration;

use serde::Deserialize;

use crate::events::EventData;

const BASE: &str = "https://127.0.0.1:2999/liveclientdata";

#[derive(Debug)]
pub enum ClientError {
    /// API indisponível (jogo fechado / partida não iniciada).
    Unavailable(String),
    /// Resposta inesperada (ex.: tela de carregamento retorna 404).
    BadResponse(String),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientError::Unavailable(e) => write!(f, "API indisponível: {e}"),
            ClientError::BadResponse(e) => write!(f, "resposta inválida: {e}"),
        }
    }
}

impl std::error::Error for ClientError {}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivePlayer {
    #[serde(default)]
    pub riot_id: String,
    #[serde(default)]
    pub riot_id_game_name: String,
    #[serde(default)]
    pub summoner_name: String,
}

impl ActivePlayer {
    pub fn names(&self) -> Vec<&str> {
        [
            self.riot_id.as_str(),
            self.riot_id_game_name.as_str(),
            self.summoner_name.as_str(),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerListEntry {
    #[serde(default)]
    pub champion_name: String,
    #[serde(default)]
    pub riot_id: String,
    #[serde(default)]
    pub summoner_name: String,
    #[serde(default)]
    pub team: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameStats {
    pub game_time: f64,
    #[serde(default)]
    pub game_mode: String,
}

pub struct LiveClient {
    http: reqwest::blocking::Client,
    base: String,
}

impl LiveClient {
    pub fn new() -> Self {
        let http = reqwest::blocking::Client::builder()
            // A API usa um certificado self-signed da Riot; só acessamos 127.0.0.1.
            .danger_accept_invalid_certs(true)
            .timeout(Duration::from_secs(2))
            .build()
            .expect("cliente HTTP");
        // PENTA_LIVE_URL permite apontar para um servidor simulado em testes.
        let base = std::env::var("PENTA_LIVE_URL").unwrap_or_else(|_| BASE.to_string());
        Self { http, base }
    }

    fn get<T: for<'de> Deserialize<'de>>(&self, path: &str) -> Result<T, ClientError> {
        let resp = self
            .http
            .get(format!("{}/{path}", self.base))
            .send()
            .map_err(|e| ClientError::Unavailable(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(ClientError::BadResponse(format!("HTTP {}", resp.status())));
        }
        resp.json::<T>()
            .map_err(|e| ClientError::BadResponse(e.to_string()))
    }

    pub fn active_player(&self) -> Result<ActivePlayer, ClientError> {
        self.get("activeplayer")
    }

    pub fn player_list(&self) -> Result<Vec<PlayerListEntry>, ClientError> {
        self.get("playerlist")
    }

    pub fn game_stats(&self) -> Result<GameStats, ClientError> {
        self.get("gamestats")
    }

    pub fn event_data(&self) -> Result<EventData, ClientError> {
        self.get("eventdata")
    }
}

impl Default for LiveClient {
    fn default() -> Self {
        Self::new()
    }
}
