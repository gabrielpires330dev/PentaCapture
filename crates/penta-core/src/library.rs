//! Biblioteca de gravações.
//!
//! Organização no disco (uma pasta por partida):
//!
//! ```text
//! <pasta dos vídeos>/
//!   Sylas 2026-11-29 10h57/
//!     Partida completa.mp4          (se a opção estiver ligada)
//!     Highlights/
//!       11h04m32s Double Kill.mp4
//!       11h12m05s Penta Kill.mp4
//!     .meta/                        (oculta: dados para o app)
//!       game.json
//!       Partida completa.json
//!       11h04m32s Double Kill.json
//!   .thumbs/                        (oculta: miniaturas)
//! ```
//!
//! Gravações antigas (todas soltas na raiz, com `.json` ao lado) são movidas
//! para esse formato por [`migrate_legacy`].

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const THUMB_DIR: &str = ".thumbs";
const META_DIR: &str = ".meta";
const GAME_META: &str = "game.json";
pub const HIGHLIGHTS_DIR: &str = "Highlights";
/// Tipo gravado nos metadados da partida completa (e nome do arquivo).
pub const FULL_GAME_KIND: &str = "Partida completa";
/// Formato antigo: resumos das partidas em `.games/<id>.json` na raiz.
const LEGACY_GAMES_DIR: &str = ".games";
/// Clipes antigos sem `game_id`: mesmo campeão e menos que isso de
/// intervalo = mesma partida.
const LEGACY_GAP_MS: u64 = 45 * 60 * 1000;

/// Resumo de uma partida (`.meta/game.json`).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GameRecord {
    pub id: String,
    pub champion: String,
    pub game_mode: String,
    pub started_at: String,
    pub ended_at: String,
    /// "Win" / "Lose" (None se a partida não terminou normalmente).
    pub result: Option<String>,
}

/// Partida com seus vídeos, para a biblioteca.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameGroup {
    pub id: String,
    /// Pasta da partida (vazio para gravações antigas ainda soltas).
    pub folder: String,
    pub champion: String,
    pub game_mode: String,
    /// RFC 3339 ou vazio.
    pub started_at: String,
    pub result: Option<String>,
    /// Melhor tipo de highlight da partida (1..5).
    pub best_rank: u8,
    pub total_bytes: u64,
    /// Data do vídeo mais recente (epoch ms) — ordenação.
    pub latest_ms: u64,
    /// Highlights em ordem cronológica.
    pub highlights: Vec<HighlightItem>,
    /// Gravação da partida inteira, se houver.
    pub full_game: Option<HighlightItem>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HighlightItem {
    pub path: String,
    /// Partida de origem (vazio em clipes antigos).
    pub game_id: String,
    #[serde(skip)]
    pub game_started_at: String,
    /// Pasta da partida a que o vídeo pertence (vazio = solto na raiz).
    #[serde(skip)]
    pub game_folder: String,
    pub file_name: String,
    /// "Kill", "Double Kill", ..., "Partida completa" ou "Desconhecido".
    pub kind: String,
    /// 1..5 para ordenação/filtro (0 = desconhecido / partida completa).
    pub kind_rank: u8,
    pub kills: u32,
    pub champion: String,
    pub game_mode: String,
    /// RFC 3339; vazio se não houver metadados.
    pub recorded_at: String,
    pub duration_secs: f64,
    pub size_bytes: u64,
    /// Data de modificação do arquivo (epoch ms) — ordenação de fallback.
    pub modified_ms: u64,
}

#[derive(Debug, Default, Deserialize)]
struct Meta {
    #[serde(default)]
    game_id: String,
    #[serde(default)]
    game_started_at: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    kills: u32,
    #[serde(default)]
    champion: String,
    #[serde(default)]
    game_mode: String,
    #[serde(default)]
    recorded_at: String,
    #[serde(default)]
    duration_secs: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryStats {
    pub count: usize,
    pub total_bytes: u64,
}

pub fn kind_rank(kind: &str) -> u8 {
    match kind {
        "Kill" => 1,
        "Double Kill" => 2,
        "Triple Kill" => 3,
        "Quadra Kill" => 4,
        "Penta Kill" => 5,
        _ => 0,
    }
}

/// Remove caracteres proibidos em nomes de arquivo/pasta do Windows.
pub fn safe_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { ' ' } else { c })
        .collect();
    let t = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.trim_end_matches(['.', ' ']).to_string();
    if t.is_empty() { "Partida".into() } else { t }
}

