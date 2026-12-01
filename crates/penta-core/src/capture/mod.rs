//! Captura contínua: FFmpeg (Windows Graphics Capture + encoder de hardware)
//! entrega MPEG-TS pelo stdout; mantemos os últimos N segundos em RAM.

pub mod audio;
pub mod ring;

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use ring::{RingBuffer, TS_PACKET};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoder {
    Nvenc,
    Amf,
    X264,
}

impl Encoder {
    pub fn name(self) -> &'static str {
        match self {
            Encoder::Nvenc => "h264_nvenc",
            Encoder::Amf => "h264_amf",
            Encoder::X264 => "libx264",
        }
    }

    const PRIORITY: [Encoder; 3] = [Encoder::Nvenc, Encoder::Amf, Encoder::X264];
}

#[derive(Debug, Clone)]
pub enum Source {
    /// Janela pelo nome do executável (ex.: `League of Legends.exe`).
    WindowExe(String),
    Monitor(u32),
}

#[derive(Debug, Clone)]
pub struct CaptureConfig {
    pub ffmpeg: PathBuf,
    pub source: Source,
    pub fps: u32,
    /// Bitrate de vídeo em Mbps.
    pub bitrate_mbps: u32,
    /// Altura de saída (None = nativa). Largura mantém proporção.
    pub height: Option<u32>,
    /// Segundos mantidos em memória.
    pub buffer_secs: u64,
    /// None = detectar automaticamente.
    pub encoder: Option<Encoder>,
    pub audio: AudioConfig,
    /// Se definido, todo o stream (MPEG-TS) também é gravado neste arquivo —
    /// usado para salvar a partida completa.
    pub full_recording: Option<PathBuf>,
    /// Deslocamento dos timestamps de saída. Ao reiniciar a captura no meio da
    /// partida, o novo FFmpeg continua a linha do tempo do arquivo da partida
    /// completa (que é anexado), em vez de voltar ao zero.
    pub ts_offset_secs: f64,
}

#[derive(Debug, Clone)]
pub struct AudioConfig {
    /// Grava o som do processo do jogo.
    pub game: bool,
    pub game_exe: String,
    pub game_volume: f32,
    /// Grava o microfone padrão do Windows.
    pub mic: bool,
    pub mic_volume: f32,
    /// Executáveis extras cujo som também é gravado (ex.: `Discord.exe`).
    /// Vazio = só o jogo (comportamento padrão).
    pub extra_apps: Vec<String>,
}

/// Ganho fixo aplicado na captura ao som dos apps (jogo e apps extras).
///
/// O loopback por processo do Windows entrega o som bem abaixo do que se
/// ouve: medido ≈ -35 dBFS de pico no Edge tocando alto e ≈ -39 dBFS no LoL.
/// ×25 = +28 dB (20·log10(25) ≈ 27,96), o que leva esses picos para perto de
/// -7 a -11 dBFS. Cada amostra é limitada a [-1, 1] depois do ganho
/// (`audio::apply_gain`), então um som mais alto não estoura o arquivo.
/// O volume escolhido pelo usuário continua sendo aplicado depois, no FFmpeg.
pub const APP_CAPTURE_GAIN: f32 = 25.0;

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            game: true,
            game_exe: "League of Legends.exe".into(),
            game_volume: 1.0,
            mic: true,
            mic_volume: 1.0,
            extra_apps: Vec::new(),
        }
    }
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            ffmpeg: find_ffmpeg(),
            source: Source::WindowExe("League of Legends.exe".into()),
            fps: 60,
            bitrate_mbps: 20,
            height: None,
            buffer_secs: 60,
            encoder: None,
            audio: AudioConfig::default(),
            full_recording: None,
            ts_offset_secs: 0.0,
        }
    }
}

#[derive(Debug)]
pub enum CaptureError {
    Spawn(String),
    NoEncoder,
    NotRunning(String),
    Save(String),
}

