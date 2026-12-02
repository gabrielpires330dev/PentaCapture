import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { enable } from "@tauri-apps/plugin-autostart";
import { api, type Settings } from "../api";
import { LedButton, Rocker, TickSlider } from "./controls";

const EVENTS: { key: keyof Settings["events"]; label: string; sub: string }[] = [
  { key: "kill", label: "Kill", sub: "1 abate" },
  { key: "double", label: "Double", sub: "2 seguidos" },
  { key: "triple", label: "Triple", sub: "3 seguidos" },
  { key: "quadra", label: "Quadra", sub: "4 seguidos" },
  { key: "penta", label: "Penta", sub: "5 seguidos" },
];

/** Primeira abertura: o essencial para começar a gravar, numa tela só. */
export default function Welcome({ onDone }: { onDone: () => void }) {
  const [s, setS] = useState<Settings | null>(null);
  const [autostart, setAutostart] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    api.settings().then(setS);
  }, []);

  if (!s) return null;

  async function pickFolder() {
    const dir = await open({ directory: true, defaultPath: s!.outputDir, title: "Pasta dos vídeos" });
    if (typeof dir === "string") setS({ ...s!, outputDir: dir });
  }

  async function start() {
    setSaving(true);
    setError(null);
    try {
      await api.saveSettings(s!);
      if (autostart) await enable().catch(() => {});
      await api.finishFirstRun();
      onDone();
    } catch (e) {
      setError(String(e));
      setSaving(false);
    }
  }

  return (
    <div className="welcome-backdrop">
      <section className="welcome" role="dialog" aria-modal="true" aria-labelledby="welcome-title">
        <header className="welcome-head">
          <img className="brand-mark big" src="/logo.png" alt="" />
          <div>
            <h1 id="welcome-title">Bem-vindo ao PentaCapture</h1>
            <p className="muted">
              Ele grava sozinho as suas jogadas no League of Legends. Ajuste o básico e pronto: o resto fica nas Configurações.
            </p>
          </div>
        </header>

        <div className="welcome-step">
          <div className="welcome-label">
            <div className="set-title">Onde salvar os vídeos</div>
            <div className="set-hint path">{s.outputDir}</div>
          </div>
          <button className="btn" onClick={pickFolder}>Alterar pasta</button>
        </div>

        <div className="welcome-step column">
          <div className="welcome-label">
            <div className="set-title">O que gravar</div>
            <div className="set-hint">Cada sequência vira um vídeo só, com o tipo final.</div>
          </div>
          <div className="events-grid">
            {EVENTS.map((e) => (
              <LedButton key={e.key} on={s.events[e.key]} sub={e.sub}
                onChange={(v) => setS({ ...s, events: { ...s.events, [e.key]: v } })}>
                {e.label}
              </LedButton>
            ))}
          </div>
        </div>

        <div className="welcome-step column">
          <div className="welcome-label">
            <div className="set-title">Duração dos highlights</div>
            <div className="set-hint">Quanto do vídeo fica antes do primeiro kill e depois do último.</div>
          </div>
          <div className="timing">
            <div>
              <div className="timing-label">Antes do primeiro kill</div>
              <TickSlider label="Segundos antes do kill" value={s.preRoll} min={5} max={120} step={5} unit="s"
                onChange={(v) => setS({ ...s, preRoll: v })} />
            </div>
            <div>
              <div className="timing-label">Depois do último kill</div>
              <TickSlider label="Segundos depois do kill" value={s.postRoll} min={5} max={60} step={5} unit="s"
                onChange={(v) => setS({ ...s, postRoll: v })} />
            </div>
          </div>
        </div>

        <div className="welcome-step">
          <div className="welcome-label">
            <div className="set-title">Gravar a partida inteira</div>
            <div className="set-hint">Além dos highlights. Ocupa vários GB por partida.</div>
          </div>
          <Rocker label="Gravar a partida inteira" on={s.recordFullGame}
            onChange={(v) => setS({ ...s, recordFullGame: v })} />
        </div>

        <div className="welcome-step">
          <div className="welcome-label">
            <div className="set-title">Iniciar com o Windows</div>
            <div className="set-hint">Abre na bandeja ao ligar o PC, pronto para gravar.</div>
          </div>
          <Rocker label="Iniciar com o Windows" on={autostart} onChange={setAutostart} />
        </div>

        <footer className="welcome-foot">
          {error && <span className="toast bad">Não foi possível salvar: {error}</span>}
          <span className="spacer" />
          <button className="btn primary" disabled={saving} onClick={start}>
            {saving ? "Salvando..." : "Começar a gravar"}
          </button>
        </footer>
      </section>
    </div>
  );
}
