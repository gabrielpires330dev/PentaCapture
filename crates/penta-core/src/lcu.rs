//! Cliente da API local do cliente do LoL (LCU): histórico de partidas e
//! imagens (campeões, itens, feitiços). Só funciona com o cliente aberto.
//!
//! As credenciais vêm do `lockfile` na pasta de instalação do cliente:
//! `LeagueClient:<pid>:<porta>:<senha>:https`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use crate::capture::audio::find_process;

#[derive(Debug, Clone)]
struct Creds {
    port: u16,
    password: String,
}

/// Caminho completo do executável de um processo.
fn process_path(pid: u32) -> Option<PathBuf> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

fn read_creds() -> Option<Creds> {
    let pid = find_process("LeagueClientUx.exe").or_else(|| find_process("LeagueClient.exe"))?;
    let exe = process_path(pid)?;
    let lock = std::fs::read_to_string(exe.parent()?.join("lockfile")).ok()?;
    let parts: Vec<&str> = lock.trim().split(':').collect();
    if parts.len() < 5 {
        return None;
    }
    Some(Creds { port: parts[2].parse().ok()?, password: parts[3].to_string() })
}

pub struct Lcu {
    http: reqwest::blocking::Client,
    creds: Mutex<Option<Creds>>,
    /// itens/feitiços: id → caminho do ícone (carregado uma vez).
    item_icons: Mutex<HashMap<i64, String>>,
    spell_icons: Mutex<HashMap<i64, String>>,
    queue_names: Mutex<HashMap<i64, String>>,
    /// (mapId, gameMode) → nome; gameMode vazio = nome genérico do mapa.
    map_names: Mutex<HashMap<(i64, String), String>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchSummary {
    pub game_id: i64,
    /// Início da partida (epoch ms).
    pub creation_ms: i64,
    pub duration_secs: i64,
    pub queue_name: String,
    pub map_name: String,
    pub game_mode: String,
    pub champion_id: i64,
    pub champ_level: i64,
    pub win: bool,
    /// Partida encerrada antes da hora (remake).
    pub remake: bool,
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
    pub cs: i64,
    pub gold: i64,
    /// Caminhos LCU dos ícones (vazio = slot vazio). 7 itens, o último é o amuleto.
    pub items: Vec<String>,
    pub spells: Vec<String>,
    pub champion_icon: String,
}

fn i(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(Value::as_i64).unwrap_or(0)
}

impl Lcu {
    pub fn new() -> Self {
        Self {
            http: reqwest::blocking::Client::builder()
                .danger_accept_invalid_certs(true) // certificado próprio da Riot, só 127.0.0.1
                .timeout(Duration::from_secs(8))
                .build()
                .expect("cliente HTTP"),
            creds: Mutex::new(None),
            item_icons: Mutex::default(),
            spell_icons: Mutex::default(),
            queue_names: Mutex::default(),
            map_names: Mutex::default(),
        }
    }

    fn creds(&self, refresh: bool) -> Result<Creds, String> {
        let mut c = self.creds.lock().unwrap();
        if refresh || c.is_none() {
            *c = read_creds();
        }
        c.clone().ok_or_else(|| "cliente do League of Legends não está aberto".into())
    }

