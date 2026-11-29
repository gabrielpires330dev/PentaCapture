import { useEffect, useRef, useState } from "react";
import { api, modeLabel, on, type Activity, type Settings, type Status } from "../api";
import { Led, LedButton, Panel, PowerButton, Rocker, TickSlider } from "../components/controls";

interface Props {
  status: Status | null;
  activity: (Activity & { at: number })[];
}

const EVENTS: { key: keyof Settings["events"]; label: string; sub: string }[] = [
  { key: "kill", label: "Kill", sub: "1 abate" },
  { key: "double", label: "Double", sub: "2 seguidos" },
  { key: "triple", label: "Triple", sub: "3 seguidos" },
  { key: "quadra", label: "Quadra", sub: "4 seguidos" },
  { key: "penta", label: "Penta", sub: "5 seguidos" },
];

export default function Overview({ status, activity }: Props) {
  const [s, setS] = useState<Settings | null>(null);
  const [saveState, setSaveState] = useState<"idle" | "saved" | "error">("idle");
  const timer = useRef<number>(0);

  useEffect(() => {
    api.settings().then(setS);
    // Pausar/retomar pela bandeja
    const un = on<Settings>("settings-changed", setS);
    return () => {
      un.then((f) => f());
    };
  }, []);

  /** Altera e salva na hora (é um painel de controle, não um formulário). */
  async function apply(next: Settings) {
    setS(next);
    try {
      setS(await api.saveSettings(next));
      setSaveState("saved");
    } catch {
      setSaveState("error");
    }
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setSaveState("idle"), 2500);
  }

  if (!s) return <section className="page"><p className="muted">Carregando...</p></section>;

  const inGame = status?.connection === "in_game";
  const recording = !!status?.recording;
  const anyEvent = Object.values(s.events).some(Boolean);

  return (
    <section className="page">
      <header className="page-head row">
        <div>
          <h1>Painel de gravação</h1>
          <p className="muted">
            {saveState === "saved" && <span className="toast ok">Salvo. Vale a partir da próxima partida.</span>}
            {saveState === "error" && <span className="toast bad">Não foi possível salvar. Tente de novo.</span>}
            {saveState === "idle" && "Escolha o que gravar. As mudanças são salvas na hora."}
          </p>
        </div>
        <div className="status-strip" aria-live="polite">
          <span className="status-item on"><Led on />App ativo</span>
          <span className={`status-item ${inGame ? "on" : ""}`}><Led on={inGame} />
            {inGame ? `${status?.champion} · ${modeLabel(status?.mode ?? "")}` : "Aguardando partida"}
          </span>
          <span className={`status-item ${recording ? "on" : ""}`}><Led on={recording} tone="red" pulse />
            {recording ? "Gravando" : "Sem gravar"}
          </span>
        </div>
      </header>

      {status?.error && <div className="notice bad">Falha na gravação: {status.error}</div>}
      {status?.warnings?.length ? <div className="notice">{status.warnings.join(" · ")}</div> : null}

      <div className="deck">
        <Panel className="power-panel">
          <PowerButton label="Gravação automática" on={s.autoRecord}
            onChange={(v) => apply({ ...s, autoRecord: v })} />
          <div className={`power-state ${s.autoRecord ? "on" : ""}`}>
            {s.autoRecord ? "Gravação automática ligada" : "Gravação automática desligada"}
          </div>
          <p className="power-detail">
            {s.autoRecord
              ? "Os momentos escolhidos ao lado são salvos sozinhos durante a partida."
              : "O app acompanha as partidas, mas não grava nada."}
          </p>
          <hr className="glow-line" />
          <dl className="engine-info">
            <div><dt>Encoder</dt><dd>{status?.encoder || "detectado na partida"}</dd></div>
            <div><dt>Áudio</dt><dd>{[s.gameAudio && "jogo", s.mic && "microfone"].filter(Boolean).join(" + ") || "desligado"}</dd></div>
            <div><dt>Vídeo</dt><dd>{s.resolution ? `${s.resolution}p` : "resolução do jogo"} · {s.fps} fps</dd></div>
          </dl>
        </Panel>

        <div className="deck-col">
          <Panel title="O que gravar">
            <div className="events-grid">
              {EVENTS.map((e) => (
                <LedButton key={e.key} on={s.events[e.key]} sub={e.sub} disabled={!s.autoRecord}
                  onChange={(v) => apply({ ...s, events: { ...s.events, [e.key]: v } })}>
                  {e.label}
                </LedButton>
              ))}
            </div>
            <p className="panel-note">
              {anyEvent
                ? "Cada sequência vira um vídeo só, com o tipo final: um penta não gera também double, triple e quadra."
                : "Nenhum tipo selecionado: nenhum highlight será salvo."}
            </p>
            <div className="option-row" style={{ marginTop: 18 }}>
              <div>
                <div className="option-title">Gravar a partida inteira</div>
                <div className="option-hint">
                  Além dos highlights, salva a partida do início ao fim. Ocupa vários GB por partida.
                </div>
              </div>
              <Rocker label="Gravar a partida inteira" on={s.recordFullGame} disabled={!s.autoRecord}
                onChange={(v) => apply({ ...s, recordFullGame: v })} />
            </div>
          </Panel>

          <Panel title="Duração dos highlights">
            <div className="timing">
              <div>
                <div className="timing-label">Antes do primeiro kill</div>
                <div className="timing-hint">O que aconteceu até a jogada.</div>
                <TickSlider label="Segundos antes do kill" value={s.preRoll} min={5} max={120} step={5} unit="s"
                  onChange={(v) => setS({ ...s, preRoll: v })}
                  onCommit={(v) => apply({ ...s, preRoll: v })} />
              </div>
              <div>
                <div className="timing-label">Depois do último kill</div>
                <div className="timing-hint">A reação depois da jogada.</div>
                <TickSlider label="Segundos depois do kill" value={s.postRoll} min={5} max={60} step={5} unit="s"
                  onChange={(v) => setS({ ...s, postRoll: v })}
                  onCommit={(v) => apply({ ...s, postRoll: v })} />
              </div>
            </div>
          </Panel>
        </div>

        <Panel title="Atividade" className="deck-wide" aside={<span className="muted-inline">Eventos desta sessão</span>}>
          {activity.length === 0 ? (
            <div className="console"><div className="empty">Entre numa partida: os kills e os vídeos salvos aparecem aqui.</div></div>
          ) : (
            <div className="console"><Feed items={activity} /></div>
          )}
        </Panel>
      </div>
    </section>
  );
}

