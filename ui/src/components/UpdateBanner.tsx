import { useEffect, useState } from "react";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";

type State =
  | { kind: "idle" }
  | { kind: "available"; update: Update }
  | { kind: "downloading"; percent: number | null }
  | { kind: "error"; message: string };

const SIX_HOURS = 6 * 60 * 60 * 1000;

/** Procura versão nova ao abrir (e a cada 6 h) e oferece atualizar no próprio app. */
export default function UpdateBanner({ recording }: { recording: boolean }) {
  const [state, setState] = useState<State>({ kind: "idle" });

  useEffect(() => {
    const look = () =>
      check()
        .then((u) => u && setState((s) => (s.kind === "idle" ? { kind: "available", update: u } : s)))
        .catch(() => {}); // sem internet ou fora do app: tenta de novo depois
    look();
    const t = window.setInterval(look, SIX_HOURS);
    return () => window.clearInterval(t);
  }, []);

  async function install(update: Update) {
    let total = 0;
    let done = 0;
    setState({ kind: "downloading", percent: null });
    try {
      await update.downloadAndInstall((ev) => {
        if (ev.event === "Started") total = ev.data.contentLength ?? 0;
        if (ev.event === "Progress") {
          done += ev.data.chunkLength;
          setState({ kind: "downloading", percent: total ? Math.round((done / total) * 100) : null });
        }
      });
      await relaunch();
    } catch (e) {
      setState({ kind: "error", message: String(e) });
    }
  }

  if (state.kind === "idle") return null;

  return (
    <div className="update" role="status">
      {state.kind === "available" && (
        <>
          <div className="update-title">Versão {state.update.version} disponível</div>
          {recording ? (
            <div className="update-hint">Termine a partida para atualizar.</div>
          ) : (
            <>
              <div className="update-hint">O app fecha, atualiza e abre de novo. Seus vídeos ficam.</div>
              <button className="btn primary small" onClick={() => install(state.update)}>Atualizar agora</button>
            </>
          )}
        </>
      )}
      {state.kind === "downloading" && (
        <>
          <div className="update-title">Baixando atualização{state.percent !== null ? ` · ${state.percent}%` : "..."}</div>
          <div className="update-bar"><span style={{ width: `${state.percent ?? 15}%` }} /></div>
        </>
      )}
      {state.kind === "error" && (
        <>
          <div className="update-title">Não foi possível atualizar</div>
          <div className="update-hint">{state.message}</div>
          <button className="btn small" onClick={() => setState({ kind: "idle" })}>Fechar</button>
        </>
      )}
    </div>
  );
}
