//! Biblioteca de highlights: lista os vídeos da pasta de saída com seus
//! metadados (`.json` ao lado do `.mp4`), gera miniaturas e remove clipes.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const THUMB_DIR: &str = ".thumbs";
/// Tipo gravado no `.json` da partida completa.
pub const FULL_GAME_KIND: &str = "Partida completa";
const GAMES_DIR: &str = ".games";
/// Sem `game_id` (clipes antigos): clipes do mesmo campeão separados por
/// menos que isso são considerados da mesma partida.
const LEGACY_GAP_MS: u64 = 45 * 60 * 1000;

/// Resumo de uma partida, gravado em `.games/<id>.json` ao fim do jogo.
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

/// Partida com seus highlights, para a biblioteca.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameGroup {
    pub id: String,
    pub champion: String,
    pub game_mode: String,
    /// RFC 3339 ou vazio.
    pub started_at: String,
    pub result: Option<String>,
    /// Melhor tipo de highlight da partida (1..5).
    pub best_rank: u8,
    pub total_bytes: u64,
    /// Data do clipe mais recente (epoch ms) — ordenação.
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
    pub file_name: String,
    /// "Kill", "Double Kill", ... ou "Desconhecido".
    pub kind: String,
    /// 1..5 para ordenação/filtro (0 = desconhecido).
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

/// Extrai tipo e campeão do nome `AAAA-MM-DD_HH-MM-SS_Campeao_Tipo_Kill.mp4`
/// (usado quando o `.json` não existe).
fn parse_name(stem: &str) -> (String, String) {
    let parts: Vec<&str> = stem.split('_').collect();
    if parts.len() >= 4 {
        let rest = parts[2..].join(" ");
        for k in ["Double Kill", "Triple Kill", "Quadra Kill", "Penta Kill", "Kill"] {
            if let Some(champ) = rest.strip_suffix(k) {
                return (k.to_string(), champ.trim().to_string());
            }
        }
    }
    ("Desconhecido".into(), String::new())
}

fn is_inside(dir: &Path, file: &Path) -> bool {
    match (dir.canonicalize(), file.canonicalize()) {
        (Ok(d), Ok(f)) => f.starts_with(d),
        _ => false,
    }
}

pub fn list(dir: &Path) -> Vec<HighlightItem> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut items: Vec<HighlightItem> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")))
        .filter_map(|p| {
            let md = std::fs::metadata(&p).ok()?;
            let stem = p.file_stem()?.to_string_lossy().to_string();
            let meta: Meta = std::fs::read_to_string(p.with_extension("json"))
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            let (kind, champion) = if meta.kind.is_empty() {
                parse_name(&stem)
            } else {
                (meta.kind.clone(), meta.champion.clone())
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
        })
        .collect();
    items.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms));
    items
}

pub fn write_game_record(dir: &Path, rec: &GameRecord) -> Result<(), String> {
    let games = dir.join(GAMES_DIR);
    std::fs::create_dir_all(&games).map_err(|e| e.to_string())?;
    hide(&games);
    let json = serde_json::to_string_pretty(rec).map_err(|e| e.to_string())?;
    std::fs::write(games.join(format!("{}.json", rec.id)), json).map_err(|e| e.to_string())
}

fn read_game_record(dir: &Path, id: &str) -> Option<GameRecord> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    let s = std::fs::read_to_string(dir.join(GAMES_DIR).join(format!("{id}.json"))).ok()?;
    serde_json::from_str(&s).ok()
}

