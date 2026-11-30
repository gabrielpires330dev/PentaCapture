//! Captura de áudio via WASAPI e entrega ao FFmpeg por named pipes.
//!
//! - Jogo: *process loopback* (Win10 2004+) — só o som do processo do LoL,
//!   sem Discord/Spotify.
//! - Microfone: dispositivo de captura padrão, modo compartilhado.
//!
//! Todo áudio é convertido para f32 48 kHz estéreo. O alimentador do pipe
//! escreve amostras num ritmo guiado pelo relógio (preenchendo silêncio quando
//! não há som), mantendo o áudio alinhado com o vídeo mesmo quando o jogo fica
//! em silêncio e o WASAPI não entrega pacotes.

use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::os::windows::io::FromRawHandle;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use wasapi::{
    initialize_mta, AudioClient, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat,
};

pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: u32 = 2;
/// Formato bruto entregue ao FFmpeg.
pub const FFMPEG_FORMAT: &str = "f32le";

/// Máximo acumulado na fila antes de descartar (deriva de relógio).
const MAX_QUEUE_SECS: f64 = 0.25;

#[derive(Debug, Clone)]
pub enum AudioSource {
    /// Loopback de um processo (inclui processos filhos).
    Process(u32),
    /// Microfone padrão do Windows.
    DefaultMic,
}

type Queue = Arc<Mutex<VecDeque<f32>>>;

/// Aplica um ganho linear e limita ao intervalo válido do f32 PCM ([-1, 1]),
/// evitando clipping digital (wrap) quando o sinal amplificado passa do máximo.
pub fn apply_gain(sample: f32, gain: f32) -> f32 {
    (sample * gain).clamp(-1.0, 1.0)
}

fn capture_loop(
    source: AudioSource,
    gain: f32,
    queue: Queue,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    let _ = initialize_mta();
    let fmt = WaveFormat::new(32, 32, SampleType::Float, SAMPLE_RATE as usize, CHANNELS as usize, None);
    let block = fmt.get_blockalign() as usize;

    let (mut client, direction) = match source {
        AudioSource::Process(pid) => (
            AudioClient::new_application_loopback_client(pid, true).map_err(|e| e.to_string())?,
            Direction::Capture,
        ),
        AudioSource::DefaultMic => {
            let dev = DeviceEnumerator::new()
                .and_then(|en| en.get_default_device(Direction::Capture))
                .map_err(|e| format!("microfone não encontrado: {e}"))?;
            (dev.get_iaudioclient().map_err(|e| e.to_string())?, Direction::Capture)
        }
    };
    let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 0 };
    client
        .initialize_client(&fmt, direction, mode, None)
        .map_err(|e| e.to_string())?;
    let event = client.set_get_eventhandle().map_err(|e| e.to_string())?;
    let cap = client.get_audiocaptureclient().map_err(|e| e.to_string())?;
    client.start_stream().map_err(|e| e.to_string())?;

    let max = (MAX_QUEUE_SECS * (SAMPLE_RATE * CHANNELS) as f64) as usize;
    let mut raw: VecDeque<u8> = VecDeque::new();
    while !stop.load(Ordering::Relaxed) {
        // Timeout é normal: o loopback não gera eventos quando há silêncio.
        if event.wait_for_event(200).is_err() {
            continue;
        }
        loop {
            match cap.get_next_packet_size() {
                Ok(Some(n)) if n > 0 => {}
                _ => break,
            }
            if cap.read_from_device_to_deque(&mut raw).is_err() {
                break;
            }
        }
        let usable = raw.len() / block * block;
        if usable == 0 {
            continue;
        }
        let bytes: Vec<u8> = raw.drain(..usable).collect();
        let mut q = queue.lock().unwrap();
        let samples = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if gain == 1.0 {
            q.extend(samples);
        } else {
            q.extend(samples.map(|v| apply_gain(v, gain)));
        }
        let excess = q.len().saturating_sub(max);
        q.drain(..excess - excess % CHANNELS as usize);
    }
    let _ = client.stop_stream();
    Ok(())
}

