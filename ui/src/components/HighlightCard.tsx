import { useEffect, useState } from "react";
import { api, fileUrl, formatDate, formatDuration, type Highlight } from "../api";
import { Icon } from "../App";
import { RankMeter } from "./controls";

export const KIND_CLASS: Record<number, string> = {
  5: "k-penta",
  4: "k-quadra",
  3: "k-triple",
  2: "k-double",
  1: "k-kill",
  0: "k-unknown",
};

export const kindClass = (h: { kind: string; kindRank: number }) =>
  h.kind === "Partida completa" ? "k-full" : KIND_CLASS[h.kindRank];

export function KindTag({ kind, rank }: { kind: string; rank: number }) {
  if (kind === "Partida completa") return <span className="kind-tag full">Partida completa</span>;
  return (
    <span className="kind-tag">
      <RankMeter rank={rank} />
      {kind}
    </span>
  );
}

interface Props {
  item: Highlight;
  onPlay: (h: Highlight) => void;
  onDelete?: (h: Highlight) => void;
  compact?: boolean;
}

export default function HighlightCard({ item, onPlay, onDelete, compact }: Props) {
  const [thumb, setThumb] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    api.thumbnail(item.path).then(
      (p) => alive && setThumb(fileUrl(p)),
      () => {},
    );
    return () => {
      alive = false;
    };
  }, [item.path]);

  return (
    <article className={`card ${compact ? "compact" : ""}`}>
      <button className="thumb" onClick={() => onPlay(item)} aria-label="Reproduzir">
        {thumb ? <img src={thumb} alt="" loading="lazy" /> : <div className="thumb-skeleton" />}
        <span className="play"><Icon d="M8 5v14l11-7z" size={22} /></span>
        <span className="duration">{formatDuration(item.durationSecs)}</span>
        <KindTag kind={item.kind} rank={item.kindRank} />
      </button>
      <div className="card-body">
        <div>
          <div className="card-title">{item.champion || "—"}</div>
          <div className="card-meta">{formatDate(item)}</div>
        </div>
        {!compact && (
          <div className="card-actions">
            <button className="icon-btn" title="Abrir local do arquivo"
              onClick={() => api.showInFolder(item.path)}>
              <Icon d="M3 7h6l2 2h10v10H3z" />
            </button>
            {onDelete && (
              <button className="icon-btn danger" title="Excluir" onClick={() => onDelete(item)}>
                <Icon d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13" />
              </button>
            )}
          </div>
        )}
      </div>
    </article>
  );
}
