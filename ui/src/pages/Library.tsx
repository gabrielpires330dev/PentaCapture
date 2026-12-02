import { useEffect, useMemo, useState } from "react";
import { api, formatBytes, formatGameDate, modeLabel, type Game, type Highlight } from "../api";
import HighlightCard from "../components/HighlightCard";
import GameCard from "../components/GameCard";
import Player from "../components/Player";
import { Icon } from "../App";

const FILTERS = [
  { rank: 0, label: "Todos" },
  { rank: 5, label: "Penta" },
  { rank: 4, label: "Quadra" },
  { rank: 3, label: "Triple" },
  { rank: 2, label: "Double" },
  { rank: 1, label: "Kill" },
];

type Sort = "recent" | "best";

/** A partida tem algum highlight exatamente deste tipo (0 = todos). */
const matches = (g: Game, rank: number) => !rank || g.highlights.some((h) => h.kindRank === rank);

export default function Library({ libraryVersion, openGameId, onOpened, playPath, onPlayed }: {
  libraryVersion: number; openGameId?: string | null; onOpened?: () => void;
  playPath?: string | null; onPlayed?: () => void;
}) {
  const [games, setGames] = useState<Game[] | null>(null);
  const [openId, setOpenId] = useState<string | null>(null);
  const [filter, setFilter] = useState(0);
  const [sort, setSort] = useState<Sort>("recent");
  const [query, setQuery] = useState("");
  const [playing, setPlaying] = useState<Highlight | null>(null);
  const [confirm, setConfirm] = useState<Highlight | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = () => api.games().then(setGames);
  // Aberto a partir do Histórico de partidas
  useEffect(() => {
    if (openGameId) {
      setOpenId(openGameId);
      onOpened?.();
    }
  }, [openGameId]);
  useEffect(() => {
    load();
  }, [libraryVersion]);
  // Toca um vídeo pedido de fora (modo demonstração).
  useEffect(() => {
    if (!playPath || !games) return;
    const all = games.flatMap((g) => [...g.highlights, ...(g.fullGame ? [g.fullGame] : [])]);
    const h = all.find((x) => x.path === playPath);
    if (h) setPlaying(h);
    onPlayed?.();
  }, [playPath, games]);

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = (games ?? []).filter(
      (g) => matches(g, filter) && (!q || g.champion.toLowerCase().includes(q)),
    );
    if (sort === "best") list.sort((a, b) => b.bestRank - a.bestRank || b.latestMs - a.latestMs);
    return list;
  }, [games, filter, sort, query]);

  const open = games?.find((g) => g.id === openId) ?? null;
  // Partida ficou vazia (todos excluídos) → volta para a lista.
  useEffect(() => {
    if (openId && games && !open) setOpenId(null);
  }, [games, openId, open]);

  async function doDelete(h: Highlight) {
    setConfirm(null);
    try {
      await api.remove(h.path);
      await load();
    } catch (e) {
      setError(String(e));
    }
  }

  const total = games?.reduce((s, g) => s + g.totalBytes, 0) ?? 0;
  const clips = games?.reduce((s, g) => s + g.highlights.length, 0) ?? 0;

  return (
    <section className="page">
      {open ? (
        <>
          <header className="page-head">
            <button className="back" onClick={() => setOpenId(null)}>
              <Icon d="M15 18l-6-6 6-6" /> Partidas
            </button>
            <div className="row">
              {open.folder && (
                <button className="btn" style={{ order: 2 }} onClick={() => api.showInFolder(open.folder)}>
                  <Icon d="M3 7h6l2 2h10v10H3z" /> Abrir pasta da partida
                </button>
              )}
              <div>
                <h1>
                  {open.champion || "Partida"}{" "}
                  {open.result && (
                    <span className={`result inline ${open.result === "Win" ? "win" : "lose"}`}>
                      {open.result === "Win" ? "Vitória" : "Derrota"}
                    </span>
                  )}
                </h1>
                <p className="muted">
                  {modeLabel(open.gameMode)} · {formatGameDate(open)} · {open.highlights.length}{" "}
                  highlight{open.highlights.length === 1 ? "" : "s"} · {formatBytes(open.totalBytes)}
                </p>
              </div>
            </div>
          </header>
          {error && <div className="notice bad" onClick={() => setError(null)}>{error}</div>}
          {open.fullGame && (
            <>
              <h2 className="section-label first">Partida completa</h2>
              <div className="grid full-row">
                <HighlightCard item={open.fullGame} onPlay={setPlaying} onDelete={setConfirm} />
              </div>
              {open.highlights.length > 0 && <h2 className="section-label">Highlights</h2>}
            </>
          )}
          <div className="grid">
            {open.highlights.map((h) => (
              <HighlightCard key={h.path} item={h} onPlay={setPlaying} onDelete={setConfirm} />
            ))}
          </div>
        </>
      ) : (
        <>
          <header className="page-head row">
            <div>
              <h1>Meus highlights</h1>
              <p className="muted">
                {games
                  ? `${games.length} partida${games.length === 1 ? "" : "s"} · ${clips} vídeos · ${formatBytes(total)}`
                  : "Carregando..."}
              </p>
            </div>
            <button className="btn ghost" onClick={() => api.showInFolder()}>
              <Icon d="M3 7h6l2 2h10v10H3z" /> Abrir pasta
            </button>
          </header>

          <div className="toolbar">
            <div className="chips">
              {FILTERS.map((f) => (
                <button key={f.rank} className={`chip ${filter === f.rank ? "on" : ""}`}
                  onClick={() => setFilter(f.rank)}>
                  {f.label}
                  <span className="chip-count">
                    {games?.filter((g) => matches(g, f.rank)).length ?? 0}
                  </span>
                </button>
              ))}
            </div>
            <div className="toolbar-right">
              <input className="search" placeholder="Buscar campeão" value={query}
                onChange={(e) => setQuery(e.target.value)} />
              <select className="select" value={sort} onChange={(e) => setSort(e.target.value as Sort)}>
                <option value="recent">Mais recentes</option>
                <option value="best">Melhores primeiro</option>
              </select>
            </div>
          </div>

          {error && <div className="notice bad" onClick={() => setError(null)}>{error}</div>}

          {games && shown.length === 0 ? (
            <div className="empty big">
              {games.length === 0 ? "Nenhuma partida gravada ainda." : "Nenhuma partida com esse filtro."}
            </div>
          ) : (
            <div className="grid">
              {shown.map((g) => (
                <GameCard key={g.id} game={g} onOpen={(g) => setOpenId(g.id)} />
              ))}
            </div>
          )}
        </>
      )}

      {playing && <Player item={playing} onClose={() => setPlaying(null)} />}

      {confirm && (
        <div className="modal" onClick={() => setConfirm(null)}>
          <div className="dialog" onClick={(e) => e.stopPropagation()}>
            <h3>Excluir highlight?</h3>
            <p className="muted">
              <strong>{confirm.kind}</strong> de {confirm.champion || "—"} será movido para a Lixeira
              do Windows.
            </p>
            <div className="dialog-actions">
              <button className="btn ghost" onClick={() => setConfirm(null)}>Cancelar</button>
              <button className="btn danger" onClick={() => doDelete(confirm)}>Excluir</button>
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