const ICONS: Record<string, string> = {
  kill: "M4 20 14 10M14 4l6 6-3 1-4-4zM5 15l4 4",
  multikill: "M12 3l2.6 5.6 6 .7-4.5 4.1 1.3 6L12 16.4 6.6 19.4l1.3-6L3.4 9.3l6-.7z",
  saved: "M5 12.5l4.5 4.5L19 7.5",
  warn: "M12 4 21 20H3zM12 10v4M12 17v.5",
  error: "M6 6l12 12M18 6 6 18",
  info: "M12 8v.5M12 11v5",
};

type Item = Activity & { at: number };

/** Feed da sessão: partidas separadas por divisórias, cada evento com ícone e tempo de jogo. */
function Feed({ items }: { items: Item[] }) {
  return (
    <ol className="feed">
      {items.map((a, i) => {
        const clock = new Date(a.at).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
        if (a.level === "phase") {
          return (
            <li key={a.at + "-" + i} className="feed-phase">
              <span>{a.message}</span><time>{clock}</time>
            </li>
          );
        }
        const m = /^\[(\d+:\d{2})\]\s*(.*)$/.exec(a.message);
        const gameTime = m?.[1];
        const text = m ? m[2] : a.message;
        return (
          <li key={a.at + "-" + i} className={`feed-row feed-${a.level}`}>
            <time>{clock}</time>
            <span className="feed-icon" aria-hidden>
              {a.level !== "skip" && (
                <svg viewBox="0 0 24 24"><path d={ICONS[a.level] ?? ICONS.info} /></svg>
              )}
            </span>
            <span className="feed-text">{text}</span>
            {gameTime && <span className="feed-gt" title="Tempo de jogo">{gameTime}</span>}
          </li>
        );
      })}
    </ol>
  );
}
