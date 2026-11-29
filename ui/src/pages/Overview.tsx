import { useEffect, useState } from "react";
import { api, formatBytes, type Activity, type Highlight, type LibraryStats, type Status } from "../api";
import HighlightCard from "../components/HighlightCard";
import Player from "../components/Player";

interface Props {
  status: Status | null;
  activity: (Activity & { at: number })[];
  libraryVersion: number;
  onOpenLibrary: () => void;
}

function StatusTile({ label, value, detail, tone }: {
  label: string; value: string; detail?: string; tone: "ok" | "live" | "idle" | "bad";
}) {
  return (
    <div className="tile">
      <div className="tile-label"><span className={`pip ${tone}`} />{label}</div>
      <div className="tile-value">{value}</div>
      {detail && <div className="tile-detail">{detail}</div>}
    </div>
  );
}

export default function Overview({ status, activity, libraryVersion, onOpenLibrary }: Props) {
  const [stats, setStats] = useState<LibraryStats | null>(null);
  const [recent, setRecent] = useState<Highlight[]>([]);
  const [playing, setPlaying] = useState<Highlight | null>(null);

  useEffect(() => {
    api.stats().then(setStats);
    api.highlights().then((l) => setRecent(l.slice(0, 4)));
  }, [libraryVersion]);

  const inGame = status?.connection === "in_game";
  const audio = status
    ? [status.gameAudio && "jogo", status.mic && "microfone"].filter(Boolean).join(" + ") || "sem áudio"
    : "";

  return (
    <section className="page">
      <header className="page-head">
        <h1>Visão geral</h1>
        <p className="muted">O PentaCapture grava sozinho os seus melhores momentos.</p>
      </header>

      <div className="tiles">
        <StatusTile label="Aplicativo" value="Ativo" detail="Monitorando em segundo plano" tone="ok" />
        <StatusTile
          label="League of Legends"
          value={inGame ? "Em partida" : "Aguardando"}
          detail={inGame ? `${status?.champion} · ${status?.mode}` : "Entre numa partida para começar"}
          tone={inGame ? "live" : "idle"}
        />
        <StatusTile
          label="Gravação"
          value={status?.error ? "Falhou" : status?.recording ? "Gravando" : "Parada"}
          detail={status?.error ?? (status?.recording ? `${status.encoder} · ${audio}` : "Inicia com a partida")}
          tone={status?.error ? "bad" : status?.recording ? "live" : "idle"}
        />
        <StatusTile
          label="Highlights salvos"
          value={stats ? String(stats.count) : "—"}
          detail={stats ? `${formatBytes(stats.totalBytes)} em disco` : undefined}
          tone="ok"
        />
      </div>

      {status?.warnings?.length ? (
        <div className="notice">{status.warnings.join(" · ")}</div>
      ) : null}

      <div className="overview-grid">
        <div className="panel">
          <div className="panel-head">
            <h2>Últimos highlights</h2>
            {recent.length > 0 && <button className="link" onClick={onOpenLibrary}>Ver todos</button>}
          </div>
          {recent.length === 0 ? (
            <div className="empty">
              Nenhum highlight ainda. Jogue uma partida e eles aparecem aqui automaticamente.
            </div>
          ) : (
            <div className="recent">
              {recent.map((h) => (
                <HighlightCard key={h.path} item={h} onPlay={setPlaying} compact />
              ))}
            </div>
          )}
        </div>

        <div className="panel">
          <div className="panel-head"><h2>Atividade</h2></div>
          {activity.length === 0 ? (
            <div className="empty">Os eventos da partida aparecem aqui.</div>
          ) : (
            <ul className="feed">
              {activity.map((a, i) => (
                <li key={a.at + "-" + i} className={`feed-${a.level}`}>
                  <time>{new Date(a.at).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" })}</time>
                  {a.message}
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>

      {playing && <Player item={playing} onClose={() => setPlaying(null)} />}
    </section>
  );
}
