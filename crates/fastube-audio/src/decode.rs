// Track decode: one open audio file as a pull source of interleaved f32 samples.
//
// symphonia 0.6.1 API facts (verified against the vendored crate source 2026-12-13; the
// 0.5-era guides and earlier research notes are WRONG on these):
// - `Probe::probe(&hint, mss, FormatOptions, MetadataOptions) -> Box<dyn FormatReader + 's>`.
//   Probe/Hint live in `core::formats::probe`, NOT `core::probe`.
// - `next_packet() -> Result<Option<Packet>>`: end of media is `Ok(None)`.
// - `Track.codec_params: Option<CodecParameters>` and `CodecParameters` is an ENUM
//   (`CodecParameters::Audio(AudioCodecParameters)`); sample rate/channels are pub fields on
//   `AudioCodecParameters`. Track also carries `time_base: Option<TimeBase>`,
//   `num_frames`, `duration`.
// - `AudioBufferRef` is gone; `decode()` returns a `GenericAudioBufferRef` borrowing the
//   decoder - copy out with `samples_interleaved()` + `copy_to_slice_interleaved(&mut [f32])`.
// - Decode trait = `codecs::audio::AudioDecoder`; registry = `codecs::registry::CodecRegistry`
//   with `register_audio_decoder::<T>()` + `make_audio_decoder(&AudioCodecParameters, &opts)`.
// - Opus/webm has NO native decoder; the adapter exports `OpusDecoder` (a
//   RegisterableAudioDecoder) - register it directly, there is no helper fn.
// - `SeekTo::Timestamp { ts: Timestamp, track_id }` (Timestamp is a newtype around i64);
//   `SeekedTo.actual_ts` converts via `TimeBase::calc_time_saturating(..).as_secs_f64()`.
// - `TimeBase` fields are `numer`/`denom` (NonZero<u32>); `Timestamp::new(i64)`.
// - `symphonia::default::get_probe()` + `register_enabled_codecs(&mut registry)`.
// - m4a/AAC-LC needs the `aac` + `isomp4` features; mp3/flac: `mp3` explicit (flac is default).

use std::fs::File;
use std::path::Path;

use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{TimeBase, Timestamp};

/// An open, decodable track: pull-based interleaved f32 with seek.
pub struct TrackSource {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    /// Sample rate of the decoded stream (Hz).
    pub rate: u32,
    /// Channel count of the decoded stream.
    pub channels: usize,
    /// Container-reported duration in seconds (may overshoot the audible end; the smart
    /// switch anchor scan covers the overshoot). 0 when the container states none.
    pub duration_secs: f64,
    /// Seconds represented by the seek point; decode position after a seek is
    /// `base_secs + pos_frames / rate`.
    base_secs: f64,
    /// Frames decoded (per channel) since open or the last seek.
    pos_frames: u64,
    time_base: TimeBase,
}

fn codec_registry() -> CodecRegistry {
    let mut registry = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut registry);
    registry.register_audio_decoder::<symphonia_adapter_libopus::OpusDecoder>();
    registry
}