/// Agrupa os highlights por partida (mais recente primeiro).
pub fn list_games(dir: &Path) -> Vec<GameGroup> {
    let mut items = list(dir);
    items.sort_by_key(|i| i.modified_ms); // cronológico

    let mut groups: Vec<GameGroup> = Vec::new();
    for it in items {
        let key = if it.game_id.is_empty() { None } else { Some(it.game_id.clone()) };
        let pos = match &key {
            Some(id) => groups.iter().position(|g| &g.id == id),
            // Clipe antigo: junta ao último grupo legado do mesmo campeão
            // se estiver próximo no tempo.
            None => groups.iter().rposition(|g| {
                g.id.starts_with("legacy-")
                    && g.champion == it.champion
                    && it.modified_ms.saturating_sub(g.latest_ms) < LEGACY_GAP_MS
            }),
        };
        let g = match pos {
            Some(i) => &mut groups[i],
            None => {
                let record = key.as_deref().and_then(|id| read_game_record(dir, id));
                groups.push(GameGroup {
                    id: key.clone().unwrap_or_else(|| format!("legacy-{}", it.modified_ms)),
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

fn thumb_path(dir: &Path, video: &Path) -> Option<PathBuf> {
    Some(dir.join(THUMB_DIR).join(format!("{}.jpg", video.file_stem()?.to_string_lossy())))
}

/// Gera (ou reaproveita) a miniatura do vídeo. Pega um quadro perto do fim do
/// pré-roll, onde a ação costuma estar.
pub fn thumbnail(ffmpeg: &Path, dir: &Path, video: &Path) -> Result<PathBuf, String> {
    if !is_inside(dir, video) {
        return Err("arquivo fora da biblioteca".into());
    }
    let out = thumb_path(dir, video).ok_or("nome inválido")?;
    if out.exists() {
        return Ok(out);
    }
    std::fs::create_dir_all(out.parent().unwrap()).map_err(|e| e.to_string())?;
    hide(&dir.join(THUMB_DIR));
    let duration = std::fs::read_to_string(video.with_extension("json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Meta>(&s).ok())
        .map_or(0.0, |m| m.duration_secs);
    // ~30s antes do fim (≈ momento do kill), ou 1s para vídeos curtos/sem dados
    let at = if duration > 35.0 { duration - 30.0 } else { 1.0 };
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

/// Envia o vídeo e seus arquivos auxiliares para a Lixeira.
pub fn delete(dir: &Path, video: &Path) -> Result<(), String> {
    if !is_inside(dir, video) {
        return Err("arquivo fora da biblioteca".into());
    }
    let mut files = vec![video.to_path_buf()];
    for extra in [Some(video.with_extension("json")), thumb_path(dir, video)].into_iter().flatten() {
        if extra.exists() {
            files.push(extra);
        }
    }
    trash::delete_all(&files).map_err(|e| e.to_string())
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
        delete(dir, p)?;
        total -= it.size_bytes;
        removed += 1;
    }
    Ok(removed)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_file_names() {
        assert_eq!(
            parse_name("2026-11-28_21-52-28_Jinx_Penta_Kill"),
            ("Penta Kill".into(), "Jinx".into())
        );
        assert_eq!(parse_name("2026-11-28_21-51-46_Jinx_Kill"), ("Kill".into(), "Jinx".into()));
        assert_eq!(parse_name("teste_123_1").0, "Desconhecido");
    }

    #[test]
    fn groups_highlights_by_game() {
        let dir = std::env::temp_dir().join(format!("penta_games_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let clip = |name: &str, game: &str, kind: &str| {
            std::fs::write(dir.join(format!("{name}.mp4")), b"x").unwrap();
            std::fs::write(
                dir.join(format!("{name}.json")),
                format!(r#"{{"game_id":"{game}","kind":"{kind}","champion":"Jinx","game_mode":"ARAM"}}"#),
            )
            .unwrap();
        };
        clip("a1", "g1", "Kill");
        clip("a2", "g1", "Penta Kill");
        clip("b1", "g2", "Double Kill");
        clip("a3", "g1", FULL_GAME_KIND);
        write_game_record(
            &dir,
            &GameRecord { id: "g1".into(), champion: "Jinx".into(), result: Some("Win".into()), ..Default::default() },
        )
        .unwrap();
        let games = list_games(&dir);
        assert_eq!(games.len(), 2);
        let g1 = games.iter().find(|g| g.id == "g1").unwrap();
        assert_eq!(g1.highlights.len(), 2);
        assert!(g1.full_game.is_some());
        assert_eq!(g1.best_rank, 5);
        assert_eq!(g1.result.as_deref(), Some("Win"));
        // clipes antigos sem game_id viram grupos "legacy"
        std::fs::write(dir.join("2026-01-01_10-00-00_Ahri_Kill.mp4"), b"x").unwrap();
        assert!(list_games(&dir).iter().any(|g| g.id.starts_with("legacy-") && g.champion == "Ahri"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lists_and_reads_metadata() {
        let dir = std::env::temp_dir().join(format!("penta_lib_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("2026-01-01_10-00-00_Ahri_Double_Kill.mp4"), b"x").unwrap();
        std::fs::write(
            dir.join("2026-01-01_10-00-00_Ahri_Double_Kill.json"),
            r#"{"kind":"Double Kill","kills":2,"champion":"Ahri","game_mode":"CLASSIC","recorded_at":"2026-01-01T10:00:00-03:00","duration_secs":95.0}"#,
        )
        .unwrap();
        std::fs::write(dir.join("notas.txt"), b"x").unwrap();
        let items = list(&dir);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, "Double Kill");
        assert_eq!(items[0].kind_rank, 2);
        assert_eq!(items[0].champion, "Ahri");
        assert_eq!(stats(&dir).count, 1);
        assert!(delete(&dir, Path::new("C:\\Windows\\notepad.exe")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