impl std::fmt::Display for CaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CaptureError::Spawn(e) => write!(f, "falha ao iniciar FFmpeg: {e}"),
            CaptureError::NoEncoder => write!(f, "nenhum encoder de vídeo disponível"),
            CaptureError::NotRunning(e) => write!(f, "captura parada: {e}"),
            CaptureError::Save(e) => write!(f, "falha ao salvar clipe: {e}"),
        }
    }
}

impl std::error::Error for CaptureError {}

/// FFmpeg usado pelo app: o que vem junto do programa (`ffmpeg.exe` ou
/// `ffmpegfmpeg.exe` ao lado do executável); senão, o do PATH.
pub fn find_ffmpeg() -> PathBuf {
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        for p in [dir.join("ffmpeg.exe"), dir.join("ffmpeg").join("ffmpeg.exe")] {
            if p.is_file() {
                return p;
            }
        }
    }
    PathBuf::from("ffmpeg")
}

fn command(ffmpeg: &Path) -> Command {
    let mut c = Command::new(ffmpeg);
    #[cfg(windows)]
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

/// O FFmpeg roda e tem o filtro de captura de janela (`gfxcapture`).
pub fn ffmpeg_ready(ffmpeg: &Path) -> Result<(), String> {
    let out = command(ffmpeg)
        .args(["-hide_banner", "-filters"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| "FFmpeg não encontrado. Reinstale o PentaCapture.".to_string())?;
    if String::from_utf8_lossy(&out.stdout).contains("gfxcapture") {
        Ok(())
    } else {
        Err("O FFmpeg encontrado é antigo (precisa da versão 8 ou mais nova).".into())
    }
}

/// Testa os encoders em ordem de preferência (hardware primeiro).
pub fn detect_encoder(ffmpeg: &Path) -> Option<Encoder> {
    Encoder::PRIORITY.into_iter().find(|enc| {
        command(ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg("color=black:s=640x360:r=30")
            .args(["-frames:v", "5", "-c:v", enc.name(), "-f", "null", "-"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    })
}

/// Pipes de áudio ativos passados ao FFmpeg.
#[derive(Debug, Default, Clone)]
pub struct AudioInputs {
    pub game: Option<String>,
    pub mic: Option<String>,
    /// Um pipe por app extra (Discord, TeamSpeak...).
    pub apps: Vec<String>,
}

impl AudioInputs {
    /// Fontes presentes, na ordem das trilhas individuais.
    fn groups(&self) -> Vec<&'static str> {
        let mut g = vec![];
        if self.game.is_some() {
            g.push("Jogo");
        }
        if !self.apps.is_empty() {
            g.push("Outros apps");
        }
        if self.mic.is_some() {
            g.push("Microfone");
        }
        g
    }

    /// Nomes das trilhas na ordem em que são gravadas: com mais de uma fonte,
    /// a primeira é a mistura de todas, seguida de uma trilha por fonte.
    pub fn titles(&self) -> Vec<&'static str> {
        let g = self.groups();
        if g.len() < 2 {
            return g;
        }
        let mix = match (self.game.is_some(), !self.apps.is_empty(), self.mic.is_some()) {
            (true, false, true) => "Jogo + Microfone",
            (true, true, false) => "Jogo + Outros apps",
            (false, true, true) => "Outros apps + Microfone",
            _ => "Tudo",
        };
        std::iter::once(mix).chain(g).collect()
    }
}

fn build_args(cfg: &CaptureConfig, enc: Encoder, audio: &AudioInputs) -> Vec<String> {
    let mut src = match &cfg.source {
        Source::WindowExe(exe) => format!(
            "gfxcapture=window_exe={}:capture_cursor=1",
            exe_pattern(exe)
        ),
        Source::Monitor(i) => format!("gfxcapture=monitor_idx={i}:capture_cursor=1"),
    };
    src.push_str(&format!(":max_framerate={}", cfg.fps));
    if let Some(h) = cfg.height {
        // força tamanho fixo; `resize_mode=scale_aspect` lida com mudanças de janela
        src.push_str(&format!(":height={h}:width=-2:resize_mode=scale_aspect"));
    } else {
        src.push_str(":resize_mode=scale_aspect");
    }
    // NVENC/AMF aceitam texturas D3D11 diretamente (sem cópia para a CPU).
    if enc == Encoder::X264 {
        src.push_str(",hwdownload,format=bgra,format=yuv420p");
    }
    src.push_str("[v]");

    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "warning"].map(String::from).to_vec();

    // Entradas de áudio (PCM bruto via named pipe)
    let mut idx = 0;
    let mut add_input = |a: &mut Vec<String>, pipe: &str| {
        a.extend(
            ["-thread_queue_size", "4096", "-f", audio::FFMPEG_FORMAT, "-ar", "48000", "-ac", "2", "-i", pipe]
                .map(String::from),
        );
        idx += 1;
        idx - 1
    };
    let game_i = audio.game.as_deref().map(|p| add_input(&mut a, p));
    let app_i: Vec<usize> = audio.apps.iter().map(|p| add_input(&mut a, p)).collect();
    let mic_i = audio.mic.as_deref().map(|p| add_input(&mut a, p));

    // Cada fonte vira um rótulo: [ga] jogo, [oa] outros apps (já misturados
    // entre si), [ma] microfone. Com 2+ fontes, a 1ª trilha é a mistura geral.
    let mut graph = src;
    let gv = cfg.audio.game_volume;
    let mv = cfg.audio.mic_volume;
    let mut sources: Vec<(String, &str)> = vec![]; // (filtro até antes do rótulo, rótulo)
    if let Some(g) = game_i {
        sources.push((format!("[{g}:a]volume={gv:.2}"), "ga"));
    }
    match app_i.len() {
        0 => {}
        1 => sources.push((format!("[{}:a]anull", app_i[0]), "oa")),
        n => {
            let ins: String = app_i.iter().map(|i| format!("[{i}:a]")).collect();
            sources.push((format!("{ins}amix=inputs={n}:normalize=0:duration=longest"), "oa"));
        }
    }
    if let Some(m) = mic_i {
        sources.push((format!("[{m}:a]volume={mv:.2}"), "ma"));
    }
    let mut tracks: Vec<String> = vec![];
    if sources.len() == 1 {
        let (f, l) = &sources[0];
        graph.push_str(&format!(";{f}[{l}]"));
        tracks.push(format!("[{l}]"));
    } else if sources.len() > 1 {
        let mut mix_in = String::new();
        for (f, l) in &sources {
            graph.push_str(&format!(";{f},asplit=2[{l}x][{l}]"));
            mix_in.push_str(&format!("[{l}x]"));
        }
        graph.push_str(&format!(
            ";{mix_in}amix=inputs={}:normalize=0:duration=longest[mix]",
            sources.len()
        ));
        tracks.push("[mix]".into());
        tracks.extend(sources.iter().map(|(_, l)| format!("[{l}]")));
    }
    let titles = audio.titles();

    a.extend(["-filter_complex".into(), graph, "-map".into(), "[v]".into()]);
    for label in &tracks {
        a.extend(["-map".into(), label.clone()]);
    }

    let b = cfg.bitrate_mbps;
    let gop = cfg.fps.to_string(); // keyframe a cada 1s
    a.extend(["-r".into(), cfg.fps.to_string(), "-c:v".into(), enc.name().into()]);
    let enc_opts: &[&str] = match enc {
        Encoder::Nvenc => &["-preset", "p4", "-tune", "hq", "-rc", "vbr", "-bf", "0"],
        Encoder::Amf => &["-quality", "balanced", "-rc", "vbr_peak", "-bf", "0"],
        Encoder::X264 => &["-preset", "veryfast", "-bf", "0"],
    };
    a.extend(enc_opts.iter().map(|s| s.to_string()));
    a.extend([
        "-b:v".into(),
        format!("{b}M"),
        "-maxrate".into(),
        format!("{}M", b * 3 / 2),
        "-bufsize".into(),
        format!("{}M", b * 2),
        "-g".into(),
        gop.clone(),
        "-keyint_min".into(),
        gop,
    ]);
    if !tracks.is_empty() {
        a.extend(["-c:a", "aac", "-b:a", "160k"].map(String::from));
        for (i, title) in titles.iter().enumerate() {
            a.extend([format!("-metadata:s:a:{i}"), format!("title={title}")]);
        }
    }
    if cfg.ts_offset_secs > 0.0 {
        a.extend(["-output_ts_offset".into(), format!("{:.3}", cfg.ts_offset_secs)]);
    }
    a.extend(["-f", "mpegts", "-pat_period", "1", "pipe:1"].map(String::from));
    a
}

/// Regex exata e sem diferenciar maiúsculas para o nome do executável.
/// Caracteres especiais da sintaxe de filtros do FFmpeg são removidos (o `.`
/// fica sem escape; com as âncoras isso não gera falsos positivos na prática).
fn exe_pattern(exe: &str) -> String {
    let body: String = exe
        .chars()
        .filter(|c| !":,;'[]\\=".contains(*c))
        .collect();
    format!("(?i)^{body}$")
}

struct Shared {
    ring: Mutex<RingBuffer>,
    /// Desligado → para de gravar a partida completa (ex.: disco quase cheio).
    full_on: AtomicBool,
    last_error: Mutex<Vec<String>>,
}

/// Gravador contínuo. Encerra o FFmpeg ao ser descartado.
pub struct Recorder {
    child: Child,
    shared: Arc<Shared>,
    reader: Option<JoinHandle<()>>,
    ffmpeg: PathBuf,
    pub encoder: Encoder,
    /// Fontes de áudio efetivamente gravadas.
    pub audio_tracks: AudioInputs,
    /// Avisos não fatais (ex.: microfone indisponível).
    pub warnings: Vec<String>,
    // Descartados depois do FFmpeg (campos caem após `Drop::drop`).
    _feeds: Vec<audio::AudioFeed>,
}

impl Recorder {
    pub fn start(cfg: &CaptureConfig) -> Result<Recorder, CaptureError> {
        let enc = match cfg.encoder {
            Some(e) => e,
            None => detect_encoder(&cfg.ffmpeg).ok_or(CaptureError::NoEncoder)?,
        };
        // Áudio: falhas não impedem a gravação de vídeo, viram avisos.
        let mut warnings = Vec::new();
        let mut feeds = Vec::new();
        let mut inputs = AudioInputs::default();
        if cfg.audio.game {
            match audio::find_process(&cfg.audio.game_exe) {
                Some(pid) => match audio::AudioFeed::start(
                    audio::AudioSource::Process(pid),
                    "game",
                    APP_CAPTURE_GAIN,
                ) {
                    Ok(f) => {
                        inputs.game = Some(f.pipe_name.clone());
                        feeds.push(f);
                    }
                    Err(e) => warnings.push(format!("áudio do jogo: {e}")),
                },
                None => warnings.push(format!("áudio do jogo: processo {} não encontrado", cfg.audio.game_exe)),
            }
        }
        if cfg.audio.mic {
            match audio::AudioFeed::start(audio::AudioSource::DefaultMic, "mic", 1.0) {
                Ok(f) => {
                    inputs.mic = Some(f.pipe_name.clone());
                    feeds.push(f);
                }
                Err(e) => warnings.push(format!("microfone: {e}")),
            }
        }

        // Apps extras: só os que estão abertos agora; os demais viram aviso.
        let mut n = 0;
        for exe in &cfg.audio.extra_apps {
            if exe.eq_ignore_ascii_case(&cfg.audio.game_exe) {
                continue;
            }
            let roots = audio::find_process_roots(exe);
            if roots.is_empty() {
                warnings.push(format!("{exe} não está aberto: som não gravado"));
                continue;
            }
            for pid in roots {
                match audio::AudioFeed::start(audio::AudioSource::Process(pid), &format!("app{n}"), APP_CAPTURE_GAIN) {
                    Ok(f) => {
                        inputs.apps.push(f.pipe_name.clone());
                        feeds.push(f);
                    }
                    Err(e) => warnings.push(format!("áudio de {exe}: {e}")),
                }
                n += 1;
            }
        }

        let mut child = command(&cfg.ffmpeg)
            .args(build_args(cfg, enc, &inputs))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| CaptureError::Spawn(e.to_string()))?;

        // margem de 2s para não cortar o início do pré-roll
        let shared = Arc::new(Shared {
            ring: Mutex::new(RingBuffer::new(Duration::from_secs(cfg.buffer_secs + 2))),
            last_error: Mutex::new(Vec::new()),
            full_on: AtomicBool::new(cfg.full_recording.is_some()),
        });

        let mut full = match &cfg.full_recording {
            Some(path) => {
                if let Some(d) = path.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                // Append: se a captura for reiniciada na mesma partida, o
                // arquivo continua (MPEG-TS aceita concatenação).
                match std::fs::OpenOptions::new().create(true).append(true).open(path) {
                    Ok(f) => Some(std::io::BufWriter::with_capacity(4 << 20, f)),
                    Err(e) => {
                        warnings.push(format!("partida completa: {e}"));
                        None
                    }
                }
            }
            None => None,
        };

        let stdout = child.stdout.take().unwrap();
        let s = shared.clone();
        let reader = std::thread::Builder::new()
            .name("capture-reader".into())
            .spawn(move || {
                use std::io::Write;
                let mut r = BufReader::with_capacity(TS_PACKET * 1024, stdout);
                let mut pkt = [0u8; TS_PACKET];
                while r.read_exact(&mut pkt).is_ok() {
                    if full.is_some() && !s.full_on.load(Ordering::Relaxed) {
                        if let Some(mut f) = full.take() {
                            let _ = f.flush();
                        }
                    }
                    if let Some(f) = full.as_mut() {
                        if f.write_all(&pkt).is_err() {
                            full = None; // disco cheio etc.: segue só com o buffer
                            s.full_on.store(false, Ordering::Relaxed);
                        }
                    }
                    s.ring.lock().unwrap().push(&pkt, Instant::now());
                }
                if let Some(mut f) = full {
                    let _ = f.flush();
                }
            })
            .map_err(|e| CaptureError::Spawn(e.to_string()))?;

        let stderr = child.stderr.take().unwrap();
        let s = shared.clone();
        std::thread::Builder::new()
            .name("capture-log".into())
            .spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    let mut l = s.last_error.lock().unwrap();
                    l.push(line);
                    if l.len() > 20 {
                        l.remove(0);
                    }
                }
            })
            .ok();

        Ok(Recorder {
            child,
            shared,
            reader: Some(reader),
            ffmpeg: cfg.ffmpeg.clone(),
            encoder: enc,
            audio_tracks: inputs,
            warnings,
            _feeds: feeds,
        })
    }

    /// Para de gravar a partida completa (o que já foi gravado fica no arquivo).
    pub fn stop_full_recording(&self) {
        self.shared.full_on.store(false, Ordering::Relaxed);
    }

    /// A partida completa ainda está sendo gravada.
    pub fn full_recording_active(&self) -> bool {
        self.shared.full_on.load(Ordering::Relaxed)
    }

    /// `Ok(())` enquanto o FFmpeg estiver rodando.
    pub fn check(&mut self) -> Result<(), CaptureError> {
        match self.child.try_wait() {
            Ok(None) => Ok(()),
            Ok(Some(st)) => Err(CaptureError::NotRunning(format!(
                "FFmpeg saiu ({st}): {}",
                self.shared.last_error.lock().unwrap().join(" | ")
            ))),
            Err(e) => Err(CaptureError::NotRunning(e.to_string())),
        }
    }

    pub fn buffered(&self) -> (Duration, usize) {
        let r = self.shared.ring.lock().unwrap();
        (r.span(), r.memory_bytes())
    }

    /// Altera quantos segundos o buffer retém (ex.: segurar o pré-roll durante
    /// uma sequência de kills).
    pub fn set_buffer_secs(&self, secs: u64) {
        self.shared.ring.lock().unwrap().set_keep(Duration::from_secs(secs + 2));
    }

    /// Salva em `out` (MP4) tudo a partir de `from`. Escrita atômica: o arquivo
    /// final só aparece quando estiver completo.
    pub fn save_since(&self, from: Instant, out: &Path) -> Result<PathBuf, CaptureError> {
        let data = self
            .shared
            .ring
            .lock()
            .unwrap()
            .extract_since(from)
            .ok_or_else(|| CaptureError::Save("buffer vazio".into()))?;
        save_ts_as_mp4(&self.ffmpeg, &data, out, &self.audio_tracks.titles())
    }

    /// Instante mais antigo disponível no buffer.
    pub fn buffer_start(&self) -> Option<Instant> {
        self.shared.ring.lock().unwrap().oldest()
    }

    /// Fim aproximado do que já está no buffer (último keyframe + 1 GOP).
    pub fn buffer_end(&self) -> Option<Instant> {
        self.shared.ring.lock().unwrap().newest().map(|t| t + Duration::from_secs(1))
    }

    /// Salva o intervalo [from, to) disponível no buffer.
    pub fn save_range(&self, from: Instant, to: Instant, out: &Path) -> Result<PathBuf, CaptureError> {
        let data = self
            .shared
            .ring
            .lock()
            .unwrap()
            .extract_range(from, Some(to))
            .ok_or_else(|| CaptureError::Save("buffer vazio".into()))?;
        save_ts_as_mp4(&self.ffmpeg, &data, out, &self.audio_tracks.titles())
    }

    pub fn save_last(&self, secs: u64, out: &Path) -> Result<PathBuf, CaptureError> {
        let from = Instant::now()
            .checked_sub(Duration::from_secs(secs))
            .unwrap_or_else(Instant::now);
        self.save_since(from, out)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(r) = self.reader.take() {
            let _ = r.join();
        }
    }
}

