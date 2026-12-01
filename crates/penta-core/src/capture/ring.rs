//! Ring buffer de vídeo já codificado (MPEG-TS), organizado por GOP.
//!
//! Cada GOP começa num pacote TS de vídeo com `random_access_indicator`
//! (keyframe). Assim qualquer recorte que comece num GOP é decodificável e
//! pode ser remuxado para MP4 sem recodificar.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const TS_PACKET: usize = 188;

#[derive(Debug)]
struct Gop {
    start: Instant,
    data: Vec<u8>,
}

#[derive(Debug)]
pub struct RingBuffer {
    keep: Duration,
    gops: VecDeque<Gop>,
    /// Último PAT/PMT vistos, reinseridos no início de cada clipe salvo.
    pat: Option<[u8; TS_PACKET]>,
    pmt: Option<[u8; TS_PACKET]>,
    pmt_pid: Option<u16>,
    video_pid: Option<u16>,
    bytes: usize,
}

fn pid(p: &[u8]) -> u16 {
    (((p[1] & 0x1F) as u16) << 8) | p[2] as u16
}

fn payload_start(p: &[u8]) -> bool {
    p[1] & 0x40 != 0
}

/// Offset do payload no pacote, se houver.
fn payload(p: &[u8]) -> Option<&[u8]> {
    let afc = (p[3] >> 4) & 0x3;
    match afc {
        1 => Some(&p[4..]),
        3 => {
            let off = 5 + p[4] as usize;
            (off < TS_PACKET).then(|| &p[off..])
        }
        _ => None,
    }
}

fn random_access(p: &[u8]) -> bool {
    let afc = (p[3] >> 4) & 0x3;
    (afc == 2 || afc == 3) && p[4] > 0 && (p[5] & 0x40) != 0
}

impl RingBuffer {
    pub fn new(keep: Duration) -> Self {
        Self {
            keep,
            gops: VecDeque::new(),
            pat: None,
            pmt: None,
            pmt_pid: None,
            video_pid: None,
            bytes: 0,
        }
    }

    pub fn set_keep(&mut self, keep: Duration) {
        self.keep = keep;
    }

    pub fn memory_bytes(&self) -> usize {
        self.bytes
    }

    /// Início do GOP mais antigo em memória.
    pub fn oldest(&self) -> Option<Instant> {
        self.gops.front().map(|g| g.start)
    }

    /// Início do GOP mais recente (≈ fim do que já foi gravado).
    pub fn newest(&self) -> Option<Instant> {
        self.gops.back().map(|g| g.start)
    }

    /// Duração aproximada coberta pelo buffer.
    pub fn span(&self) -> Duration {
        match (self.gops.front(), self.gops.back()) {
            (Some(a), Some(b)) => b.start.duration_since(a.start),
            _ => Duration::ZERO,
        }
    }

    /// Adiciona um pacote TS de 188 bytes recebido em `now`.
    pub fn push(&mut self, pkt: &[u8; TS_PACKET], now: Instant) {
        if pkt[0] != 0x47 {
            return;
        }
        let p = pid(pkt);

        if p == 0 {
            if payload_start(pkt) {
                self.parse_pat(pkt);
            }
            self.pat = Some(*pkt);
            return;
        }
        if Some(p) == self.pmt_pid {
            if payload_start(pkt) {
                self.parse_pmt(pkt);
            }
            self.pmt = Some(*pkt);
            return;
        }

        let is_video = Some(p) == self.video_pid;
        if is_video && random_access(pkt) {
            self.gops.push_back(Gop { start: now, data: Vec::with_capacity(512 * 1024) });
            self.trim(now);
        }
        if let Some(g) = self.gops.back_mut() {
            g.data.extend_from_slice(pkt);
            self.bytes += TS_PACKET;
        }
    }

    fn trim(&mut self, now: Instant) {
        while self.gops.len() > 1 {
            // Mantém o GOP mais antigo enquanto o seguinte ainda for necessário.
            let second = self.gops[1].start;
            if now.duration_since(second) >= self.keep {
                let g = self.gops.pop_front().unwrap();
                self.bytes -= g.data.len();
            } else {
                break;
            }
        }
    }

    fn parse_pat(&mut self, pkt: &[u8]) {
        let Some(pl) = payload(pkt) else { return };
        let ptr = *pl.first().unwrap_or(&0) as usize;
        // Pacote malformado não pode derrubar a captura.
        let Some(sec) = pl.get(1 + ptr..) else { return };
        if sec.len() < 12 || sec[0] != 0x00 {
            return;
        }
        // Primeiro programa (após cabeçalho de 8 bytes).
        let e = &sec[8..12];
        self.pmt_pid = Some((((e[2] & 0x1F) as u16) << 8) | e[3] as u16);
    }