impl TrackSource {
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }

        let probed = symphonia::default::get_probe()
            .probe(
                &hint,
                mss,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|e| format!("probe {}: {e}", path.display()))?;

        let reader = probed;
        let track = reader
            .tracks()
            .iter()
            .find(|t| matches!(t.codec_params, Some(CodecParameters::Audio(_))))
            .ok_or_else(|| format!("no audio track in {}", path.display()))?
            .clone();

        let CodecParameters::Audio(params) = track
            .codec_params
            .as_ref()
            .expect("matched audio codec_params above")
        else {
            unreachable!("matched audio codec_params above")
        };

        let rate = params.sample_rate.unwrap_or(44_100);
        let channels = params.channels.clone().map(|c| c.count()).unwrap_or(2);
        let time_base = track.time_base.unwrap_or(
            TimeBase::try_from_recip(rate).expect("nonzero sample rate gives a valid time base"),
        );
        // Prefer the container's stated duration; fall back to the playable frame count.
        let duration_secs = match track.duration {
            Some(dur) => time_base
                .calc_duration(dur)
                .map(|t| t.as_secs_f64())
                .unwrap_or(0.),
            None => track.num_frames.unwrap_or(0) as f64 / rate as f64,
        };

        let decoder = codec_registry()
            .make_audio_decoder(params, &AudioDecoderOptions::default().gapless(true))
            .map_err(|e| format!("decoder for {}: {e}", path.display()))?;

        Ok(Self {
            reader,
            decoder,
            track_id: track.id,
            rate,
            channels,
            duration_secs,
            base_secs: 0.0,
            pos_frames: 0,
            time_base,
        })
    }

    /// Decodes the next packet of audio into `out` (interleaved f32, appended).
    /// Returns `false` at end of media. Packets on other tracks are skipped.
    pub fn next_interleaved(&mut self, out: &mut Vec<f32>) -> Result<bool, String> {
        loop {
            match self.reader.next_packet() {
                Ok(Some(packet)) => {
                    if packet.track_id != self.track_id {
                        continue; // attached pictures / other streams
                    }
                    match self.decoder.decode(&packet) {
                        Ok(buf) => {
                            let n = buf.samples_interleaved();
                            let start = out.len();
                            out.resize(start + n, 0.0);
                            buf.copy_to_slice_interleaved(&mut out[start..]);
                            self.pos_frames += (n / self.channels) as u64;
                            return Ok(true);
                        }
                        // Corrupt packet: skip it, keep playing.
                        Err(SymphoniaError::DecodeError(_)) => continue,
                        Err(e) => return Err(format!("decode: {e}")),
                    }
                }
                Ok(None) => return Ok(false),
                Err(SymphoniaError::IoError(e))
                    if e.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    return Ok(false);
                }
                Err(SymphoniaError::ResetRequired) => {
                    return Err("track list changed mid-file".into());
                }
                Err(e) => return Err(format!("packet: {e}")),
            }
        }
    }

    /// Decode position in seconds (samples-consumed based, the authoritative clock input).
    pub fn pos_seconds(&self) -> f64 {
        self.base_secs + self.pos_frames as f64 / self.rate as f64
    }

    /// Seeks to at-or-before `secs` (accurate mode), then decodes and discards up to the
    /// exact target. Returns the reached position in seconds.
    pub fn seek_exact(&mut self, secs: f64) -> Result<f64, String> {
        let secs_per_ts = self.time_base.numer.get() as f64 / self.time_base.denom.get() as f64;
        let ts = Timestamp::new((secs / secs_per_ts).max(0.) as i64);
        let seeked = self
            .reader
            .seek(
                SeekMode::Accurate,
                SeekTo::Timestamp {
                    ts,
                    track_id: self.track_id,
                },
            )
            .map_err(|e| format!("seek: {e}"))?;
        let reached = self
            .time_base
            .calc_time_saturating(seeked.actual_ts)
            .as_secs_f64();
        self.base_secs = reached;
        self.pos_frames = 0;

        // Decode and discard the tail between the packet boundary and the exact target.
        let to_skip = ((secs - reached).max(0.) * self.rate as f64).round() as u64;
        let mut scratch = Vec::new();
        while self.pos_frames < to_skip {
            scratch.clear();
            if !self.next_interleaved(&mut scratch)? {
                break;
            }
        }
        Ok(self.pos_seconds())
    }
}

/// Extracts the embedded cover art (covr atom) from an m4a/mp4 file: moov/udta/meta/ilst/
/// covr/data. Bounds-checked walk; returns the raw image bytes (jpeg or png).
pub fn extract_cover(path: &Path) -> Option<Vec<u8>> {
    let buf = std::fs::read(path).ok()?;
    find_covr(&buf)
}

fn box_range(buf: &[u8], start: usize) -> Option<(usize, usize, usize)> {
    // Returns (type_pos, content_start, content_end) for the box starting at `start`.
    if start + 8 > buf.len() {
        return None;
    }
    let size =
        u32::from_be_bytes([buf[start], buf[start + 1], buf[start + 2], buf[start + 3]]) as usize;
    let kind = &buf[start + 4..start + 8];
    if kind == b"meta" {
        // meta carries a 4-byte version/flags header before its children.
        let cs = start + 12;
        let end = if size == 0 {
            buf.len()
        } else {
            (start + size).min(buf.len())
        };
        return Some((start + 4, cs, end));
    }
    let (cs, end) = if size == 1 {
        if start + 16 > buf.len() {
            return None;
        }
        let large = u64::from_be_bytes([
            buf[start + 8],
            buf[start + 9],
            buf[start + 10],
            buf[start + 11],
            buf[start + 12],
            buf[start + 13],
            buf[start + 14],
            buf[start + 15],
        ]) as usize;
        (start + 16, large.min(buf.len()))
    } else if size == 0 {
        (start + 8, buf.len())
    } else {
        (start + 8, (start + size).min(buf.len()))
    };
    Some((start + 4, cs, end))
}

fn find_box<'a>(buf: &'a [u8], range: (usize, usize), kind: &[u8; 4]) -> Option<(usize, usize)> {
    let mut pos = range.0;
    while pos + 8 <= range.1 {
        let (type_pos, cs, end) = box_range(buf, pos)?;
        if &buf[type_pos..type_pos + 4] == kind {
            return Some((cs, end));
        }
        if end <= pos {
            break;
        }
        pos = end;
    }
    None
}

fn find_covr(buf: &[u8]) -> Option<Vec<u8>> {
    let (moov_cs, moov_end) = find_top_box(buf, b"moov")?;
    let (udta_cs, udta_end) = find_box(buf, (moov_cs, moov_end), b"udta")?;
    let (meta_cs, meta_end) = find_box(buf, (udta_cs, udta_end), b"meta")?;
    let (ilst_cs, ilst_end) = find_box(buf, (meta_cs, meta_end), b"ilst")?;
    let (covr_cs, covr_end) = find_box(buf, (ilst_cs, ilst_end), b"covr")?;
    let (data_cs, data_end) = find_box(buf, (covr_cs, covr_end), b"data")?;
    // data box: 4 bytes version/flags + 4 bytes reserved, then the payload.
    if data_cs + 8 > data_end {
        return None;
    }
    Some(buf[data_cs + 8..data_end].to_vec())
}