/// Nome da pasta da partida: `Sylas 2026-11-29 10h57`.
pub fn game_folder_name(champion: &str, started: &chrono::DateTime<chrono::Local>) -> String {
    safe_name(&format!("{} {}", champion, started.format("%Y-%m-%d %Hh%M")))
}

/// Cria a pasta da partida (evitando colidir com outra já existente).
/// Pasta de uma partida já existente, achada pelo `game_id` gravado nos
/// metadados dos vídeos dela (ex.: highlights salvos antes de o app fechar).
pub fn find_game_folder(dir: &Path, game_id: &str) -> Option<PathBuf> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let folder = entry.path();
        if !folder.is_dir() {
            continue;
        }
        let Ok(metas) = std::fs::read_dir(folder.join(META_DIR)) else { continue };
        for m in metas.flatten() {
            let found = std::fs::read_to_string(m.path())
                .ok()
                .and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok())
                .is_some_and(|v| {
                    v.get("game_id").or_else(|| v.get("id")).and_then(|x| x.as_str()) == Some(game_id)
                });
            if found {
                return Some(folder);
            }
        }
    }
    None
}

/// Apaga `.mp4.part` abandonados (salvamento interrompido) nas pastas das
/// partidas. Um arquivo ainda em uso não é apagado (o Windows impede).
pub fn remove_stale_parts(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let folder = e.path();
        if !folder.is_dir() {
            continue;
        }
        for d in [folder.clone(), folder.join(HIGHLIGHTS_DIR)] {
            let Ok(files) = std::fs::read_dir(&d) else { continue };
            for f in files.flatten() {
                let p = f.path();
                let stale = p.to_string_lossy().to_lowercase().ends_with(".mp4.part")
                    && f.metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|m| m.elapsed().ok())
                        .is_some_and(|age| age > std::time::Duration::from_secs(600));
                if stale {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
    }
}

pub fn create_game_folder(dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    let mut p = dir.join(name);
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{name} ({n})"));
        n += 1;
    }
    std::fs::create_dir_all(&p)?;
    Ok(p)
}

/// Pasta da partida a que um vídeo pertence (`.../Highlights/x.mp4` ou
/// `.../Partida completa.mp4`).
fn game_folder_of(video: &Path) -> Option<&Path> {
    let parent = video.parent()?;
    if parent.file_name().is_some_and(|n| n == HIGHLIGHTS_DIR) {
        parent.parent()
    } else {
        Some(parent)
    }
}

/// Onde ficam os metadados de um vídeo (pasta `.meta` oculta da partida).
pub fn meta_path(video: &Path) -> Option<PathBuf> {
    let stem = video.file_stem()?.to_string_lossy().to_string();
    Some(game_folder_of(video)?.join(META_DIR).join(format!("{stem}.json")))
}

fn meta_dir(folder: &Path) -> std::io::Result<PathBuf> {
    let d = folder.join(META_DIR);
    std::fs::create_dir_all(&d)?;
    hide(&d);
    Ok(d)
}

/// Grava os metadados de um vídeo na pasta oculta `.meta` da partida.
pub fn write_meta(video: &Path, json: &str) -> Result<(), String> {
    let folder = game_folder_of(video).ok_or("caminho inválido")?;
    meta_dir(folder).map_err(|e| e.to_string())?;
    let p = meta_path(video).ok_or("caminho inválido")?;
    std::fs::write(p, json).map_err(|e| e.to_string())
}

/// Grava o resumo da partida, se a pasta dela existir (ou seja, se algo foi
/// gravado). Partidas sem vídeos não deixam rastro no disco.
pub fn write_game_record(folder: &Path, rec: &GameRecord) -> Result<(), String> {
    if !folder.is_dir() {
        return Ok(());
    }
    let d = meta_dir(folder).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(rec).map_err(|e| e.to_string())?;
    std::fs::write(d.join(GAME_META), json).map_err(|e| e.to_string())
}