/// Remuxa (sem recodificar) bytes MPEG-TS para MP4.
/// Remuxa (sem recodificar) um arquivo MPEG-TS para MP4, com escrita atômica.
pub fn remux_file(
    ffmpeg: &Path,
    ts: &Path,
    out: &Path,
    track_titles: &[&str],
) -> Result<PathBuf, CaptureError> {
    let err = |e: std::io::Error| CaptureError::Save(e.to_string());
    let tmp = out.with_extension("mp4.part");
    let output = command(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "mpegts", "-i"])
        .arg(ts)
        .args(["-map", "0", "-c", "copy", "-movflags", "+faststart"])
        .args(track_titles.iter().enumerate().flat_map(|(i, t)| {
            [
                format!("-metadata:s:a:{i}"),
                format!("title={t}"),
                format!("-metadata:s:a:{i}"),
                format!("handler_name={t}"),
            ]
        }))
        .args(["-f", "mp4"])
        .arg(&tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(err)?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(CaptureError::Save(String::from_utf8_lossy(&output.stderr).into()));
    }
    std::fs::rename(&tmp, out).map_err(err)?;
    Ok(out.to_path_buf())
}

pub fn save_ts_as_mp4(
    ffmpeg: &Path,
    ts: &[u8],
    out: &Path,
    track_titles: &[&str],
) -> Result<PathBuf, CaptureError> {
    use std::io::Write;
    let err = |e: std::io::Error| CaptureError::Save(e.to_string());
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(err)?;
    }
    let tmp = out.with_extension("mp4.part");
    let mut child = command(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "mpegts", "-i", "pipe:0"])
        .args(["-map", "0", "-c", "copy", "-movflags", "+faststart"])
        .args(track_titles.iter().enumerate().flat_map(|(i, t)| {
            // MP4 guarda o nome da trilha em `handler_name`
            [
                format!("-metadata:s:a:{i}"),
                format!("title={t}"),
                format!("-metadata:s:a:{i}"),
                format!("handler_name={t}"),
            ]
        }))
        .args(["-f", "mp4"])
        .arg(&tmp)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(err)?;
    {
        let mut stdin = child.stdin.take().unwrap();
        if let Err(e) = stdin.write_all(ts) {
            drop(stdin);
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&tmp);
            return Err(err(e));
        }
    }
    let output = child.wait_with_output().map_err(err)?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(CaptureError::Save(String::from_utf8_lossy(&output.stderr).into()));
    }
    std::fs::rename(&tmp, out).map_err(err)?;
    Ok(out.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_pattern_is_anchored() {
        assert_eq!(exe_pattern("League of Legends.exe"), "(?i)^League of Legends.exe$");
    }

    #[test]
    fn args_use_hw_frames_for_nvenc() {
        let a = build_args(&CaptureConfig::default(), Encoder::Nvenc, &AudioInputs::default());
        let f = &a[a.iter().position(|x| x == "-filter_complex").unwrap() + 1];
        assert!(f.starts_with("gfxcapture=window_exe="));
        assert!(!f.contains("hwdownload"));
        assert!(a.contains(&"h264_nvenc".to_string()));
    }

    #[test]
    fn args_map_three_tracks_with_game_and_mic() {
        let inputs = AudioInputs { game: Some("pg".into()), mic: Some("pm".into()), apps: vec![] };
        let a = build_args(&CaptureConfig::default(), Encoder::Nvenc, &inputs);
        let maps: Vec<_> = a.windows(2).filter(|w| w[0] == "-map").map(|w| w[1].clone()).collect();
        assert_eq!(maps, ["[v]", "[mix]", "[ga]", "[ma]"]);
        let f = &a[a.iter().position(|x| x == "-filter_complex").unwrap() + 1];
        assert!(f.contains("[0:a]volume=1.00") && f.contains("[1:a]volume=1.00"));
    }

    #[test]
    fn args_with_extra_apps_add_track_and_mix() {
        let inputs = AudioInputs {
            game: Some("pg".into()),
            mic: Some("pm".into()),
            apps: vec!["p1".into(), "p2".into()],
        };
        let a = build_args(&CaptureConfig::default(), Encoder::Nvenc, &inputs);
        let maps: Vec<_> = a.windows(2).filter(|w| w[0] == "-map").map(|w| w[1].clone()).collect();
        assert_eq!(maps, ["[v]", "[mix]", "[ga]", "[oa]", "[ma]"]);
        assert_eq!(inputs.titles(), ["Tudo", "Jogo", "Outros apps", "Microfone"]);
        let f = &a[a.iter().position(|x| x == "-filter_complex").unwrap() + 1];
        assert!(f.contains("[1:a][2:a]amix=inputs=2"));
        assert!(f.contains("amix=inputs=3"));
    }

    #[test]
    fn titles_without_extra_apps_unchanged() {
        let i = AudioInputs { game: Some("g".into()), mic: Some("m".into()), apps: vec![] };
        assert_eq!(i.titles(), ["Jogo + Microfone", "Jogo", "Microfone"]);
        let i = AudioInputs { game: Some("g".into()), mic: None, apps: vec![] };
        assert_eq!(i.titles(), ["Jogo"]);
    }

    #[test]
    fn restart_continues_timeline() {
        let a = build_args(&CaptureConfig::default(), Encoder::Nvenc, &AudioInputs::default());
        assert!(!a.contains(&"-output_ts_offset".to_string()));
        let cfg = CaptureConfig { ts_offset_secs: 125.5, ..CaptureConfig::default() };
        let a = build_args(&cfg, Encoder::Nvenc, &AudioInputs::default());
        let i = a.iter().position(|x| x == "-output_ts_offset").unwrap();
        assert_eq!(a[i + 1], "125.500");
        assert!(i < a.iter().position(|x| x == "mpegts").unwrap());
    }
}
