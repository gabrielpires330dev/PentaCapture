import { useEffect, useState } from "react";
import { api, on, type Activity, type Status } from "./api";
import Overview from "./pages/Overview";
import { Led } from "./components/controls";
import Library from "./pages/Library";
import SettingsPage from "./pages/Settings";
import History from "./pages/History";
import Welcome from "./components/Welcome";
import UpdateBanner from "./components/UpdateBanner";

type Page = "overview" | "history" | "library" | "settings";

const NAV: { id: Page; label: string; icon: string }[] = [
  { id: "overview", label: "Painel de gravação", icon: "M3 12l9-8 9 8M5 10v10h14V10" },
  { id: "history", label: "Histórico de partidas", icon: "M12 7v5l3 2M3 12a9 9 0 109-9 9 9 0 00-7 3.3M3 4v4h4" },
  { id: "library", label: "Meus highlights", icon: "M4 5h16v14H4zM10 9l5 3-5 3z" },
  {
    id: "settings",
    label: "Configurações",
    icon: "M12 15a3 3 0 100-6 3 3 0 000 6zM19.4 15a1.7 1.7 0 00.3 1.8l.1.1a2 2 0 11-2.8 2.8l-.1-.1a1.7 1.7 0 00-1.8-.3 1.7 1.7 0 00-1 1.5V21a2 2 0 11-4 0v-.1a1.7 1.7 0 00-1.1-1.5 1.7 1.7 0 00-1.8.3l-.1.1a2 2 0 11-2.8-2.8l.1-.1a1.7 1.7 0 00.3-1.8 1.7 1.7 0 00-1.5-1H3a2 2 0 110-4h.1a1.7 1.7 0 001.5-1.1 1.7 1.7 0 00-.3-1.8l-.1-.1a2 2 0 112.8-2.8l.1.1a1.7 1.7 0 001.8.3H9a1.7 1.7 0 001-1.5V3a2 2 0 114 0v.1a1.7 1.7 0 001 1.5 1.7 1.7 0 001.8-.3l.1-.1a2 2 0 112.8 2.8l-.1.1a1.7 1.7 0 00-.3 1.8V9a1.7 1.7 0 001.5 1H21a2 2 0 110 4h-.1a1.7 1.7 0 00-1.5 1z",
  },
];

export function Icon({ d, size = 18 }: { d: string; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor"
      strokeWidth={1.7} strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <path d={d} />
    </svg>
  );
}

export default function App() {
  const [page, setPage] = useState<Page>("overview");
  const [status, setStatus] = useState<Status | null>(null);
  const [activity, setActivity] = useState<(Activity & { at: number })[]>(
    () => (window as { __devActivity?: (Activity & { at: number })[] }).__devActivity ?? [],
  );
  const [libraryVersion, setLibraryVersion] = useState(0);
  const [openGame, setOpenGame] = useState<string | null>(null);
  const [welcome, setWelcome] = useState(false);
  // Modo demonstração: o backend abre uma partida e toca um clipe sozinho.
  const [demoPlay, setDemoPlay] = useState<string | null>(null);
  // Remonta as telas depois da boas-vindas (para lerem as configurações novas).
  const [setupKey, setSetupKey] = useState(0);

  useEffect(() => {
    api.firstRun().then(setWelcome, () => {});
  }, []);

  useEffect(() => {
    api.status().then(setStatus);
    const subs = [
      on<Status>("status", setStatus),
      on<Activity>("activity", (a) =>
        setActivity((prev) => [{ ...a, at: Date.now() }, ...prev].slice(0, 40)),
      ),
      on<string>("library-changed", () => setLibraryVersion((v) => v + 1)),
      on<string>("demo-open-game", (id) => { setOpenGame(id); setPage("library"); }),
      on<string>("demo-play", (path) => setDemoPlay(path)),
    ];
    return () => subs.forEach((p) => p.then((un) => un()));
  }, []);

  const inGame = status?.connection === "in_game";

  return (
    <div className="shell">
      <aside className="sidebar">
        <div className="brand">
          <img className="brand-mark" src="/logo.png" alt="" />
          <span>PentaCapture</span>
        </div>
        <nav>
          {NAV.map((n) => (
            <button key={n.id} className={`nav-item ${page === n.id ? "active" : ""}`}
              onClick={() => setPage(n.id)}>
              <Icon d={n.icon} />
              {n.label}
            </button>
          ))}
        </nav>
        <UpdateBanner recording={!!status?.recording} />
        <div className={`monitor ${status?.recording ? "rec" : ""}`}>
          <Led on={!!status?.recording || inGame} tone={status?.recording ? "red" : "cyan"} pulse={status?.recording} />
          {status?.recording ? "Gravando partida" : inGame ? "Partida detectada" : "Monitorando"}
        </div>
      </aside>

      <main className="content" key={setupKey}>
        {page === "overview" && (
          <Overview status={status} activity={activity} />
        )}
        {page === "history" && (
          <History onOpenGame={(id) => { setOpenGame(id); setPage("library"); }} />
        )}
        {page === "library" && (
          <Library libraryVersion={libraryVersion} openGameId={openGame} onOpened={() => setOpenGame(null)}
            playPath={demoPlay} onPlayed={() => setDemoPlay(null)} />
        )}
        {page === "settings" && <SettingsPage />}
      </main>
      {welcome && <Welcome onDone={() => { setWelcome(false); setSetupKey((k) => k + 1); }} />}
    </div>
  );
}