fn read_game_record_in(folder: &Path) -> Option<GameRecord> {
    let s = std::fs::read_to_string(folder.join(META_DIR).join(GAME_META)).ok()?;
    serde_json::from_str(&s).ok()
}

/// Extrai tipo e campeão do nome antigo `AAAA-MM-DD_HH-MM-SS_Campeao_Tipo_Kill`.
fn parse_legacy_name(stem: &str) -> (String, String) {
    let parts: Vec<&str> = stem.split('_').collect();
    if parts.len() >= 4 {
        let rest = parts[2..].join(" ");
        for k in ["Double Kill", "Triple Kill", "Quadra Kill", "Penta Kill", "Partida Completa", "Kill"] {
            if let Some(champ) = rest.strip_suffix(k) {
                let kind = if k == "Partida Completa" { FULL_GAME_KIND } else { k };
                return (kind.to_string(), champ.trim().to_string());
            }
        }
    }
    ("Desconhecido".into(), String::new())
}

/// Tipo pelo nome do arquivo novo (`11h04m32s Double Kill`).
fn parse_new_name(stem: &str) -> String {
    if stem == FULL_GAME_KIND {
        return FULL_GAME_KIND.into();
    }
    for k in ["Double Kill", "Triple Kill", "Quadra Kill", "Penta Kill", "Kill"] {
        if stem.ends_with(k) {
            return k.into();
        }
    }
    "Desconhecido".into()
}

fn is_inside(dir: &Path, file: &Path) -> bool {
    match (dir.canonicalize(), file.canonicalize()) {
        (Ok(d), Ok(f)) => f.starts_with(d),
        _ => false,
    }
}

fn mp4s_in(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")))
                .collect()
        })
        .unwrap_or_default()
}

fn is_game_dir(p: &Path) -> bool {
    p.is_dir() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

fn item_for(p: &Path, meta: Meta, folder: Option<&Path>) -> Option<HighlightItem> {
    let md = std::fs::metadata(p).ok()?;
    let stem = p.file_stem()?.to_string_lossy().to_string();
    let (kind, champion) = if !meta.kind.is_empty() {
        (meta.kind.clone(), meta.champion.clone())
    } else if folder.is_some() {
        (parse_new_name(&stem), meta.champion.clone())
    } else {
        parse_legacy_name(&stem)
    };
    let modified_ms = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64);
    Some(HighlightItem {
        path: p.to_string_lossy().to_string(),
        game_id: meta.game_id.clone(),
        game_started_at: meta.game_started_at.clone(),
        game_folder: folder.map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
        file_name: p.file_name()?.to_string_lossy().to_string(),
        kind_rank: kind_rank(&kind),
        kind,
        kills: meta.kills,
        champion,
        game_mode: meta.game_mode,
        recorded_at: meta.recorded_at,
        duration_secs: meta.duration_secs,
        size_bytes: md.len(),
        modified_ms,
    })
}

fn read_meta(path: Option<PathBuf>) -> Meta {
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Todos os vídeos da biblioteca (mais recente primeiro).
pub fn list(dir: &Path) -> Vec<HighlightItem> {
    let mut items = Vec::new();
    // Formato antigo: soltos na raiz, com `.json` ao lado.
    for p in mp4s_in(dir) {
        if let Some(it) = item_for(&p, read_meta(Some(p.with_extension("json"))), None) {
            items.push(it);
        }
    }
    // Formato novo: uma pasta por partida.
    if let Ok(rd) = std::fs::read_dir(dir) {
        for folder in rd.filter_map(Result::ok).map(|e| e.path()).filter(|p| is_game_dir(p)) {
            let videos = mp4s_in(&folder).into_iter().chain(mp4s_in(&folder.join(HIGHLIGHTS_DIR)));
            for p in videos {
                if let Some(it) = item_for(&p, read_meta(meta_path(&p)), Some(&folder)) {
                    items.push(it);
                }
            }
        }
    }
    items.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms));
    items
}