/// Cria um named pipe de saída. Precisa existir antes do FFmpeg abrir.
fn create_pipe(name: &str) -> Result<isize, String> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_OUTBOUND;
    use windows_sys::Win32::System::Pipes::{CreateNamedPipeW, PIPE_TYPE_BYTE, PIPE_WAIT};

    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let h = unsafe {
        CreateNamedPipeW(
            wide.as_ptr(),
            PIPE_ACCESS_OUTBOUND,
            PIPE_TYPE_BYTE | PIPE_WAIT,
            1,
            1 << 20,
            0,
            0,
            std::ptr::null(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return Err(format!("CreateNamedPipe falhou: {}", std::io::Error::last_os_error()));
    }
    Ok(h as isize)
}

/// Uma fonte de áudio ativa: thread de captura + thread que alimenta o pipe.
pub struct AudioFeed {
    pub pipe_name: String,
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
    pub error: Arc<Mutex<Option<String>>>,
}

impl AudioFeed {
    /// `gain` é um multiplicador linear aplicado já na captura (1.0 = original).
    pub fn start(source: AudioSource, tag: &str, gain: f32) -> Result<AudioFeed, String> {
        let pipe_name = format!(r"\\.\pipe\pentacapture_{}_{}", std::process::id(), tag);
        let pipe = create_pipe(&pipe_name)?;
        let stop = Arc::new(AtomicBool::new(false));
        let queue: Queue = Arc::new(Mutex::new(VecDeque::new()));
        let error = Arc::new(Mutex::new(None));

        let (q, s, err) = (queue.clone(), stop.clone(), error.clone());
        let cap = std::thread::Builder::new()
            .name(format!("audio-{tag}"))
            .spawn(move || {
                if let Err(e) = capture_loop(source, gain, q, s) {
                    *err.lock().unwrap() = Some(e);
                }
            })
            .map_err(|e| e.to_string())?;

        let s = stop.clone();
        let feed = std::thread::Builder::new()
            .name(format!("pipe-{tag}"))
            .spawn(move || feed_pipe(pipe, queue, s))
            .map_err(|e| e.to_string())?;

        Ok(AudioFeed { pipe_name, stop, threads: vec![cap, feed], error })
    }
}

impl Drop for AudioFeed {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Se o FFmpeg nunca abriu o pipe, a thread está presa em
        // ConnectNamedPipe: conectamos nós mesmos para liberá-la.
        let _ = std::fs::OpenOptions::new().read(true).open(&self.pipe_name);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

fn feed_pipe(pipe: isize, queue: Queue, stop: Arc<AtomicBool>) {
    use windows_sys::Win32::System::Pipes::ConnectNamedPipe;
    // Bloqueia até o FFmpeg abrir o pipe.
    let ok = unsafe { ConnectNamedPipe(pipe as _, std::ptr::null_mut()) };
    let already = std::io::Error::last_os_error().raw_os_error() == Some(535); // ERROR_PIPE_CONNECTED
    let mut file = unsafe { File::from_raw_handle(pipe as _) };
    if ok == 0 && !already {
        return;
    }
    queue.lock().unwrap().clear();

    let start = Instant::now();
    let mut written_frames: u64 = 0;
    let mut buf: Vec<u8> = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(10));
        let due = (start.elapsed().as_secs_f64() * SAMPLE_RATE as f64) as u64;
        let frames = due.saturating_sub(written_frames) as usize;
        if frames == 0 {
            continue;
        }
        let want = frames * CHANNELS as usize;
        buf.clear();
        {
            let mut q = queue.lock().unwrap();
            let take = want.min(q.len());
            for v in q.drain(..take) {
                buf.extend_from_slice(&v.to_le_bytes());
            }
        }
        // Silêncio onde faltou áudio
        buf.resize(want * 4, 0);
        if file.write_all(&buf).is_err() {
            return; // FFmpeg encerrou
        }
        written_frames += frames as u64;
    }
}

/// Diagnóstico: captura `secs` segundos de um processo e devolve (pico, RMS)
/// em dBFS, sem ganho.
pub fn measure(pid: u32, secs: f64) -> Result<(f64, f64), String> {
    let queue: Queue = Arc::new(Mutex::new(VecDeque::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let (q, s) = (queue.clone(), stop.clone());
    let t = std::thread::spawn(move || capture_loop(AudioSource::Process(pid), 1.0, q, s));
    let mut peak = 0f64;
    let (mut sum, mut n) = (0f64, 0u64);
    let end = Instant::now() + Duration::from_secs_f64(secs);
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
        for v in queue.lock().unwrap().drain(..) {
            let v = v as f64;
            peak = peak.max(v.abs());
            sum += v * v;
            n += 1;
        }
    }
    stop.store(true, Ordering::Relaxed);
    t.join().map_err(|_| "thread".to_string())??;
    let db = |x: f64| 20.0 * x.max(1e-9).log10();
    Ok((db(peak), db((sum / n.max(1) as f64).sqrt())))
}

/// Processo em execução: (pid, pid do pai, nome do executável).
struct ProcInfo {
    pid: u32,
    parent: u32,
    exe: String,
}

fn processes() -> Vec<ProcInfo> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            out.push(ProcInfo {
                pid: e.th32ProcessID,
                parent: e.th32ParentProcessID,
                exe: String::from_utf16_lossy(&e.szExeFile[..len]),
            });
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out
}

/// Encontra o PID de um processo pelo nome do executável (sem diferenciar
/// maiúsculas).
pub fn find_process(exe: &str) -> Option<u32> {
    processes().into_iter().find(|p| p.exe.eq_ignore_ascii_case(exe)).map(|p| p.pid)
}

