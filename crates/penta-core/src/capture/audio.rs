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

fn capture_loop(source: AudioSource, queue: Queue, stop: Arc<AtomicBool>) -> Result<(), String> {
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
        q.extend(bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])));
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
    pub fn start(source: AudioSource, tag: &str) -> Result<AudioFeed, String> {
        let pipe_name = format!(r"\\.\pipe\pentacapture_{}_{}", std::process::id(), tag);
        let pipe = create_pipe(&pipe_name)?;
        let stop = Arc::new(AtomicBool::new(false));
        let queue: Queue = Arc::new(Mutex::new(VecDeque::new()));
        let error = Arc::new(Mutex::new(None));

        let (q, s, err) = (queue.clone(), stop.clone(), error.clone());
        let cap = std::thread::Builder::new()
            .name(format!("audio-{tag}"))
            .spawn(move || {
                if let Err(e) = capture_loop(source, q, s) {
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

/// Encontra o PID de um processo pelo nome do executável (sem diferenciar
/// maiúsculas).
pub fn find_process(exe: &str) -> Option<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = None;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..len]);
            if name.eq_ignore_ascii_case(exe) {
                found = Some(e.th32ProcessID);
                break;
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
        found
    }
}