fn read_legacy_record(dir: &Path, id: &str) -> Option<GameRecord> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    let s = std::fs::read_to_string(dir.join(LEGACY_GAMES_DIR).join(format!("{id}.json"))).ok()?;
    serde_json::from_str(&s).ok()
}

/// Agrupa os vídeos por partida (mais recente primeiro).
pub fn list_games(dir: &Path) -> Vec<GameGroup> {
    let mut items = list(dir);
    items.sort_by_key(|i| i.modified_ms); // cronológico

    let mut groups: Vec<GameGroup> = Vec::new();
    for it in items {
        // Chave: pasta da partida > game_id > agrupamento por proximidade.
        let key = if !it.game_folder.is_empty() {
            Some(format!("dir:{}", it.game_folder))
        } else if !it.game_id.is_empty() {
            Some(it.game_id.clone())
        } else {
            None
        };
        let pos = match &key {
            Some(k) => groups.iter().position(|g| group_key(g) == *k),
            None => groups.iter().rposition(|g| {
                g.id.starts_with("legacy-")
                    && g.champion == it.champion
                    && it.modified_ms.saturating_sub(g.latest_ms) < LEGACY_GAP_MS
            }),
        };
        let g = match pos {
            Some(i) => &mut groups[i],
            None => {
                let record = if !it.game_folder.is_empty() {
                    read_game_record_in(Path::new(&it.game_folder))
                } else {
                    read_legacy_record(dir, &it.game_id)
                };
                let folder_name = Path::new(&it.game_folder)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let id = record
                    .as_ref()
                    .map(|r| r.id.clone())
                    .filter(|s| !s.is_empty())
                    .or_else(|| (!it.game_id.is_empty()).then(|| it.game_id.clone()))
                    .or_else(|| (!folder_name.is_empty()).then(|| folder_name.clone()))
                    .unwrap_or_else(|| format!("legacy-{}", it.modified_ms));
                groups.push(GameGroup {
                    id,
                    folder: it.game_folder.clone(),
                    champion: record.as_ref().map_or(it.champion.clone(), |r| r.champion.clone()),
                    game_mode: record.as_ref().map_or(it.game_mode.clone(), |r| r.game_mode.clone()),
                    started_at: record
                        .as_ref()
                        .map(|r| r.started_at.clone())
                        .unwrap_or_else(|| it.game_started_at.clone()),
                    result: record.and_then(|r| r.result),
                    best_rank: 0,
                    total_bytes: 0,
                    latest_ms: 0,
                    highlights: Vec::new(),
                    full_game: None,
                });
                groups.last_mut().unwrap()
            }
        };
        g.total_bytes += it.size_bytes;
        g.latest_ms = g.latest_ms.max(it.modified_ms);
        if g.champion.is_empty() {
            g.champion = it.champion.clone();
        }
        if it.kind == FULL_GAME_KIND {
            g.full_game = Some(it);
        } else {
            g.best_rank = g.best_rank.max(it.kind_rank);
            g.highlights.push(it);
        }
    }
    groups.sort_by(|a, b| b.latest_ms.cmp(&a.latest_ms));
    groups
}

fn group_key(g: &GameGroup) -> String {
    if g.folder.is_empty() { g.id.clone() } else { format!("dir:{}", g.folder) }
}

/// Partida gravada que corresponde a uma partida do histórico do cliente
/// (pelo horário: nosso início fica entre a criação e o fim do jogo).
pub fn find_recorded_game(games: &[GameGroup], creation_ms: i64, duration_secs: i64) -> Option<String> {
    let lo = creation_ms - 3 * 60_000;
    let hi = creation_ms + duration_secs * 1000 + 3 * 60_000;
    games
        .iter()
        .filter(|g| !g.id.starts_with("legacy-"))
        .find(|g| {
            chrono::DateTime::parse_from_rfc3339(&g.started_at)
                .map(|t| (lo..=hi).contains(&t.timestamp_millis()))
                .unwrap_or(false)
        })
        .map(|g| g.id.clone())
}

