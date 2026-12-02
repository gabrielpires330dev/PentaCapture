import { useEffect, useState, type ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { disable, enable, isEnabled } from "@tauri-apps/plugin-autostart";
import { api, formatBytes, type Estimate, type LibraryStats, type OtherApp, type Settings } from "../api";
import { KeyGroup, Panel, Rocker, TickSlider } from "../components/controls";

const RESOLUTIONS: { value: number | null; label: string }[] = [
  { value: null, label: "Do jogo" },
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

export default function SettingsPage() {
  const [saved, setSaved] = useState<Settings | null>(null);
  const [s, setS] = useState<Settings | null>(null);
  const [est, setEst] = useState<Estimate | null>(null);
  const [stats, setStats] = useState<LibraryStats | null>(null);
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const [autostart, setAutostart] = useState<boolean | null>(null);

  useEffect(() => {
    isEnabled().then(setAutostart, () => setAutostart(false));
  }, []);

  async function toggleAutostart(v: boolean) {
    try {
      await (v ? enable() : disable());
      setAutostart(await isEnabled());
    } catch (e) {
      setMsg({ ok: false, text: `Não foi possível alterar a inicialização: ${e}` });
    }
  }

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

  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => {
    setMsg(null);
    setS({ ...s, [k]: v });
  };
  const dirty = JSON.stringify(s) !== JSON.stringify(saved);

  async function save() {
    try {
      const v = await api.saveSettings(s!);
      setSaved(v);
      setS(v);
      setMsg({ ok: true, text: "Configurações salvas. Valem a partir da próxima partida." });
      api.stats().then(setStats);
    } catch (e) {
      setMsg({ ok: false, text: `Não foi possível salvar: ${e}` });
    }
  }

  async function pickFolder() {
    const dir = await open({ directory: true, defaultPath: s!.outputDir, title: "Pasta dos vídeos" });
    if (typeof dir === "string") set("outputDir", dir);
  }

  // Restaura só o que esta tela controla; o painel de gravação fica como está.
  async function restore() {
    const d = await api.defaultSettings();
    setS({
      ...s!,
      resolution: d.resolution, fps: d.fps, quality: d.quality,
      gameAudio: d.gameAudio, gameVolume: d.gameVolume, mic: d.mic, micVolume: d.micVolume,
      otherAppsAudio: d.otherAppsAudio, otherApps: d.otherApps,
      outputDir: d.outputDir, storageLimitGb: d.storageLimitGb,
    });
  }

  return (
    <section className="page settings">
      <header className="page-head">
        <h1>Configurações</h1>
        <p className="muted">Qualidade, áudio e onde os vídeos ficam. O que gravar fica no Painel de gravação.</p>
      </header>

      <Panel title="Vídeo">
        <Row title="Resolução">
          <KeyGroup options={RESOLUTIONS} value={s.resolution} onChange={(v) => set("resolution", v)} />
        </Row>
        <Row title="Quadros por segundo" hint="60 é o máximo que as redes sociais exibem.">
          <KeyGroup options={[30, 60, 120, 144].map((f) => ({ value: f, label: String(f) }))}
            value={s.fps} onChange={(v) => set("fps", v)} />
        </Row>
        <Row title="Qualidade">
          <KeyGroup options={QUALITIES} value={s.quality} onChange={(v) => set("quality", v)} />
        </Row>
        {est && (
          <div className="estimate">
            <span><b>{est.bitrateMbps}</b>Mbps</span>
            <span><b>{est.mbPerMinute}</b>MB por minuto de vídeo</span>
            <span><b>{est.bufferRamMb}</b>MB de RAM na partida</span>
          </div>
        )}
      </Panel>

      <Panel title="Áudio">
        <Row title="Som do jogo" hint="Só o League of Legends, sem Discord ou música.">
          <Rocker label="Som do jogo" on={s.gameAudio} onChange={(v) => set("gameAudio", v)} />
        </Row>
        <Row title="Volume do jogo">
          <TickSlider label="Volume do jogo" value={s.gameVolume} min={0} max={200} step={10} unit="%"
            onChange={(v) => set("gameVolume", v)} />
        </Row>
        <Row title="Microfone" hint="Microfone padrão do Windows.">
          <Rocker label="Microfone" on={s.mic} onChange={(v) => set("mic", v)} />
        </Row>
        <Row title="Volume do microfone">
          <TickSlider label="Volume do microfone" value={s.micVolume} min={0} max={200} step={10} unit="%"
            onChange={(v) => set("micVolume", v)} />
        </Row>
        <Row title="Som de outros apps"
          hint="Grava também o som de apps como Discord ou TeamSpeak, numa trilha própria e na mistura.">
          <Rocker label="Som de outros apps" on={s.otherAppsAudio} onChange={(v) => set("otherAppsAudio", v)} />
        </Row>
        {s.otherAppsAudio && (
          <AppPicker apps={s.otherApps} onChange={(v) => set("otherApps", v)} />
        )}
      </Panel>

      <Panel title="Sistema">
        <Row title="Iniciar com o Windows"
          hint="Abre minimizado na bandeja ao ligar o PC, pronto para gravar. Vale na hora.">
          <Rocker label="Iniciar com o Windows" on={!!autostart} disabled={autostart === null}
            onChange={toggleAutostart} />
        </Row>
        <Row title="Fechar a janela"
          hint="O app continua rodando na bandeja, ao lado do relógio. Para encerrar de vez, use Sair no menu do ícone.">
          <span className="muted-inline">Minimiza para a bandeja</span>
        </Row>
      </Panel>

      <Panel title="Armazenamento">
        <Row title="Pasta dos vídeos" hint={<span className="path">{s.outputDir}</span>}>
          <button className="btn" onClick={pickFolder}>Alterar pasta</button>
        </Row>
        <Row title="Espaço usado">
          <span className="muted-inline">
            {stats ? `${formatBytes(stats.totalBytes)} em ${stats.count} vídeos` : "—"}
          </span>
        </Row>
        <Row title="Limite de espaço" hint="Passou do limite, os vídeos mais antigos vão para a Lixeira.">
          {s.storageLimitGb !== null && (
            <>
              <input className="num" type="number" min={1} step={1} aria-label="Limite em GB"
                value={s.storageLimitGb}
                onChange={(e) => set("storageLimitGb", Math.max(1, Number(e.target.value) || 1))} />
              <span className="muted-inline">GB</span>
            </>
          )}
          <Rocker label="Limite de espaço" on={s.storageLimitGb !== null}
            onChange={(v) => set("storageLimitGb", v ? 20 : null)} />
        </Row>
      </Panel>

      <AboutPanel />

      <div className={`savebar ${dirty || msg ? "show" : ""}`}>
        {msg ? (
          <span className={`toast ${msg.ok ? "ok" : "bad"}`}>{msg.text}</span>
        ) : (
          <span className="toast">Há alterações não salvas.</span>
        )}
        <span className="spacer" />
        <button className="btn" onClick={restore}>Restaurar padrões</button>
        {dirty && <button className="btn" onClick={() => setS(saved)}>Descartar</button>}
        <button className="btn primary" disabled={!dirty} onClick={save}>Salvar</button>
      </div>
    </section>
  );
}

/** Nomes amigáveis para executáveis conhecidos. */
const KNOWN_APPS: Record<string, string> = {
  "discord.exe": "Discord",
  "ts3client_win64.exe": "TeamSpeak 3",
  "teamspeak.exe": "TeamSpeak",
  "spotify.exe": "Spotify",
  "chrome.exe": "Google Chrome",
  "msedge.exe": "Microsoft Edge",
  "firefox.exe": "Firefox",
  "ms-teams.exe": "Microsoft Teams",
};
const appLabel = (exe: string) => KNOWN_APPS[exe.toLowerCase()] ?? exe.replace(/\.exe$/i, "");

/** Apps favoritos (cada um com liga/desliga) e a janela para adicionar novos. */
function AppPicker({ apps, onChange }: { apps: OtherApp[]; onChange: (v: OtherApp[]) => void }) {
  const [adding, setAdding] = useState(false);
  const [running, setRunning] = useState<{ exe: string; audio: boolean }[] | null>(null);

  const refresh = () => {
    setRunning(null);
    api.audioApps().then(setRunning, () => setRunning([]));
  };
  useEffect(() => {
    if (adding) refresh();
  }, [adding]);

  const has = (exe: string) => apps.some((a) => a.exe.toLowerCase() === exe.toLowerCase());
  const add = (exe: string) => {
    const e = exe.trim();
    if (!e) return;
    const name = /\.exe$/i.test(e) ? e : `${e}.exe`;
    // Já é favorito: só liga.
    onChange(has(name)
      ? apps.map((a) => (a.exe.toLowerCase() === name.toLowerCase() ? { ...a, enabled: true } : a))
      : [...apps, { exe: name, enabled: true }]);
    setAdding(false);
  };
  const toggle = (exe: string, enabled: boolean) =>
    onChange(apps.map((a) => (a.exe === exe ? { ...a, enabled } : a)));

  async function browse() {
    const file = await open({
      title: "Escolha o executável do app",
      multiple: false,
      directory: false,
      filters: [{ name: "Programas", extensions: ["exe"] }],
    });
    if (typeof file === "string") add(file.split(/[\\/]/).pop() ?? "");
  }

  const available = (running ?? []).filter((e) => !has(e.exe));

  return (
    <div className="app-picker">
      <div className="app-picker-head">
        <div className="set-title">Apps favoritos</div>
        {!adding && <button className="btn small" onClick={() => setAdding(true)}>+ Adicionar app</button>}
      </div>

      {apps.length === 0 ? (
        <p className="set-hint">Nenhum app ainda. Adicione o Discord, o TeamSpeak ou outro app para gravar o som dele.</p>
      ) : (
        <ul className="fav-list">
          {apps.map((a) => (
            <li key={a.exe} className={`fav ${a.enabled ? "on" : ""}`}>
              <span className="app-chip-led" />
              <div className="fav-name">
                <span>{appLabel(a.exe)}</span>
                <small>{a.exe}</small>
              </div>
              <span className="fav-state">{a.enabled ? "Gravando" : "Desligado"}</span>
              <Rocker label={`Gravar o som de ${appLabel(a.exe)}`} on={a.enabled} onChange={(v) => toggle(a.exe, v)} />
              <button className="fav-remove" aria-label={`Remover ${appLabel(a.exe)} dos favoritos`}
                title="Remover dos favoritos" onClick={() => onChange(apps.filter((x) => x.exe !== a.exe))}>×</button>
            </li>
          ))}
        </ul>
      )}

      {adding && (
        <div className="app-add" role="group" aria-label="Adicionar app">
          <div className="app-picker-head">
            <div className="set-title">Adicionar app</div>
            <div className="app-add-actions">
              <button className="btn small" onClick={refresh}>Atualizar lista</button>
              <button className="btn small" onClick={() => setAdding(false)}>Cancelar</button>
            </div>
          </div>
          {running === null ? (
            <p className="set-hint">Procurando apps abertos...</p>
          ) : available.length === 0 ? (
            <p className="set-hint">Nenhum outro app aberto. Abra o app e clique em Atualizar lista, ou procure o executável.</p>
          ) : (
            <ul className="app-chips">
              {available.map((a) => (
                <li key={a.exe}>
                  <button className="app-chip add" onClick={() => add(a.exe)}
                    title={a.audio ? "Este app já tocou som" : "Ainda sem som: é gravado quando tocar"}>
                    <span className="plus">+</span><span>{appLabel(a.exe)}</span><small>{a.exe}</small>
                    {a.audio && <span className="app-sound" aria-label="com som">♪</span>}
                  </button>
                </li>
              ))}
            </ul>
          )}
          <div className="app-manual">
            <button className="btn" onClick={browse}>Procurar executável...</button>
            <span className="set-hint">Para apps que não estão na lista, como o TeamSpeak em C:\Program Files.</span>
          </div>
          <p className="set-hint">♪ indica apps que já tocaram som.</p>
        </div>
      )}

      <p className="set-hint">Só é gravado o app que estiver ligado e aberto quando a partida começar.</p>
    </div>
  );
}

/** Versão, créditos e licenças de terceiros (o FFmpeg vai junto com o app). */
function AboutPanel() {
  const [info, setInfo] = useState<{ version: string; ffmpeg: string } | null>(null);
  useEffect(() => {
    api.appInfo().then(setInfo, () => {});
  }, []);
  return (
    <Panel title="Sobre">
      <Row title="PentaCapture" hint="Gravador automático de highlights do League of Legends.">
        <span className="muted-inline">Versão {info?.version ?? "—"}</span>
      </Row>
      <Row title="FFmpeg"
        hint={<>Captura e grava os vídeos. Incluído sob a licença GPL v3. Versão {info?.ffmpeg ?? "—"}.</>}>
        <button className="btn" onClick={() => api.openLicenses()}>Ver licenças</button>
      </Row>
      <p className="set-hint about-legal">
        O PentaCapture não é endossado pela Riot Games. League of Legends e Riot Games são marcas registradas da Riot Games, Inc.
      </p>
    </Panel>
  );
}
