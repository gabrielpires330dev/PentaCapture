import { useEffect, useState } from "react";
import { api, fileUrl, formatBytes, formatGameDate, modeLabel, type Game } from "../api";
import { KindTag } from "./HighlightCard";

const RANK_LABEL: Record<number, string> = {
  5: "Penta Kill",
  4: "Quadra Kill",
  3: "Triple Kill",
  2: "Double Kill",
  1: "Kill",
};

/** Melhor highlight da partida (maior tipo; em empate, o mais recente). */
function bestOf(g: Game) {
  return [...g.highlights].sort((a, b) => b.kindRank - a.kindRank || b.modifiedMs - a.modifiedMs)[0];
}

export default function GameCard({ game, onOpen }: { game: Game; onOpen: (g: Game) => void }) {
  const [thumb, setThumb] = useState<string | null>(null);
  const best = bestOf(game) ?? game.fullGame ?? undefined;

  useEffect(() => {
    let alive = true;
    if (best) api.thumbnail(best.path).then((p) => alive && setThumb(fileUrl(p)), () => {});
    return () => {
      alive = false;
    };
  }, [best?.path]);

  const n = game.highlights.length;

  return (
    <button className="game-card" onClick={() => onOpen(game)}>
      <div className="game-thumb">
        {thumb ? <img src={thumb} alt="" loading="lazy" /> : <div className="thumb-skeleton" />}
        {game.bestRank > 0 && (
          <KindTag kind={RANK_LABEL[game.bestRank]} rank={game.bestRank} />
        )}
        {game.fullGame && <span className="full-tag">Partida completa</span>}
        {game.result && (
          <span className={`result ${game.result === "Win" ? "win" : "lose"}`}>
            {game.result === "Win" ? "Vitória" : "Derrota"}
          </span>
        )}
      </div>
      <div className="game-body">
        <div className="game-title">
          <strong>{game.champion || "—"}</strong>
          <span className="muted-inline">{modeLabel(game.gameMode)}</span>
        </div>
        <div className="card-meta">{formatGameDate(game)}</div>
        <div className="game-foot">
          <span>{n} highlight{n === 1 ? "" : "s"}</span>
          <span className="muted-inline">{formatBytes(game.totalBytes)}</span>
        </div>
      </div>
    </button>
  );
}