    fn parse_pmt(&mut self, pkt: &[u8]) {
        let Some(pl) = payload(pkt) else { return };
        let ptr = *pl.first().unwrap_or(&0) as usize;
        // Pacote malformado não pode derrubar a captura.
        let Some(sec) = pl.get(1 + ptr..) else { return };
        if sec.len() < 12 || sec[0] != 0x02 {
            return;
        }
        let section_len = ((((sec[1] & 0x0F) as usize) << 8) | sec[2] as usize).min(sec.len() - 3);
        let info_len = (((sec[10] & 0x0F) as usize) << 8) | sec[11] as usize;
        let mut i = 12 + info_len;
        let end = (3 + section_len).saturating_sub(4).min(sec.len()); // sem CRC
        while i + 5 <= end {
            let stype = sec[i];
            let epid = (((sec[i + 1] & 0x1F) as u16) << 8) | sec[i + 2] as u16;
            let es_len = (((sec[i + 3] & 0x0F) as usize) << 8) | sec[i + 4] as usize;
            // 0x1B = H.264, 0x24 = HEVC
            if stype == 0x1B || stype == 0x24 {
                self.video_pid = Some(epid);
                return;
            }
            i += 5 + es_len;
        }
    }

    /// Bytes TS de todos os GOPs que começam em `from` ou antes do primeiro
    /// GOP posterior (garante que `from` esteja coberto).
    pub fn extract_since(&self, from: Instant) -> Option<Vec<u8>> {
        self.extract_range(from, None)
    }

    /// Como `extract_since`, mas para no último GOP que começa antes de `to`.
    pub fn extract_range(&self, from: Instant, to: Option<Instant>) -> Option<Vec<u8>> {
        let (pat, pmt) = (self.pat?, self.pmt?);
        let first = self
            .gops
            .iter()
            .rposition(|g| g.start <= from)
            .unwrap_or(0);
        let mut out = Vec::with_capacity(self.bytes + 2 * TS_PACKET);
        out.extend_from_slice(&pat);
        out.extend_from_slice(&pmt);
        for g in self.gops.iter().skip(first) {
            if to.is_some_and(|t| g.start >= t) {
                break;
            }
            out.extend_from_slice(&g.data);
        }
        (out.len() > 2 * TS_PACKET).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkt(pid: u16, pusi: bool, rai: bool, body: &[u8]) -> [u8; TS_PACKET] {
        let mut p = [0xFFu8; TS_PACKET];
        p[0] = 0x47;
        p[1] = ((pid >> 8) as u8 & 0x1F) | if pusi { 0x40 } else { 0 };
        p[2] = pid as u8;
        if rai {
            p[3] = 0x30; // AF + payload
            p[4] = 1;
            p[5] = 0x40;
            p[6..6 + body.len()].copy_from_slice(body);
        } else {
            p[3] = 0x10;
            p[4..4 + body.len()].copy_from_slice(body);
        }
        p
    }

    fn setup(rb: &mut RingBuffer, now: Instant) {
        // PAT: programa 1 -> PMT PID 0x1000
        let pat = [0x00, 0x00, 0xB0, 0x0D, 0, 1, 0xC1, 0, 0, 0x00, 0x01, 0xF0, 0x00, 0, 0, 0, 0];
        rb.push(&pkt(0, true, false, &pat), now);
        // PMT: H.264 no PID 0x100
        let pmt = [
            0x00, 0x02, 0xB0, 0x12, 0, 1, 0xC1, 0, 0, 0xE1, 0x00, 0xF0, 0x00, 0x1B, 0xE1, 0x00,
            0xF0, 0x00, 0, 0, 0, 0,
        ];
        rb.push(&pkt(0x1000, true, false, &pmt), now);
    }

    #[test]
    fn groups_by_keyframe_and_trims() {
        let t0 = Instant::now();
        let mut rb = RingBuffer::new(Duration::from_secs(5));
        setup(&mut rb, t0);
        assert_eq!(rb.video_pid, Some(0x100));
        for s in 0..20u64 {
            let t = t0 + Duration::from_secs(s);
            rb.push(&pkt(0x100, true, true, &[]), t);
            rb.push(&pkt(0x100, false, false, &[]), t);
        }
        // ~5s mantidos (+1 GOP de margem)
        assert!(rb.gops.len() <= 7, "gops = {}", rb.gops.len());
        assert!(rb.span() >= Duration::from_secs(5));
        let clip = rb.extract_since(t0 + Duration::from_secs(17)).unwrap();
        // PAT + PMT + 3 GOPs de 2 pacotes
        assert_eq!(clip.len(), (2 + 3 * 2) * TS_PACKET);
        // intervalo [15, 17) -> GOPs 15 e 16
        let clip = rb
            .extract_range(t0 + Duration::from_secs(15), Some(t0 + Duration::from_secs(17)))
            .unwrap();
        assert_eq!(clip.len(), (2 + 2 * 2) * TS_PACKET);
    }

    #[test]
    fn no_clip_without_headers() {
        let rb = RingBuffer::new(Duration::from_secs(5));
        assert!(rb.extract_since(Instant::now()).is_none());
    }
}