    /// GET bruto (bytes + content-type). Refaz as credenciais se o cliente reiniciou.
    pub fn get_bytes(&self, path: &str) -> Result<(Vec<u8>, String), String> {
        for attempt in 0..2 {
            let c = self.creds(attempt > 0)?;
            let res = self
                .http
                .get(format!("https://127.0.0.1:{}{path}", c.port))
                .basic_auth("riot", Some(&c.password))
                .send();
            match res {
                Ok(r) if r.status().is_success() => {
                    let ct = r
                        .headers()
                        .get(reqwest::header::CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("application/octet-stream")
                        .to_string();
                    return r.bytes().map(|b| (b.to_vec(), ct)).map_err(|e| e.to_string());
                }
                Ok(r) if attempt == 1 => return Err(format!("HTTP {}", r.status())),
                Err(e) if attempt == 1 => return Err(format!("cliente indisponível: {e}")),
                _ => continue,
            }
        }
        unreachable!()
    }

    fn get_json(&self, path: &str) -> Result<Value, String> {
        let (b, _) = self.get_bytes(path)?;
        serde_json::from_slice(&b).map_err(|e| e.to_string())
    }

    fn load_lookups(&self) {
        let mut items = self.item_icons.lock().unwrap();
        if items.is_empty() {
            if let Ok(Value::Array(list)) = self.get_json("/lol-game-data/assets/v1/items.json") {
                for it in list {
                    if let Some(p) = it.get("iconPath").and_then(Value::as_str) {
                        items.insert(i(&it, "id"), p.to_string());
                    }
                }
            }
        }
        let mut spells = self.spell_icons.lock().unwrap();
        if spells.is_empty() {
            if let Ok(Value::Array(list)) = self.get_json("/lol-game-data/assets/v1/summoner-spells.json") {
                for it in list {
                    if let Some(p) = it.get("iconPath").and_then(Value::as_str) {
                        spells.insert(i(&it, "id"), p.to_string());
                    }
                }
            }
        }
        let mut queues = self.queue_names.lock().unwrap();
        if queues.is_empty() {
            if let Ok(Value::Array(list)) = self.get_json("/lol-game-queues/v1/queues") {
                for q in list {
                    let name = ["description", "name", "shortName"]
                        .iter()
                        .find_map(|k| q.get(*k).and_then(Value::as_str).filter(|s| !s.is_empty()))
                        .unwrap_or_default();
                    queues.insert(i(&q, "id"), name.to_string());
                }
            }
        }
        let mut maps = self.map_names.lock().unwrap();
        if maps.is_empty() {
            if let Ok(Value::Array(list)) = self.get_json("/lol-maps/v2/maps") {
                for m in list {
                    if let Some(n) = m.get("name").and_then(Value::as_str) {
                        let mode = m.get("gameMode").and_then(Value::as_str).unwrap_or_default();
                        maps.entry((i(&m, "id"), mode.to_string())).or_insert_with(|| n.to_string());
                        maps.entry((i(&m, "id"), String::new())).or_insert_with(|| n.to_string());
                    }
                }
            }
        }
    }

    /// Últimas partidas do jogador logado (mais recente primeiro).
    pub fn match_history(&self, count: usize) -> Result<Vec<MatchSummary>, String> {
        let v = self.get_json(&format!(
            "/lol-match-history/v1/products/lol/current-summoner/matches?begIndex=0&endIndex={}",
            count.saturating_sub(1)
        ))?;
        self.load_lookups();
        let items = self.item_icons.lock().unwrap();
        let spells = self.spell_icons.lock().unwrap();
        let queues = self.queue_names.lock().unwrap();
        let maps = self.map_names.lock().unwrap();

        let games = v.pointer("/games/games").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut out: Vec<MatchSummary> = games
            .iter()
            .filter_map(|g| {
                let p = g.pointer("/participants/0")?;
                let st = p.get("stats")?;
                let icon = |id: i64, map: &HashMap<i64, String>| map.get(&id).cloned().unwrap_or_default();
                let champ = i(p, "championId");
                Some(MatchSummary {
                    game_id: i(g, "gameId"),
                    creation_ms: i(g, "gameCreation"),
                    duration_secs: i(g, "gameDuration"),
                    queue_name: queues.get(&i(g, "queueId")).cloned().unwrap_or_default(),
                    map_name: {
                        let mode = g.get("gameMode").and_then(Value::as_str).unwrap_or_default();
                        maps.get(&(i(g, "mapId"), mode.to_string()))
                            .or_else(|| maps.get(&(i(g, "mapId"), String::new())))
                            .cloned()
                            .filter(|n| n != "Mapa aleatório" && n != "Random Map")
                            .unwrap_or_default()
                    },
                    game_mode: g.get("gameMode").and_then(Value::as_str).unwrap_or_default().into(),
                    champion_id: champ,
                    champ_level: i(st, "champLevel"),
                    win: st.get("win").and_then(Value::as_bool).unwrap_or(false),
                    remake: st.get("gameEndedInEarlySurrender").and_then(Value::as_bool).unwrap_or(false),
                    kills: i(st, "kills"),
                    deaths: i(st, "deaths"),
                    assists: i(st, "assists"),
                    cs: i(st, "totalMinionsKilled") + i(st, "neutralMinionsKilled"),
                    gold: i(st, "goldEarned"),
                    items: (0..7).map(|n| icon(i(st, &format!("item{n}")), &items)).collect(),
                    spells: [i(p, "spell1Id"), i(p, "spell2Id")].iter().map(|&s| icon(s, &spells)).collect(),
                    champion_icon: format!("/lol-game-data/assets/v1/champion-icons/{champ}.png"),
                })
            })
            .collect();
        out.sort_by(|a, b| b.creation_ms.cmp(&a.creation_ms));
        Ok(out)
    }
}

impl Default for Lcu {
    fn default() -> Self {
        Self::new()
    }
}
