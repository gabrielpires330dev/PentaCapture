import { useEffect, useState } from "react";
import { api, lcuImg, type MatchEntry } from "../api";
import { Icon } from "../App";

function duration(s: number) {
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

function when(ms: number) {
  const d = new Date(ms);
  return d.toLocaleString("pt-BR", { hour: "2-digit", minute: "2-digit" }) + "  ·  " +
    d.toLocaleDateString("pt-BR");
}

function Img({ path, className }: { path: string; className: string }) {
  return path ? <img className={className} src={lcuImg(path)} alt="" loading="lazy" /> : <span className={`${className} empty-slot`} />;
}

export default function History({ onOpenGame }: { onOpenGame: (id: string) => void }) {
  const [list, setList] = useState<MatchEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  async function load() {
    setLoading(true);
    setError(null);
    try {
      setList(await api.matchHistory());
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }
  useEffect(() => {
    load();
  }, []);

  return (
    <section className="page">
      <header className="page-head row">
        <div>
          <h1>Histórico de partidas</h1>
          <p className="muted">As suas últimas 20 partidas, direto do cliente do League of Legends.</p>
        </div>
        <button className="btn" onClick={load} disabled={loading}>
          <Icon d="M20 11a8 8 0 10-2.3 5.7M20 4v7h-7" /> {loading ? "Atualizando..." : "Atualizar"}
        </button>
      </header>

      {error && (
        <div className="panel empty">
          {error.includes("não está aberto")
            ? "Abra o cliente do League of Legends para ver o histórico."
            : `Não foi possível ler o histórico: ${error}`}
        </div>
      )}

      {list && list.length === 0 && <div className="panel empty">Nenhuma partida no histórico.</div>}

      {list && list.length > 0 && (
        <ol className="history">
          {list.map((m) => {
            const result = m.remake ? "Remake" : m.win ? "Vitória" : "Derrota";
            return (
              <li key={m.gameId}
                className={`match ${m.remake ? "remake" : m.win ? "win" : "lose"} ${m.recordedGameId ? "clickable" : ""}`}
                onClick={() => m.recordedGameId && onOpenGame(m.recordedGameId)}
                title={m.recordedGameId ? "Abrir a gravação desta partida" : undefined}>
                <div className="m-champ">
                  <Img path={m.championIcon} className="champ-icon" />
                  <span className="champ-level">{m.champLevel}</span>
                </div>

                <div className="m-result">
                  <strong>{result}</strong>
                  <span className="m-queue">{m.queueName || m.gameMode}</span>
                  <span className="m-spells">
                    {m.spells.map((p, i) => <Img key={i} path={p} className="spell" />)}
                  </span>
                </div>

                <div className="m-build">
                  <div className="items">
                    {m.items.map((p, i) => <Img key={i} path={p} className={`item ${i === 6 ? "trinket" : ""}`} />)}
                  </div>
                  <div className="m-stats">
                    <span className="kda">{m.kills} / {m.deaths} / {m.assists}</span>
                    <span title="Tropas abatidas">{m.cs} <small>CS</small></span>
                    <span title="Ouro">{m.gold.toLocaleString("pt-BR")} <small>ouro</small></span>
                  </div>
                </div>

                <div className="m-when">
                  <span>{m.mapName}</span>
                  <span className="muted-inline">{duration(m.durationSecs)}  ·  {when(m.creationMs)}</span>
                </div>

                {m.recordedGameId ? (
                  <button className="m-action on" title="Ver highlights desta partida"
                    onClick={(e) => { e.stopPropagation(); onOpenGame(m.recordedGameId!); }}>
                    <Icon d="M4 5h16v14H4zM10 9l5 3-5 3z" />
                  </button>
                ) : (
                  <span className="m-action" title="Sem highlights gravados">
                    <Icon d="M4 5h16v14H4zM10 9l5 3-5 3z" />
                  </span>
                )}
              </li>
            );
          })}
        </ol>
      )}
    </section>
  );
}
