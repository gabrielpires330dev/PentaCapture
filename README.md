# PentaCapture

Gravador automático de highlights do League of Legends. Fica em segundo plano,
detecta a partida e salva sozinho os seus kills e multikills — sem OBS, sem
conta e sem nuvem.

## Como funciona

- **Detecção:** Live Client Data API do LoL (`127.0.0.1:2999`).  Grava as kills
  do próprio jogador e a partida completa caso queira ; cada sequência gera um único vídeo com o tipo final
  (Kill, Double, Triple, Quadra ou Penta).
- **Captura:** Windows Graphics Capture + encoder de hardware (NVENC / AMF, com
  x264 como alternativa) via FFmpeg. Os últimos segundos ficam num buffer em
  RAM; nada é gravado em disco até um highlight acontecer.
- **Áudio:** som apenas do processo do jogo (WASAPI process loopback) e
  microfone, em trilhas separadas (Jogo + Microfone, Jogo, Microfone).
- **Clipes:** recortados por keyframe e remuxados para MP4 sem recodificar,
  com um `.json` de metadados ao lado.

## Estrutura

| Pasta | Conteúdo |
|---|---|
| `crates/penta-core` | Motor: detecção, captura, áudio, sessão, biblioteca, configurações |
| `crates/penta-cli` | CLI de teste (`penta-cli`, `penta-cli capture`) |
| `ui/` | App desktop (Tauri 2 + React/TypeScript) |
| `ui/src-tauri` | Backend do app |

## Requisitos

- Windows 10 2004+ / Windows 11
- [Rust](https://rustup.rs) com MSVC Build Tools
- Node.js 20+
- FFmpeg 8+ no `PATH` (com `gfxcapture`)

## Desenvolvimento

```powershell
cargo test                       # testes do motor
cd ui; npm install
npx tauri dev                    # app em modo desenvolvimento
npx tauri build --no-bundle      # gera target\release\pentacapture.exe
```

## Status

- [x] Detecção de kills e multikills
- [x] Captura com buffer em RAM
- [x] Áudio do jogo + microfone
- [x] Gravação automática
- [x] App: visão geral e biblioteca
- [x] Configurações
- [ ] Bandeja, iniciar com o Windows e notificações
- [ ] Robustez (disco cheio, troca de resolução, outros modos)
- [ ] Design final e instalador