fn find_top_box(buf: &[u8], kind: &[u8; 4]) -> Option<(usize, usize)> {
    find_box(buf, (0, buf.len()), kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;

    /// Writes a 16-bit PCM stereo WAV at `rate` with `secs` of a 440 Hz sine.
    fn write_tone_wav(path: &Path, rate: u32, secs: f32) {
        let frames = (rate as f32 * secs) as u32;
        let data_len = frames * 2 * 2; // stereo, 16-bit
        let mut f = File::create(path).unwrap();
        let mut wav: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16_u32.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&2_u16.to_le_bytes()); // stereo
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 4).to_le_bytes()); // byte rate
        wav.extend_from_slice(&4_u16.to_le_bytes()); // block align
        wav.extend_from_slice(&16_u16.to_le_bytes()); // bits
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        for i in 0..frames {
            let s = (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin();
            let v = (s * 0.5 * i16::MAX as f32) as i16;
            wav.extend_from_slice(&v.to_le_bytes());
            wav.extend_from_slice(&v.to_le_bytes());
        }
        f.write_all(&wav).unwrap();
    }

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("fastube-audio-test-{}-{n}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
        fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn decodes_full_wav_and_counts_frames() {
        let dir = TempDir::new();
        let path = dir.path("tone-44100-2s.wav");
        write_tone_wav(&path, 44_100, 2.0);
        let mut src = TrackSource::open(&path).unwrap();
        assert_eq!(src.rate, 44_100);
        assert_eq!(src.channels, 2);
        assert!(
            (src.duration_secs - 2.0).abs() < 0.05,
            "dur={}",
            src.duration_secs
        );

        let mut all: Vec<f32> = Vec::new();
        while src.next_interleaved(&mut all).unwrap() {}
        let expected_frames = (44_100.0 * 2.0) as usize;
        assert_eq!(all.len() / 2, expected_frames, "decoded frames");
    }

    #[test]
    fn seek_lands_near_target() {
        let dir = TempDir::new();
        let path = dir.path("tone-48000-3s.wav");
        write_tone_wav(&path, 48_000, 3.0);
        let mut src = TrackSource::open(&path).unwrap();
        src.seek_exact(1.5).unwrap();
        assert!(src.pos_seconds() <= 1.5 + 0.05, "pos={}", src.pos_seconds());
        assert!(src.pos_seconds() >= 1.5 - 0.15, "pos={}", src.pos_seconds());

        // Rest of the file still decodes to roughly the remaining duration.
        let mut rest: Vec<f32> = Vec::new();
        while src.next_interleaved(&mut rest).unwrap() {}
        let remaining = (48_000.0 * (3.0 - 1.5)) as usize;
        let frames = rest.len() / 2;
        assert!(
            (frames as i64 - remaining as i64).abs() < 4_800,
            "frames={frames} expected~{remaining}"
        );
    }

    #[test]
    fn end_of_media_is_false_not_error() {
        let dir = TempDir::new();
        let path = dir.path("tone-44100-02s.wav");
        write_tone_wav(&path, 44_100, 0.2);
        let mut src = TrackSource::open(&path).unwrap();
        let mut out: Vec<f32> = Vec::new();
        while src.next_interleaved(&mut out).unwrap() {}
        // One past the end stays clean.
        assert!(!src.next_interleaved(&mut out).unwrap());
    }

    #[test]
    fn extract_cover_walks_mp4_boxes() {
        // Hand-build a minimal mp4: moov/udta/meta/ilst/covr/data with a fake 4-byte payload.
        fn box_of(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
            let mut b = (payload.len() as u32 + 8).to_be_bytes().to_vec();
            b.extend_from_slice(kind);
            b.extend_from_slice(payload);
            b
        }
        let payload = b"\xFF\xD8\xFF\xAA"; // jpeg-ish magic bytes
        let data = {
            let mut d = vec![0u8, 0, 0, 0]; // version/flags
            d.extend_from_slice(&[0, 0, 0, 13]); // reserved type id
            d.extend_from_slice(payload);
            box_of(b"data", &d)
        };
        let covr = box_of(b"covr", &data);
        let ilst = box_of(b"ilst", &covr);
        let mut meta = vec![0u8, 0, 0, 0]; // version/flags header
        meta.extend(ilst);
        let meta = box_of(b"meta", &meta);
        let udta = box_of(b"udta", &meta);
        let moov = box_of(b"moov", &udta);
        let mut file = box_of(b"ftyp", b"isom");
        file.extend(moov);
        assert_eq!(find_covr(&file).as_deref(), Some(&payload[..]));
    }
}
