import { useEffect, useMemo, useState } from "react";
import { api, formatBytes, type Highlight } from "../api";
import HighlightCard from "../components/HighlightCard";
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

export default function Library({ libraryVersion }: { libraryVersion: number }) {
  const [items, setItems] = useState<Highlight[] | null>(null);
  const [filter, setFilter] = useState(0);
  const [sort, setSort] = useState<Sort>("recent");
  const [query, setQuery] = useState("");
  const [playing, setPlaying] = useState<Highlight | null>(null);
  const [confirm, setConfirm] = useState<Highlight | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = () => api.highlights().then(setItems);
  useEffect(() => {
    load();
  }, [libraryVersion]);

  const counts = useMemo(() => {
    const c: Record<number, number> = {};
    items?.forEach((i) => (c[i.kindRank] = (c[i.kindRank] ?? 0) + 1));
    return c;
  }, [items]);

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = (items ?? []).filter(
      (i) => (filter === 0 || i.kindRank === filter) && (!q || i.champion.toLowerCase().includes(q)),
    );
    if (sort === "best") {
      list.sort((a, b) => b.kindRank - a.kindRank || b.modifiedMs - a.modifiedMs);
    }
    return list;
  }, [items, filter, sort, query]);

  async function doDelete(h: Highlight) {
    setConfirm(null);
    try {
      await api.remove(h.path);
      setItems((prev) => prev?.filter((i) => i.path !== h.path) ?? null);
    } catch (e) {
      setError(String(e));
    }
  }

  const total = items?.reduce((s, i) => s + i.sizeBytes, 0) ?? 0;

  return (
    <section className="page">
      <header className="page-head row">
        <div>
          <h1>Meus highlights</h1>
          <p className="muted">
            {items ? `${items.length} vídeos · ${formatBytes(total)}` : "Carregando..."}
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
                {f.rank === 0 ? (items?.length ?? 0) : (counts[f.rank] ?? 0)}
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

      {items && shown.length === 0 ? (
        <div className="empty big">
          {items.length === 0
            ? "Nenhum highlight gravado ainda."
            : "Nenhum highlight com esse filtro."}
        </div>
      ) : (
        <div className="grid">
          {shown.map((h) => (
            <HighlightCard key={h.path} item={h} onPlay={setPlaying} onDelete={setConfirm} />
          ))}
        </div>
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
