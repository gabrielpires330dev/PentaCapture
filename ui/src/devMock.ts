// Dados falsos para abrir a interface no navegador (npm run dev) sem o Tauri.
// Só é carregado quando o app NÃO está rodando dentro do Tauri.
import { mockIPC } from "@tauri-apps/api/mocks";

const settings = {
  autoRecord: true,
  events: { kill: false, double: true, triple: true, quadra: true, penta: true },
  preRoll: 15, postRoll: 15, resolution: null, fps: 60, quality: "high",
  gameAudio: true, gameVolume: 100, mic: true, micVolume: 100, otherAppsAudio: true, otherApps: [{ exe: "Discord.exe", enabled: true }, { exe: "msedge.exe", enabled: false }],
  outputDir: "D:\\Gameplay\\PentaCapture", storageLimitGb: null, recordFullGame: false,
};

const clip = (i: number, kind: string, rank: number, game: string) => ({
  path: `C:\\fake\\${i}.mp4`, gameId: game, fileName: `${i}.mp4`, kind, kindRank: rank, kills: rank,
  champion: "Jinx", gameMode: "ARAM", recordedAt: new Date(Date.now() - i * 6e5).toISOString(),
  durationSecs: 32 + rank * 4, sizeBytes: 9e7, modifiedMs: Date.now() - i * 6e5,
});

const games = [
  { id: "g1", champion: "Jinx", gameMode: "ARAM", startedAt: new Date().toISOString(), result: "Win",
    bestRank: 5, totalBytes: 4.2e9, latestMs: Date.now(), fullGame: clip(9, "Partida completa", 0, "g1"),
    highlights: [clip(1, "Kill", 1, "g1"), clip(2, "Triple Kill", 3, "g1"), clip(3, "Penta Kill", 5, "g1")] },
  { id: "g2", champion: "Ezreal", gameMode: "CLASSIC", startedAt: new Date(Date.now() - 864e5).toISOString(),
    result: "Lose", bestRank: 2, totalBytes: 2.1e8, latestMs: Date.now() - 864e5, fullGame: null,
    highlights: [clip(4, "Double Kill", 2, "g2")] },
];

mockIPC((cmd, args) => {
  switch (cmd) {
    case "get_status":
      return { connection: "in_game", recording: true, encoder: "h264_nvenc", gameAudio: true, mic: true,
        player: "Folha Seca#paiN", champion: "Jinx", mode: "ARAM", warnings: [], error: null };
    case "get_settings": case "default_settings": return settings;
    case "save_settings": return (args as { settings: unknown }).settings;
    case "audio_apps": return [{ exe: "Discord.exe", audio: true }, { exe: "chrome.exe", audio: true }, { exe: "Spotify.exe", audio: false }];
    case "first_run": return new URLSearchParams(location.search).has("welcome");
    case "finish_first_run": return null;
    case "app_info": return { version: "1.0.0", ffmpeg: "9.0.2-full_build-www.gyan.dev" };
    case "open_licenses": return null;
    case "estimate": return { bitrateMbps: 20, bufferRamMb: 47, mbPerMinute: 154 };
    case "library_stats": return { count: 5, totalBytes: 4.4e9 };
    case "list_games": return games;
    case "list_highlights": return games.flatMap((g) => g.highlights);
    case "match_history":
      return [
        { gameId: 1, creationMs: Date.now() - 36e5, durationSecs: 1355, queueName: "ARAM: Desordem", mapName: "",
          gameMode: "KIWI", championId: 222, champLevel: 18, win: false, remake: false, kills: 12, deaths: 17,
          assists: 19, cs: 58, gold: 21310, items: ["", "", "", "", "", "", ""], spells: ["", ""],
          championIcon: "", recordedGameId: "g1" },
        { gameId: 2, creationMs: Date.now() - 864e5, durationSecs: 183, queueName: "Personalizada",
          mapName: "Summoner's Rift", gameMode: "PRACTICETOOL", championId: 18, champLevel: 18, win: true,
          remake: false, kills: 8, deaths: 0, assists: 0, cs: 37, gold: 54190, items: ["", "", "", "", "", "", ""],
          spells: ["", ""], championIcon: "", recordedGameId: null },
      ];
    case "thumbnail": throw "sem miniatura no modo navegador";
    default: return null;
  }
}, { shouldMockEvents: true });

// Feed de exemplo para a prévia no navegador (mais novo primeiro).
{
  const t = Date.now();
  const ev: [string, string][] = [
    ["phase", "Aguardando partida"],
    ["saved", "Partida completa salva (14 min)"],
    ["info", "Salvando a partida completa..."],
    ["phase", "Partida encerrada"],
    ["skip", "Kill não gravado (tipo desativado)"],
    ["kill", "[12:10] Kill em Kuchu"],
    ["saved", "Triple Kill salvo"],
    ["info", "Triple Kill — salvando em ~15s"],
    ["multikill", "[11:52] Triple Kill!"],
    ["multikill", "[11:51] Double Kill!"],
    ["kill", "[11:50] Kill em Poppy Bot"],
    ["warn", "Conexão com o jogo perdida"],
    ["info", "Gravação iniciada (NVENC)"],
    ["phase", "Partida detectada — Jinx (ARAM)"],
  ];
  (window as unknown as { __devActivity: unknown }).__devActivity = ev.map(([level, message], i) => ({ level, message, at: t - i * 40000 }));
}
