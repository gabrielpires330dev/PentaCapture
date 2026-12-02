<p align="center">
  <img src="ui/public/logo.png" width="96" alt="" />
</p>

<h1 align="center">PentaCapture</h1>

<p align="center">
  Gravador automático de highlights do League of Legends.<br />
  Fica na bandeja, detecta a partida e salva sozinho os seus kills, multikills e, se você quiser, a partida inteira.<br />
  Sem OBS, sem conta e sem nuvem: tudo fica no seu PC.
</p>

<p align="center">
  <a href="https://github.com/gabrielpires330dev/PentaCapture/releases/latest"><b>⬇ Baixar a versão mais recente</b></a>
</p>

<p align="center">
  <a href="https://github.com/gabrielpires330dev/PentaCapture/releases/download/v1.0.1/PentaCapture-demo.mp4">
    <img src="docs/pentacapture-demo.gif" width="860" alt="Demonstração: o PentaCapture detecta a partida, mostra cada kill até o Quadra Kill, salva o clipe e o abre em Meus highlights" />
  </a>
  <br />
  <sub>⬇ <a href="https://github.com/gabrielpires330dev/PentaCapture/releases/download/v1.0.1/PentaCapture-demo.mp4">Baixar o vídeo completo, com som (40 s, MP4)</a></sub>
</p>

---

## Instalação

1. Baixe o `PentaCapture_x.y.z_x64-setup.exe` na página de [releases](https://github.com/gabrielpires330dev/PentaCapture/releases/latest).
2. Rode o instalador. Ele não pede permissão de administrador e já inclui o FFmpeg.
   - O Windows pode mostrar o aviso "O Windows protegeu o computador", porque o instalador não tem assinatura de código paga.
     Clique em **Mais informações → Executar assim mesmo**.
3. Na primeira abertura, escolha a pasta dos vídeos, o que gravar e quanto tempo antes e depois de cada kill.

As **atualizações chegam pelo próprio app**: quando sai uma versão nova, aparece o aviso na barra lateral.
Basta clicar em **Atualizar agora**. Vídeos e configurações são mantidos.

**Requisitos:** Windows 10 versão 2004 ou mais novo, ou Windows 11.

## O que ele faz

### Gravação
- **Kill, Double, Triple, Quadra e Penta**, cada tipo pode ser ligado ou desligado.
- **Um vídeo por sequência**, com o tipo final: um penta não gera também double, triple e quadra.
- **Tempo antes e depois** de cada jogada ajustável (padrão: 15 s antes, 15 s depois).
- **Partida completa** opcional, do início ao fim.
- **Buffer na memória:** nada vai para o disco até acontecer um highlight.
- **Encoder de hardware** (NVENC na NVIDIA, AMF na AMD, ou x264 como alternativa), sem perda de FPS no jogo.

### Áudio
- **Som do jogo** isolado (só o League of Legends, sem Discord ou música).
- **Microfone.**
- **Outros apps (opcional):** Discord, TeamSpeak, navegador etc., cada um com o seu liga/desliga.
- Cada vídeo tem **trilhas separadas**: a mistura geral e uma trilha para cada fonte.

### Organização
- **Uma pasta por partida:** `Campeão data hora/`, com a `Partida completa.mp4` e a pasta `Highlights/`.
- **Meus highlights:** partidas com miniatura, resultado e filtros por tipo de jogada.
- **Histórico de partidas** no estilo do cliente do LoL: clique numa partida gravada para abrir a gravação.
- **Limite de espaço** opcional: os vídeos mais antigos vão para a Lixeira.

### Robustez
- **Partida recuperada:** se o app fechar, travar ou o PC desligar no meio da partida, a gravação completa é salva na próxima abertura.
- **Captura retomada sozinha** se cair no meio da partida (troca de resolução, tela cheia ↔ janela etc.).
- **Disco quase cheio:** a partida completa é interrompida a tempo e o app avisa, sem gerar vídeos corrompidos.

### No dia a dia
- **Bandeja do Windows:** o ícone fica com a borda vermelha enquanto grava; dá para pausar e retomar por ali.
- **Iniciar com o Windows**, já minimizado na bandeja.
- **Uma instância só:** abrir de novo traz a janela existente.

## Como funciona por dentro

| Parte | Como |
|---|---|
| Detecção | Live Client Data API do LoL (`127.0.0.1:2999`) |
| Histórico e imagens | API do cliente do LoL (LCU) |
| Vídeo | Windows Graphics Capture + FFmpeg, em MPEG-TS num buffer circular na RAM |
| Áudio | WASAPI *process loopback* por app + microfone, enviados ao FFmpeg por *named pipes* |
| Clipes | Recortados por keyframe e convertidos para MP4 **sem recodificar** |
| App | Tauri 2 (Rust) + React/TypeScript |
| Atualizações | Plugin updater do Tauri, assinadas, via GitHub Releases |

## Estrutura do projeto

| Pasta | Conteúdo |
|---|---|
| `crates/penta-core` | Motor: detecção, captura, áudio, sessão, biblioteca e configurações |
| `crates/penta-cli` | CLI de teste e diagnóstico (`capture`, `history`, `apps`, `measure`) |
| `ui/` | App desktop (React/TypeScript) |
| `ui/src-tauri` | Backend do app, bandeja, instalador e licenças |
| `scripts/` | `copiar-ffmpeg.ps1` e `publicar-versao.ps1` |

## Desenvolvimento

Requisitos: [Rust](https://rustup.rs) com MSVC Build Tools, Node.js 20+ e FFmpeg 8+ (com o filtro `gfxcapture`), por exemplo `winget install Gyan.FFmpeg`.

```powershell
cargo test                        # testes do motor
.\scripts\copiar-ffmpeg.ps1       # copia o ffmpeg.exe para o instalador (uma vez)
cd ui; npm install
npx tauri dev                     # app em modo desenvolvimento
npx tauri build --no-bundle       # gera target\release\pentacapture.exe
```

### Publicar uma versão

```powershell
.\scripts\publicar-versao.ps1 1.2.0 "O que mudou nesta versão"
```

O script atualiza a versão, compila, assina e publica no GitHub Releases. Os apps instalados recebem o aviso de atualização.
Precisa da chave de assinatura em `%USERPROFILE%\.tauri\pentacapture.key`, que não fica no repositório.

## Licenças

O instalador inclui o [FFmpeg](https://ffmpeg.org) (compilação de [gyan.dev](https://www.gyan.dev/ffmpeg/builds/)),
distribuído sob a GPL v3. O PentaCapture o executa como programa separado. Veja
[`ui/src-tauri/licenses`](ui/src-tauri/licenses) ou **Configurações → Sobre → Ver licenças** no app.

O PentaCapture não é endossado pela Riot Games e não reflete as opiniões da Riot Games nem de ninguém oficialmente
envolvido na produção ou gerenciamento de League of Legends. League of Legends e Riot Games são marcas registradas da
Riot Games, Inc.