/// PIDs "raiz" de um app: processos com esse executável cujo pai não é o mesmo
/// executável. Apps como o Discord rodam várias cópias (o som sai de um
/// processo filho); capturar a raiz com a árvore inclusa pega todas sem
/// duplicar o áudio.
pub fn find_process_roots(exe: &str) -> Vec<u32> {
    let procs = processes();
    let same: Vec<&ProcInfo> = procs.iter().filter(|p| p.exe.eq_ignore_ascii_case(exe)).collect();
    same.iter()
        .filter(|p| !same.iter().any(|q| q.pid == p.parent))
        .map(|p| p.pid)
        .collect()
}

/// App que o usuário pode escolher para gravar o som.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppEntry {
    pub exe: String,
    /// Tem sessão de áudio aberta no Windows (já tocou som).
    pub audio: bool,
}

/// PIDs com sessão de áudio aberta em qualquer saída de som ativa. Um app só
/// ganha sessão depois de tocar algum som.
fn audio_session_pids() -> std::collections::HashSet<u32> {
    let _ = initialize_mta();
    let mut pids = std::collections::HashSet::new();
    if let Ok(devices) = DeviceEnumerator::new().and_then(|en| en.get_device_collection(Direction::Render)) {
        let n = devices.get_nbr_devices().unwrap_or(0);
        for i in 0..n {
            let Ok(dev) = devices.get_device_at_index(i) else { continue };
            let Ok(sessions) = dev.get_iaudiosessionmanager().and_then(|m| m.get_audiosessionenumerator()) else {
                continue;
            };
            for sess in &sessions {
                if let Ok(pid) = sess.and_then(|c| c.get_process_id()) {
                    if pid != 0 {
                        pids.insert(pid);
                    }
                }
            }
        }
    }
    pids
}

/// PIDs donos de janelas principais visíveis (apps que o usuário "vê" abertos).
fn window_pids() -> std::collections::HashSet<u32> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowThreadProcessId,
        IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
    };
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        let set = &mut *(lp as *mut std::collections::HashSet<u32>);
        let tool = (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32) & WS_EX_TOOLWINDOW != 0;
        if IsWindowVisible(hwnd) != 0
            && GetWindowTextLengthW(hwnd) > 0
            && GetWindow(hwnd, GW_OWNER).is_null()
            && !tool
        {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            set.insert(pid);
        }
        1
    }
    let mut set = std::collections::HashSet::new();
    unsafe { EnumWindows(Some(cb), &mut set as *mut _ as LPARAM) };
    set
}

/// Executáveis do Windows que têm janela mas nunca fazem sentido gravar.
const IGNORED: &[&str] = &[
    "explorer.exe", "applicationframehost.exe", "textinputhost.exe", "systemsettings.exe",
    "shellexperiencehost.exe", "searchhost.exe", "startmenuexperiencehost.exe",
    "lockapp.exe", "taskmgr.exe", "pentacapture.exe", "league of legends.exe",
];

/// Apps que o usuário pode escolher: os com janela aberta e os com sessão de
/// áudio. Os com áudio vêm primeiro; dentro de cada grupo, por nome.
pub fn audio_apps() -> Vec<AppEntry> {
    let audio = audio_session_pids();
    let windows = window_pids();
    let procs = processes();
    let me = std::process::id();
    // Áudio de um processo filho (Chrome, Discord) conta para o executável.
    let mut out: Vec<AppEntry> = Vec::new();
    for p in &procs {
        let has_audio = audio.contains(&p.pid);
        if p.pid == me || !(has_audio || windows.contains(&p.pid)) {
            continue;
        }
        if IGNORED.iter().any(|i| i.eq_ignore_ascii_case(&p.exe)) {
            continue;
        }
        match out.iter_mut().find(|e| e.exe.eq_ignore_ascii_case(&p.exe)) {
            Some(e) => e.audio |= has_audio,
            None => out.push(AppEntry { exe: p.exe.clone(), audio: has_audio }),
        }
    }
    // Áudio de processos que não têm janela, mas cujo executável tem.
    for p in &procs {
        if audio.contains(&p.pid) {
            if let Some(e) = out.iter_mut().find(|e| e.exe.eq_ignore_ascii_case(&p.exe)) {
                e.audio = true;
            }
        }
    }
    out.sort_by(|a, b| b.audio.cmp(&a.audio).then(a.exe.to_lowercase().cmp(&b.exe.to_lowercase())));
    out
}

#[cfg(test)]
mod tests {
    use super::apply_gain;

    #[test]
    fn gain_amplifies_and_clamps() {
        assert!((apply_gain(0.5, 1.10) - 0.55).abs() < 1e-6);
        assert!((apply_gain(-0.5, 1.10) + 0.55).abs() < 1e-6);
        assert_eq!(apply_gain(0.95, 1.10), 1.0);
        assert_eq!(apply_gain(-0.99, 1.10), -1.0);
        assert_eq!(apply_gain(0.0, 1.10), 0.0);
    }
}
