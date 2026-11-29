import { useEffect, useState, type ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, formatBytes, type Estimate, type LibraryStats, type Settings } from "../api";

const EVENTS: { key: keyof Settings["events"]; label: string; hint: string }[] = [
  { key: "kill", label: "Kill", hint: "Uma eliminação" },
  { key: "double", label: "Double Kill", hint: "Duas em sequência" },
  { key: "triple", label: "Triple Kill", hint: "Três em sequência" },
  { key: "quadra", label: "Quadra Kill", hint: "Quatro em sequência" },
  { key: "penta", label: "Penta Kill", hint: "Cinco em sequência" },
];

const RESOLUTIONS: { value: number | null; label: string }[] = [
  { value: null, label: "Igual ao jogo" },
  { value: 1440, label: "1440p" },
  { value: 1080, label: "1080p" },
  { value: 720, label: "720p" },
];

const QUALITIES: { value: Settings["quality"]; label: string }[] = [
  { value: "low", label: "Baixa" },
  { value: "medium", label: "Média" },
  { value: "high", label: "Alta" },
  { value: "ultra", label: "Ultra" },
];

function Toggle({ on, onChange, label }: { on: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button role="switch" aria-checked={on} aria-label={label}
      className={`toggle ${on ? "on" : ""}`} onClick={() => onChange(!on)}>
      <span />
    </button>
  );
}

function Row({ title, hint, children }: { title: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <div className="set-row">
      <div>
        <div className="set-title">{title}</div>
        {hint && <div className="set-hint">{hint}</div>}
      </div>
      <div className="set-control">{children}</div>
    </div>
  );
}