pub fn stats(dir: &Path) -> LibraryStats {
    let items = list(dir);
    LibraryStats { count: items.len(), total_bytes: items.iter().map(|i| i.size_bytes).sum() }
}

/// Miniaturas ficam todas em `.thumbs`, com nome derivado do caminho do vídeo
/// (vídeos de partidas diferentes podem ter o mesmo nome).
fn thumb_path(dir: &Path, video: &Path) -> PathBuf {
    let mut h: u64 = 0xcbf29ce484222325; // FNV-1a
    for b in video.to_string_lossy().to_lowercase().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    dir.join(THUMB_DIR).join(format!("{h:016x}.jpg"))
}

/// Gera (ou reaproveita) a miniatura do vídeo.
pub fn thumbnail(ffmpeg: &Path, dir: &Path, video: &Path) -> Result<PathBuf, String> {
    if !is_inside(dir, video) {
        return Err("arquivo fora da biblioteca".into());
    }
    let out = thumb_path(dir, video);
    if out.exists() {
        return Ok(out);
    }
    std::fs::create_dir_all(out.parent().unwrap()).map_err(|e| e.to_string())?;
    hide(&dir.join(THUMB_DIR));
    let meta_file = meta_path(video).filter(|p| p.exists()).or_else(|| Some(video.with_extension("json")));
    let duration = read_meta(meta_file).duration_secs;
    // Highlight: ~15s antes do fim (≈ o kill). Partida completa: o meio.
    let at = if parse_new_name(&video.file_stem().unwrap_or_default().to_string_lossy()) == FULL_GAME_KIND {
        duration / 2.0
    } else if duration > 20.0 {
        duration - 15.0
    } else {
        1.0
    };
    let mut cmd = Command::new(ffmpeg);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let status = cmd
        .args(["-v", "error", "-y", "-ss", &format!("{at:.1}"), "-i"])
        .arg(video)
        .args(["-frames:v", "1", "-vf", "scale=480:-2", "-q:v", "4"])
        .arg(&out)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() && out.exists() {
        Ok(out)
    } else {
        Err("falha ao gerar miniatura".into())
    }
}

