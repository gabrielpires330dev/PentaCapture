import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface Status {
  connection: "waiting" | "in_game";
  recording: boolean;
  encoder: string;
  gameAudio: boolean;
  mic: boolean;
  player: string;
  champion: string;
  mode: string;
  warnings: string[];
  error: string | null;
}

export interface Highlight {
  path: string;
  gameId: string;
  fileName: string;
  kind: string;
  kindRank: number;
  kills: number;
  champion: string;
  gameMode: string;
  recordedAt: string;
  durationSecs: number;
  sizeBytes: number;
  modifiedMs: number;
}

export interface Game {
  id: string;
  folder: string;
  champion: string;
  gameMode: string;
  startedAt: string;
  result: "Win" | "Lose" | null;
  bestRank: number;
  totalBytes: number;
  latestMs: number;
  highlights: Highlight[];
  fullGame: Highlight | null;
}

export interface MatchEntry {
  gameId: number;
  creationMs: number;
  durationSecs: number;
  queueName: string;
  mapName: string;
  gameMode: string;
  championId: number;
  champLevel: number;
  win: boolean;
  remake: boolean;
  kills: number;
  deaths: number;
  assists: number;
  cs: number;
  gold: number;
  items: string[];
  spells: string[];
  championIcon: string;
  recordedGameId: string | null;
}

/** Imagem servida pelo cliente do LoL (via protocolo `lcu` do app). */
export const lcuImg = (path: string) => `http://lcu.localhost${path}`;

export interface LibraryStats {
  count: number;
  totalBytes: number;
}

export interface Activity {
  level: "phase" | "info" | "skip" | "kill" | "multikill" | "saved" | "warn" | "error";
  message: string;
}

export interface OtherApp {
  exe: string;
  enabled: boolean;
}

export interface Settings {
  autoRecord: boolean;
  events: { kill: boolean; double: boolean; triple: boolean; quadra: boolean; penta: boolean };
  preRoll: number;
  postRoll: number;
  resolution: number | null;
  fps: number;
  quality: "low" | "medium" | "high" | "ultra";
  gameAudio: boolean;
  gameVolume: number;
  mic: boolean;
  micVolume: number;
  otherAppsAudio: boolean;
  otherApps: OtherApp[];
  outputDir: string;
  storageLimitGb: number | null;
  recordFullGame: boolean;
}

export interface Estimate {
  bitrateMbps: number;
  bufferRamMb: number;
  mbPerMinute: number;
}

export const api = {
  settings: () => invoke<Settings>("get_settings"),
  defaultSettings: () => invoke<Settings>("default_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  estimate: (settings: Settings) => invoke<Estimate>("estimate", { settings }),
  audioApps: () => invoke<{ exe: string; audio: boolean }[]>("audio_apps"),
  firstRun: () => invoke<boolean>("first_run"),
  finishFirstRun: () => invoke<void>("finish_first_run"),
  appInfo: () => invoke<{ version: string; ffmpeg: string }>("app_info"),
  openLicenses: () => invoke<void>("open_licenses"),
  status: () => invoke<Status>("get_status"),
  outputDir: () => invoke<string>("get_output_dir"),
  highlights: () => invoke<Highlight[]>("list_highlights"),
  games: () => invoke<Game[]>("list_games"),
  matchHistory: () => invoke<MatchEntry[]>("match_history"),
  stats: () => invoke<LibraryStats>("library_stats"),
  thumbnail: (path: string) => invoke<string>("thumbnail", { path }),
  remove: (path: string) => invoke<void>("delete_highlight", { path }),
  showInFolder: (path?: string) => invoke<void>("show_in_folder", { path: path ?? null }),
};

export const fileUrl = (path: string) => convertFileSrc(path);

export function on<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => cb(e.payload));
}

export function formatBytes(n: number): string {
  if (n < 1024 ** 2) return `${(n / 1024).toFixed(0)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 ** 2).toFixed(0)} MB`;
  return `${(n / 1024 ** 3).toFixed(2)} GB`;
}

export function formatDuration(s: number): string {
  if (!s) return "—";
  const m = Math.floor(s / 60);
  return `${m}:${String(Math.round(s % 60)).padStart(2, "0")}`;
}

export function formatDate(h: Highlight): string {
  const d = h.recordedAt ? new Date(h.recordedAt) : new Date(h.modifiedMs);
  return d.toLocaleString("pt-BR", {
    day: "2-digit",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });
}

const MODES: Record<string, string> = {
  CLASSIC: "Summoner's Rift",
  ARAM: "ARAM",
  KIWI: "ARAM: Desordem",
  PRACTICETOOL: "Modo treino",
  CHERRY: "Arena",
  URF: "URF",
  ARURF: "ARURF",
  ONEFORALL: "Um por Todos",
  NEXUSBLITZ: "Nexus Blitz",
  STRAWBERRY: "Swarm",
};

export const modeLabel = (m: string) => MODES[m] ?? (m || "Partida");

export function formatGameDate(g: Game): string {
  const d = g.startedAt ? new Date(g.startedAt) : new Date(g.latestMs);
  return d.toLocaleString("pt-BR", {
    weekday: "short",
    day: "2-digit",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });
}