function Segmented<T extends string | number | null>({ options, value, onChange }: {
  options: { value: T; label: string }[]; value: T; onChange: (v: T) => void;
}) {
  return (
    <div className="segmented">
      {options.map((o) => (
        <button key={String(o.value)} className={o.value === value ? "on" : ""}
          onClick={() => onChange(o.value)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

function Slider({ value, min, max, step = 1, suffix, onChange }: {
  value: number; min: number; max: number; step?: number; suffix: string; onChange: (v: number) => void;
}) {
  return (
    <div className="slider">
      <input type="range" min={min} max={max} step={step} value={value}
        style={{ "--p": `${((value - min) / (max - min)) * 100}%` } as React.CSSProperties}
        onChange={(e) => onChange(Number(e.target.value))} />
      <span className="slider-value">{value}{suffix}</span>
    </div>
  );
}

export default function SettingsPage() {
  const [saved, setSaved] = useState<Settings | null>(null);
  const [s, setS] = useState<Settings | null>(null);
  const [est, setEst] = useState<Estimate | null>(null);
  const [stats, setStats] = useState<LibraryStats | null>(null);
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);

  useEffect(() => {
    api.settings().then((v) => {
      setSaved(v);
      setS(v);
    });
    api.stats().then(setStats);
  }, []);

  useEffect(() => {
    if (s) api.estimate(s).then(setEst);
  }, [s]);

  if (!s || !saved) return <section className="page"><p className="muted">Carregando...</p></section>;

  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => setS({ ...s, [k]: v });
  const dirty = JSON.stringify(s) !== JSON.stringify(saved);
  const noEvents = !Object.values(s.events).some(Boolean);

  async function save() {
    try {
      const v = await api.saveSettings(s!);
      setSaved(v);
      setS(v);
      setMsg({ ok: true, text: "Configurações salvas. Valem a partir da próxima partida." });
      api.stats().then(setStats);
    } catch (e) {
      setMsg({ ok: false, text: String(e) });
    }
  }

  async function pickFolder() {
    const dir = await open({ directory: true, defaultPath: s!.outputDir, title: "Pasta dos highlights" });
    if (typeof dir === "string") set("outputDir", dir);
  }

  return (
    <section className="page settings">
      <header className="page-head">
        <h1>Configurações</h1>
        <p className="muted">As mudanças valem a partir da próxima partida.</p>
      </header>

      <div className="set-card">
        <Row title="Gravação automática"
          hint="Grava sozinho os eventos escolhidos abaixo durante as partidas.">
          <Toggle label="Gravação automática" on={s.autoRecord} onChange={(v) => set("autoRecord", v)} />
        </Row>
      </div>

      <h2 className="set-section">Eventos gravados</h2>
      <div className={`set-card ${s.autoRecord ? "" : "disabled"}`}>
        {EVENTS.map((e) => (
          <Row key={e.key} title={e.label} hint={e.hint}>
            <Toggle label={e.label} on={s.events[e.key]}
              onChange={(v) => set("events", { ...s.events, [e.key]: v })} />
          </Row>
        ))}
        {noEvents && <div className="set-warn">Nenhum evento selecionado: nada será gravado.</div>}
        <div className="set-note">
          Uma sequência gera um único vídeo, com o tipo final alcançado (ex.: um penta não gera
          também double, triple e quadra).
        </div>
      </div>

      <h2 className="set-section">Tempo de gravação</h2>
      <div className="set-card">
        <Row title="Antes do evento" hint="Contado a partir do primeiro kill da sequência.">
          <Slider value={s.preRoll} min={5} max={120} step={5} suffix="s" onChange={(v) => set("preRoll", v)} />
        </Row>
        <Row title="Depois do evento" hint="Contado a partir do último kill da sequência.">
          <Slider value={s.postRoll} min={5} max={60} step={5} suffix="s" onChange={(v) => set("postRoll", v)} />
        </Row>
      </div>

      <h2 className="set-section">Qualidade</h2>
      <div className="set-card">
        <Row title="Resolução">
          <Segmented options={RESOLUTIONS} value={s.resolution} onChange={(v) => set("resolution", v)} />
        </Row>
        <Row title="FPS" hint="60 é o recomendado: é o máximo que redes sociais exibem.">
          <Segmented options={[30, 60, 120, 144].map((f) => ({ value: f, label: String(f) }))}
            value={s.fps} onChange={(v) => set("fps", v)} />
        </Row>
        <Row title="Qualidade do vídeo">
          <Segmented options={QUALITIES} value={s.quality} onChange={(v) => set("quality", v)} />
        </Row>
        {est && (
          <div className="set-note">
            {est.bitrateMbps} Mbps · ~{est.mbPerMinute} MB por minuto de vídeo · ~{est.bufferRamMb} MB
            de RAM durante a partida
          </div>
        )}
      </div>

      <h2 className="set-section">Áudio</h2>
      <div className="set-card">
        <Row title="Som do jogo" hint="Apenas o League of Legends — sem Discord ou música.">
          <Toggle label="Som do jogo" on={s.gameAudio} onChange={(v) => set("gameAudio", v)} />
        </Row>
        <Row title="Volume do jogo">
          <Slider value={s.gameVolume} min={0} max={200} step={5} suffix="%"
            onChange={(v) => set("gameVolume", v)} />
        </Row>
        <Row title="Microfone" hint="Microfone padrão do Windows.">
          <Toggle label="Microfone" on={s.mic} onChange={(v) => set("mic", v)} />
        </Row>
        <Row title="Volume do microfone">
          <Slider value={s.micVolume} min={0} max={200} step={5} suffix="%"
            onChange={(v) => set("micVolume", v)} />
        </Row>
      </div>

      <h2 className="set-section">Armazenamento</h2>
      <div className="set-card">
        <Row title="Pasta dos vídeos" hint={<span className="path">{s.outputDir}</span>}>
          <button className="btn ghost" onClick={pickFolder}>Alterar</button>
        </Row>
        <Row title="Espaço utilizado">
          <span className="set-value">
            {stats ? `${formatBytes(stats.totalBytes)} · ${stats.count} vídeos` : "—"}
          </span>
        </Row>
        <Row title="Limite de armazenamento"
          hint="Ao passar do limite, os vídeos mais antigos vão para a Lixeira.">
          <div className="inline">
            {s.storageLimitGb !== null && (
              <input className="num" type="number" min={1} step={1} value={s.storageLimitGb}
                onChange={(e) => set("storageLimitGb", Math.max(1, Number(e.target.value) || 1))} />
            )}
            {s.storageLimitGb !== null && <span className="muted-inline">GB</span>}
            <Toggle label="Limite de armazenamento" on={s.storageLimitGb !== null}
              onChange={(v) => set("storageLimitGb", v ? 20 : null)} />
          </div>
        </Row>
      </div>

      <div className={`savebar ${dirty || msg ? "show" : ""}`}>
        {msg && !dirty ? (
          <span className={msg.ok ? "ok" : "bad"}>{msg.text}</span>
        ) : (
          <span>Você tem alterações não salvas.</span>
        )}
        <span className="spacer" />
        <button className="btn ghost" onClick={async () => setS(await api.defaultSettings())}>
          Restaurar padrões
        </button>
        {dirty && <button className="btn ghost" onClick={() => setS(saved)}>Descartar</button>}
        <button className="btn primary" disabled={!dirty} onClick={save}>Salvar</button>
      </div>
    </section>
  );
}