/// Envia o vídeo (e seus metadados/miniatura) para a Lixeira. Se a pasta da
/// partida ficar sem vídeos, ela inteira vai para a Lixeira também.
pub fn delete(dir: &Path, video: &Path) -> Result<(), String> {
    if !is_inside(dir, video) {
        return Err("arquivo fora da biblioteca".into());
    }
    let mut files = vec![video.to_path_buf()];
    let extras = [meta_path(video), Some(video.with_extension("json")), Some(thumb_path(dir, video))];
    for extra in extras.into_iter().flatten() {
        if extra.exists() && !files.contains(&extra) {
            files.push(extra);
        }
    }
    trash::delete_all(&files).map_err(|e| e.to_string())?;

    if let Some(folder) = game_folder_of(video) {
        let is_game_folder = folder != dir && is_inside(dir, folder);
        if is_game_folder
            && mp4s_in(folder).is_empty()
            && mp4s_in(&folder.join(HIGHLIGHTS_DIR)).is_empty()
        {
            trash::delete(folder).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Envia os vídeos mais antigos para a Lixeira até a biblioteca caber em
/// `limit` bytes. `keep` (o vídeo recém-salvo) nunca é removido.
/// Retorna quantos vídeos foram removidos.
pub fn enforce_limit(dir: &Path, limit: u64, keep: &Path) -> Result<usize, String> {
    let mut items = list(dir);
    let mut total: u64 = items.iter().map(|i| i.size_bytes).sum();
    items.sort_by_key(|i| i.modified_ms); // mais antigos primeiro
    let mut removed = 0;
    for it in items {
        if total <= limit {
            break;
        }
        let p = Path::new(&it.path);
        if p == keep {
            continue;
        }
        // Um vídeo aberto (ex.: no player) não pode ir para a Lixeira agora:
        // pula ele e segue com os próximos.
        if delete(dir, p).is_err() {
            continue;
        }
        total -= it.size_bytes;
        removed += 1;
    }
    Ok(removed)
}

/// Move gravações antigas (soltas na raiz, com `.json` ao lado) para o
/// formato de uma pasta por partida. Retorna quantos vídeos foram movidos.
pub fn migrate_legacy(dir: &Path) -> usize {
    let loose: Vec<GameGroup> = list_games(dir).into_iter().filter(|g| g.folder.is_empty()).collect();
    let mut moved = 0;
    for g in loose {
        let first = g.highlights.first().or(g.full_game.as_ref());
        let started = chrono::DateTime::parse_from_rfc3339(&g.started_at)
            .map(|t| t.with_timezone(&chrono::Local))
            .ok()
            .or_else(|| {
                let ms = first.map(|i| i.modified_ms as i64)?;
                chrono::DateTime::from_timestamp_millis(ms).map(|t| t.with_timezone(&chrono::Local))
            })
            .unwrap_or_else(chrono::Local::now);
        let Ok(folder) = create_game_folder(dir, &game_folder_name(&g.champion, &started)) else { continue };

        let videos = g.full_game.iter().chain(g.highlights.iter());
        for it in videos {
            let src = PathBuf::from(&it.path);
            let target = if it.kind == FULL_GAME_KIND {
                folder.join(format!("{FULL_GAME_KIND}.mp4"))
            } else {
                let at = chrono::DateTime::parse_from_rfc3339(&it.recorded_at)
                    .map(|t| t.with_timezone(&chrono::Local))
                    .ok()
                    .or_else(|| {
                        chrono::DateTime::from_timestamp_millis(it.modified_ms as i64)
                            .map(|t| t.with_timezone(&chrono::Local))
                    })
                    .unwrap_or_else(chrono::Local::now);
                let hl = folder.join(HIGHLIGHTS_DIR);
                let _ = std::fs::create_dir_all(&hl);
                unique(hl.join(format!("{} {}.mp4", at.format("%Hh%Mm%Ss"), it.kind)))
            };
            if std::fs::rename(&src, &target).is_err() {
                continue;
            }
            moved += 1;
            let old_json = src.with_extension("json");
            let json = std::fs::read_to_string(&old_json).unwrap_or_else(|_| {
                format!(
                    r#"{{"kind":{:?},"champion":{:?},"game_mode":{:?}}}"#,
                    it.kind, it.champion, it.game_mode
                )
            });
            if write_meta(&target, &json).is_ok() {
                let _ = std::fs::remove_file(&old_json);
            }
            let _ = std::fs::remove_file(thumb_path(dir, &src));
        }

        let record = read_legacy_record(dir, &g.id).unwrap_or(GameRecord {
            id: if g.id.starts_with("legacy-") { String::new() } else { g.id.clone() },
            champion: g.champion.clone(),
            game_mode: g.game_mode.clone(),
            started_at: started.to_rfc3339(),
            ended_at: String::new(),
            result: g.result.clone(),
        });
        let _ = write_game_record(&folder, &record);
        if !g.id.starts_with("legacy-") {
            let _ = std::fs::remove_file(dir.join(LEGACY_GAMES_DIR).join(format!("{}.json", g.id)));
        }
        // Pasta criada mas nada movido (arquivo em uso, por ex.): remove.
        if mp4s_in(&folder).is_empty() && mp4s_in(&folder.join(HIGHLIGHTS_DIR)).is_empty() {
            let _ = std::fs::remove_dir_all(&folder);
        }
    }
    let _ = std::fs::remove_dir(dir.join(LEGACY_GAMES_DIR)); // só se vazia
    moved
}

/// Caminho livre: acrescenta " (2)", " (3)"... se o arquivo já existir.
pub fn unique(p: PathBuf) -> PathBuf {
    if !p.exists() {
        return p;
    }
    let stem = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let ext = p.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let parent = p.parent().map(Path::to_path_buf).unwrap_or_default();
    (2..)
        .map(|n| parent.join(format!("{stem} ({n}).{ext}")))
        .find(|c| !c.exists())
        .unwrap()
}

#[cfg(windows)]
fn hide(p: &Path) {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = p.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        windows_sys::Win32::Storage::FileSystem::SetFileAttributesW(
            wide.as_ptr(),
            windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN,
        );
    }
}

#[cfg(not(windows))]
fn hide(_: &Path) {}

/// Espaço livre (bytes) no disco que contém `dir` (ou o ancestral mais
/// próximo que existe). `None` se não for possível consultar.
pub fn free_space(dir: &Path) -> Option<u64> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut d = dir;
    while !d.exists() {
        d = d.parent()?;
    }
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = d.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut free: u64 = 0;
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("penta_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn names_are_safe_and_readable() {
        assert_eq!(safe_name("Cho'Gath  "), "Cho'Gath");
        assert_eq!(safe_name("a:b?c"), "a b c");
        let t = chrono::DateTime::parse_from_rfc3339("2026-11-29T10:57:00-03:00")
            .unwrap()
            .with_timezone(&chrono::Local);
        assert!(game_folder_name("Sylas", &t).starts_with("Sylas 2026-11-29 "));
    }

    #[test]
    fn reads_game_folders() {
        let dir = tmp("folders");
        let g = dir.join("Sylas 2026-11-29 10h57");
        std::fs::create_dir_all(g.join(HIGHLIGHTS_DIR)).unwrap();
        let full = g.join("Partida completa.mp4");
        let k1 = g.join(HIGHLIGHTS_DIR).join("11h04m32s Double Kill.mp4");
        let k2 = g.join(HIGHLIGHTS_DIR).join("11h12m05s Penta Kill.mp4");
        for p in [&full, &k1, &k2] {
            std::fs::write(p, b"x").unwrap();
        }
        write_meta(&k1, r#"{"game_id":"20261129-105700","kind":"Double Kill","champion":"Sylas"}"#).unwrap();
        write_game_record(
            &g,
            &GameRecord { id: "20261129-105700".into(), champion: "Sylas".into(), result: Some("Win".into()), ..Default::default() },
        )
        .unwrap();
        // metadados ficam fora da vista: nenhum .json visível na pasta da partida
        assert!(std::fs::read_dir(&g).unwrap().all(|e| !e.unwrap().path().extension().is_some_and(|x| x == "json")));

        let games = list_games(&dir);
        assert_eq!(games.len(), 1);
        let g0 = &games[0];
        assert_eq!(g0.id, "20261129-105700");
        assert_eq!(g0.champion, "Sylas");
        assert_eq!(g0.result.as_deref(), Some("Win"));
        assert_eq!(g0.highlights.len(), 2);
        assert_eq!(g0.best_rank, 5); // pelo nome do arquivo, mesmo sem .json
        assert!(g0.full_game.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_loose_files_into_game_folders() {
        let dir = tmp("migrate");
        let clip = |name: &str, kind: &str, rec: &str| {
            std::fs::write(dir.join(format!("{name}.mp4")), b"x").unwrap();
            std::fs::write(
                dir.join(format!("{name}.json")),
                format!(r#"{{"game_id":"g1","kind":"{kind}","champion":"Jinx","recorded_at":"{rec}"}}"#),
            )
            .unwrap();
        };
        clip("2026-11-29_10-00-00_Jinx_Kill", "Kill", "2026-11-29T10:00:00-03:00");
        clip("2026-11-29_10-05-00_Jinx_Penta_Kill", "Penta Kill", "2026-11-29T10:05:00-03:00");
        assert_eq!(migrate_legacy(&dir), 2);

        // raiz limpa: nada de .mp4/.json soltos
        let loose: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.is_file())
            .collect();
        assert!(loose.is_empty(), "{loose:?}");
        let games = list_games(&dir);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].highlights.len(), 2);
        assert!(games[0].folder.contains("Jinx"));
        assert_eq!(games[0].best_rank, 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_paths_outside_library() {
        let dir = tmp("outside");
        assert!(delete(&dir, Path::new("C:\\Windows\\notepad.exe")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn free_space_reads_existing_ancestor() {
        let d = std::env::temp_dir().join("nao-existe-penta").join("sub");
        assert!(free_space(&d).is_some_and(|f| f > 0));
    }
}
