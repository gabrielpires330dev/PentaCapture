import { useEffect } from "react";
import { api, fileUrl, formatDate, type Highlight } from "../api";
import { Icon } from "../App";
import { KindTag } from "./HighlightCard";

export default function Player({ item, onClose }: { item: Highlight; onClose: () => void }) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="modal" onClick={onClose}>
      <div className="player" onClick={(e) => e.stopPropagation()}>
        <video src={fileUrl(item.path)} controls autoPlay />
        <footer>
          <span style={{ position: "relative", display: "inline-flex" }}><KindTag kind={item.kind} rank={item.kindRank} /></span>
          <strong>{item.champion}</strong>
          <span className="muted">{formatDate(item)}</span>
          <span className="spacer" />
          <button className="btn ghost" onClick={() => api.showInFolder(item.path)}>
            <Icon d="M3 7h6l2 2h10v10H3z" /> Abrir local
          </button>
          <button className="btn ghost" onClick={onClose}>Fechar</button>
        </footer>
      </div>
    </div>
  );
}
