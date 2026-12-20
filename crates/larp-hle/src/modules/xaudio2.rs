//! Console XAudio2 (`XAudio2Create`) on top of the host's engine.
//!
//! The host Windows XAudio2 plays PCM/ADPCM but refuses the console's
//! compressed source formats (`WAVE_FORMAT_XMA2` and `WAVE_FORMAT_OPUS`) and
//! does not know the console-only flags. This module creates the genuine host
//! engine, strips those flags, and swaps the method tables of the host engine
//! and decoded source voices for copies that delegate to the host while
//! decoding XMA2/Opus submitted buffers into PCM16 with the existing pure-Rust
//! XMA decoder and libopus wrapper. Plain PCM/ADPCM source voices stay host
//! voices and are never patched.
//!
//! This table is only consulted in the General Xbox Series profile; the
//! reference title keeps its existing host pass-through and AcpHal/APU path.
#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]
#![allow(clippy::too_many_arguments)]

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use larp_formats::xma;

use crate::{HleExport, HleModule, hle_export};

type Ptr = *mut c_void;
type HRESULT = i32;

macro_rules! once {
    ($level:ident, $($arg:tt)*) => {{
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::$level!($($arg)*));
    }};
}

const E_INVALIDARG: HRESULT = 0x8007_0057_u32 as i32;
const E_POINTER: HRESULT = 0x8000_4003_u32 as i32;
const PROC_NOT_FOUND: HRESULT = 0x8007_007F_u32 as i32;

const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
const WAVE_FORMAT_XMA: u16 = 0x165;
const WAVE_FORMAT_XMA2: u16 = 0x166;
const WAVE_FORMAT_OPUS: u16 = 0x704F;

/// `MFAudioFormat_Opus` / `KSDATAFORMAT_SUBTYPE_OPUS` (subformat GUID).
const OPUS_SUBFORMAT: [u8; 16] = [
    0x4F, 0x70, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
];

/// Console-only flags ignored by the host engine/voices.
const XBOX_FLAGS: u32 = 0x0400 | 0x0800 | 0x4000;
/// `XAUDIO2_VOICE_NOSAMPLESPLAYED`.
const NO_SAMPLES_PLAYED: u32 = 0x0100;

/// `WAVEFORMATEX` (packed).
#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
struct WaveFormat {
    tag: u16,
    channels: u16,
    rate: u32,
    bytes_per_second: u32,
    block_align: u16,
    bits: u16,
    extra: u16,
}

/// `XMA2WAVEFORMATEX`: the format, then the XMA2 fields.
#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
struct Xma2Format {
    wfx: WaveFormat,
    streams: u16,
    channel_mask: u32,
    samples_encoded: u32,
    bytes_per_block: u32,
    play_begin: u32,
    play_length: u32,
    loop_begin: u32,
    loop_length: u32,
    loop_count: u8,
    encoder_version: u8,
    blocks: u16,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct WaveFormatExtensible {
    wfx: WaveFormat,
    valid_bits: u16,
    channel_mask: u32,
    sub_format: [u8; 16],
}

/// `XAUDIO2_BUFFER` (xaudio2.h packs its structures to 1 byte).
#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
struct Buffer {
    flags: u32,
    bytes: u32,
    data: *const u8,
    play_begin: u32,
    play_length: u32,
    loop_begin: u32,
    loop_length: u32,
    loop_count: u32,
    context: Ptr,
}

/// `XAUDIO2_VOICE_STATE` (packed).
#[repr(C, packed)]
struct VoiceState {
    context: Ptr,
    queued: u32,
    samples_played: u64,
}

// Method tables.
const ENGINE_METHODS: usize = 13;
const CREATE_SOURCE_VOICE: usize = 5;
const CREATE_SUBMIX_VOICE: usize = 6;
const CREATE_MASTERING_VOICE: usize = 7;
const SOURCE_METHODS: usize = 29;
const DESTROY_VOICE: usize = 18;
const SUBMIT_SOURCE_BUFFER: usize = 21;
const FLUSH_SOURCE_BUFFERS: usize = 22;
const GET_STATE: usize = 25;

fn table(object: Ptr) -> *const usize {
    // SAFETY: a live COM-style object: its first field is its table.
    unsafe { *object.cast::<*const usize>() }
}

/// Gives `object` a copy of its `methods`-long table with `ours` in place.
/// The copy has one more entry, the host's table, for [`original`]; copies
/// are made once per host table and kept.
fn patch(object: Ptr, methods: usize, ours: &[(usize, usize)]) {
    static COPIES: Mutex<Option<HashMap<(usize, usize), usize>>> = Mutex::new(None);
    let host = table(object);
    let mut copies = COPIES.lock().unwrap_or_else(|e| e.into_inner());
    let copy = *copies
        .get_or_insert_with(HashMap::new)
        .entry((host as usize, methods))
        .or_insert_with(|| {
            // SAFETY: the host's table has `methods` entries.
            let mut copy: Vec<usize> = (0..methods).map(|i| unsafe { *host.add(i) }).collect();
            for &(slot, f) in ours {
                copy[slot] = f;
            }
            copy.push(host as usize);
            Box::leak(copy.into_boxed_slice()).as_ptr() as usize
        });
    // SAFETY: the object's first field is its table pointer; it is the host's
    // object we just made and own until returning it to the title.
    unsafe { object.cast::<usize>().write(copy) }
}

/// The host's method `slot` of a patched `object` whose table has `methods`
/// entries.
unsafe fn original<F: Copy>(object: Ptr, methods: usize, slot: usize) -> F {
    // SAFETY: a table made by `patch`: entry `methods` is the host's table.
    unsafe {
        let host = *table(object).add(methods) as *const usize;
        std::mem::transmute_copy(&*host.add(slot))
    }
}

fn pcm_format(channels: u16, rate: u32) -> WaveFormat {
    let channels = channels.max(1);
    let rate = if rate == 0 { 48_000 } else { rate };
    WaveFormat {
        tag: WAVE_FORMAT_PCM,
        channels,
        rate,
        bytes_per_second: rate.saturating_mul(u32::from(channels)).saturating_mul(2),
        block_align: channels.saturating_mul(2),
        bits: 16,
        extra: 0,
    }
}

fn normalize_opus_rate(rate: u32) -> u32 {
    match rate {
        8_000 | 12_000 | 16_000 | 24_000 | 48_000 => rate,
        _ => 48_000,
    }
}

struct OpusFormatInfo {
    channels: u16,
    rate: u32,
    block_align: u16,
    pre_skip: usize,
}

fn opus_pre_skip(extra: &[u8], rate: u32) -> usize {
    if extra.len() >= 19 && &extra[..8] == b"OpusHead" {
        let samples = u16::from_le_bytes([extra[10], extra[11]]) as usize;
        samples.saturating_mul(rate as usize) / 48_000
    } else {
        0
    }
}

/// Parses a console Opus `WAVEFORMATEX` / `WAVEFORMATEXTENSIBLE`.
///
/// SAFETY: `format` points to a readable `WAVEFORMATEX` and `wfx.extra`
/// readable bytes after it.
unsafe fn opus_format(format: *const WaveFormat, wfx: &WaveFormat) -> Option<OpusFormatInfo> {
    let (channels, rate, block_align, extra_ptr, extra_len) = if wfx.tag == WAVE_FORMAT_OPUS {
        let extra = if wfx.extra > 0 {
            unsafe { format.cast::<u8>().add(size_of::<WaveFormat>()) }
        } else {
            std::ptr::null()
        };
        (wfx.channels, wfx.rate, wfx.block_align, extra, wfx.extra as usize)
    } else if wfx.tag == WAVE_FORMAT_EXTENSIBLE && wfx.extra >= 22 {
        // SAFETY: checked `cbSize >= 22` for WAVEFORMATEXTENSIBLE.
        let ext = unsafe { format.cast::<WaveFormatExtensible>().read_unaligned() };
        if ext.sub_format != OPUS_SUBFORMAT {
            return None;
        }
        let trailing = (wfx.extra as usize).saturating_sub(22);
        let extra = if trailing > 0 {
            unsafe { format.cast::<u8>().add(size_of::<WaveFormatExtensible>()) }
        } else {
            std::ptr::null()
        };
        (wfx.channels, wfx.rate, wfx.block_align, extra, trailing)
    } else {
        return None;
    };
    let rate = normalize_opus_rate(rate);
    let extra = if extra_len == 0 || extra_ptr.is_null() {
        &[][..]
    } else {
        // SAFETY: `cbSize` bytes follow the format header.
        unsafe { std::slice::from_raw_parts(extra_ptr, extra_len.min(4096)) }
    };
    Some(OpusFormatInfo {
        channels,
        rate,
        block_align,
        pre_skip: opus_pre_skip(extra, rate),
    })
}

fn read_frame_len(data: &[u8], pos: &mut usize) -> Option<usize> {
    let b0 = *data.get(*pos)? as usize;
    *pos += 1;
    if b0 < 252 {
        Some(b0)
    } else {
        let b1 = *data.get(*pos)? as usize;
        *pos += 1;
        Some(b0 + 4 * b1)
    }
}

fn valid_opus_packet(packet: &[u8]) -> bool {
    let Some(&toc) = packet.first() else {
        return false;
    };
    let code = toc & 3;
    match code {
        0 => packet.len() - 1 <= 1275,
        1 => {
            let payload = packet.len() - 1;
            payload % 2 == 0 && payload / 2 <= 1275
        }
        2 => {
            let mut pos = 1;
            let Some(len1) = read_frame_len(packet, &mut pos) else {
                return false;
            };
            let Some(len2) = read_frame_len(packet, &mut pos) else {
                return false;
            };
            len1 <= 1275
                && len2 <= 1275
                && pos.checked_add(len1).and_then(|n| n.checked_add(len2)) == Some(packet.len())
        }
        _ => packet.len() >= 2,
    }
}

fn try_length_prefixed(block: &[u8]) -> Option<(Vec<&[u8]>, bool)> {
    if block.len() < 3 {
        return None;
    }
    let mut packets = Vec::new();
    let mut pos = 0usize;
    let mut zero_padded = false;
    while pos < block.len() {
        if pos + 2 > block.len() {
            if !packets.is_empty() && block[pos..].iter().all(|&b| b == 0) {
                zero_padded = true;
                break;
            }
            return None;
        }
        let len = u16::from_le_bytes([block[pos], block[pos + 1]]) as usize;
        if len == 0 {
            if !packets.is_empty() && block[pos..].iter().all(|&b| b == 0) {
                zero_padded = true;
                break;
            }
            return None;
        }
        let start = pos + 2;
        let end = start.checked_add(len)?;
        if end > block.len() {
            return None;
        }
        let packet = &block[start..end];
        if !valid_opus_packet(packet) {
            return None;
        }
        packets.push(packet);
        pos = end;
    }
    if packets.is_empty() {
        None
    } else {
        Some((packets, zero_padded))
    }
}

/// Extracts RFC 6716 Opus packets from the AWC-style length-prefixed blocks
/// (`[u16 LE len][packet]...` zero padded) or a raw packet that console
/// titles submit to XAudio2.
fn extract_opus_packets(data: &[u8], block_align: u16) -> Vec<&[u8]> {
    if data.is_empty() {
        return Vec::new();
    }
    const AWC_BLOCK: usize = 2048;
    let block_size = if block_align >= 64 {
        block_align as usize
    } else {
        AWC_BLOCK
    };
    if block_size >= 64 && data.len() >= block_size && data.len() % block_size == 0 {
        let mut all = Vec::new();
        let mut ok = true;
        for chunk in data.chunks_exact(block_size) {
            if chunk.iter().all(|&b| b == 0) {
                continue;
            }
            match try_length_prefixed(chunk) {
                Some((packets, _)) => all.extend(packets),
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && !all.is_empty() {
            return all;
        }
    }
    if let Some((packets, zero_padded)) = try_length_prefixed(data) {
        if packets.len() >= 2 || zero_padded {
            return packets;
        }
        if valid_opus_packet(data) {
            return vec![data];
        }
        return packets;
    }
    if valid_opus_packet(data) {
        vec![data]
    } else {
        Vec::new()
    }
}

/// The channels of each stream of an XMA2 format.
fn streams(channels: u16, streams: u16) -> Option<Vec<usize>> {
    let (channels, streams) = (usize::from(channels), usize::from(streams));
    if channels == 0 || streams == 0 || channels > 2 * streams || channels < streams {
        return None;
    }
    if channels == streams {
        return Some(vec![1; streams]);
    }
    let last = channels
        .checked_sub(2 * (streams - 1))
        .filter(|c| (1..=2).contains(c))?;
    Some(
        (0..streams)
            .map(|s| if s + 1 == streams { last } else { 2 })
            .collect(),
    )
}

struct DecodedVoice {
    codec: Codec,
    /// Decoded PCM kept alive while the host voice may still read it.
    kept: VecDeque<Box<[i16]>>,
}

enum Codec {
    Xma {
        decoders: Vec<(xma::Decoder, usize)>,
        channels: usize,
    },
    Opus {
        decoder: Option<larp_opus::Decoder>,
        channels: u16,
        rate: u32,
        pre_skip: usize,
        pre_skip_left: usize,
        block_align: u16,
    },
    Silence {
        channels: u16,
    },
}

impl Codec {
    fn channels(&self) -> usize {
        match self {
            Self::Xma { channels, .. } => *channels,
            Self::Opus { channels, .. } | Self::Silence { channels, .. } => {
                usize::from(*channels)
            }
        }
    }
}

type Voices = HashMap<usize, Arc<Mutex<DecodedVoice>>>;

fn voices() -> std::sync::MutexGuard<'static, Voices> {
    static VOICES: LazyLock<Mutex<Voices>> = LazyLock::new(Default::default);
    VOICES.lock().unwrap_or_else(|e| e.into_inner())
}

fn voice(this: Ptr) -> Option<Arc<Mutex<DecodedVoice>>> {
    voices().get(&(this as usize)).cloned()
}

fn lock(v: &Mutex<DecodedVoice>) -> std::sync::MutexGuard<'_, DecodedVoice> {
    v.lock().unwrap_or_else(|e| e.into_inner())
}

fn decode_xma(decoders: &mut [(xma::Decoder, usize)], channels: usize, data: &[u8]) -> Vec<i16> {
    let mut outs = Vec::with_capacity(decoders.len());
    let mut bad = 0usize;
    for (s, (decoder, _)) in decoders.iter_mut().enumerate() {
        let mut out = Vec::new();
        if let Some(packet) = xma::packet(data, s) {
            let mut at =
                s * xma::PACKET_BYTES * 8 + 32 + packet.first_frame_bit as usize;
            while let Some(frame) = xma::read_frame(data, at) {
                bad += usize::from(decoder.decode(&frame.data, frame.bits, &mut out).is_err());
                match frame.next {
                    Some(next) if next > at => at = next,
                    _ => break,
                }
            }
        }
        outs.push(out);
    }
    if bad > 0 {
        once!(
            warn,
            bad,
            "XAudio2: XMA2 frames that did not decode (silence in their place)"
        );
    }
    let frames = outs
        .iter()
        .zip(decoders.iter())
        .map(|(o, (_, c))| o.len() / (*c).max(1))
        .min()
        .unwrap_or(0);
    let mut pcm = Vec::with_capacity(frames * channels);
    for f in 0..frames {
        for (out, (_, c)) in outs.iter().zip(decoders.iter()) {
            let c = (*c).max(1);
            pcm.extend_from_slice(&out[f * c..f * c + c]);
        }
    }
    pcm
}

fn decode_opus(
    decoder: &mut larp_opus::Decoder,
    channels: usize,
    rate: u32,
    pre_skip_left: &mut usize,
    block_align: u16,
    data: &[u8],
) -> Vec<i16> {
    let channels = channels.clamp(1, 2);
    let max_frames = ((5_760u64 * u64::from(rate)) / 48_000).max(120) as usize;
    let mut f32_pcm = vec![0.0f32; max_frames * channels];
    let mut out = Vec::new();
    let mut errors = 0usize;
    for packet in extract_opus_packets(data, block_align) {
        match decoder.decode(packet, max_frames, &mut f32_pcm) {
            Ok(frames) => {
                out.extend(
                    f32_pcm[..frames * channels]
                        .iter()
                        .map(|&sample| {
                            (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16
                        }),
                );
            }
            Err(_) => errors += 1,
        }
    }
    if errors > 0 {
        once!(
            warn,
            errors,
            "XAudio2: Opus packets that did not decode (silence in their place)"
        );
    }
    if *pre_skip_left > 0 && !out.is_empty() {
        let frames = out.len() / channels;
        let drop = frames.min(*pre_skip_left);
        out.drain(0..drop * channels);
        *pre_skip_left -= drop;
    }
    out
}

fn silence_pcm(frames: usize, channels: usize) -> Vec<i16> {
    vec![0i16; frames.saturating_mul(channels.max(1))]
}

fn silence_for_bytes(bytes: usize, channels: usize) -> Vec<i16> {
    let channels = channels.max(1);
    let frames = ((bytes.max(1).saturating_mul(4)) / channels)
        .clamp(128, 480_000);
    silence_pcm(frames, channels)
}

fn decode_voice(codec: &mut Codec, data: &[u8]) -> Vec<i16> {
    match codec {
        Codec::Xma {
            decoders,
            channels,
        } => {
            let pcm = decode_xma(decoders, *channels, data);
            if pcm.is_empty() {
                silence_pcm(xma::SUBFRAME_SAMPLES, *channels)
            } else {
                pcm
            }
        }
        Codec::Opus {
            decoder,
            channels,
            rate,
            pre_skip_left,
            block_align,
            pre_skip: _,
        } => match decoder {
            Some(decoder) => {
                let channels = usize::from((*channels).clamp(1, 2));
                let pcm = decode_opus(
                    decoder,
                    channels,
                    *rate,
                    pre_skip_left,
                    *block_align,
                    data,
                );
                if pcm.is_empty() {
                    silence_pcm(960, channels)
                } else {
                    pcm
                }
            }
            None => silence_for_bytes(data.len(), usize::from((*channels).clamp(1, 8))),
        },
        Codec::Silence { channels, .. } => {
            silence_for_bytes(data.len(), usize::from((*channels).clamp(1, 8)))
        }
    }
}

/// Fits the title's play and loop regions to the decoded PCM length.
fn fit(buffer: &Buffer, frames: u32) -> Buffer {
    let mut b = *buffer;
    if frames == 0 {
        b.play_begin = 0;
        b.play_length = 0;
        b.loop_begin = 0;
        b.loop_length = 0;
        b.loop_count = 0;
        return b;
    }
    if b.play_begin >= frames
        || b.play_begin.saturating_add(b.play_length) > frames
    {
        b.play_begin = 0;
        b.play_length = 0;
    }
    let play_end = if b.play_length == 0 {
        frames
    } else {
        b.play_begin + b.play_length
    };
    let loop_end = if b.loop_length == 0 {
        play_end
    } else {
        b.loop_begin.saturating_add(b.loop_length)
    };
    if b.loop_count != 0 && (b.loop_begin >= play_end || loop_end > play_end) {
        b.loop_begin = 0;
        b.loop_length = 0;
        b.loop_count = 0;
    }
    if b.loop_count == 0 {
        b.loop_begin = 0;
        b.loop_length = 0;
    }
    b
}

// The engine.

extern "system" fn create_source_voice(
    this: Ptr,
    voice_out: *mut Ptr,
    format: *const WaveFormat,
    flags: u32,
    max_ratio: f32,
    callback: Ptr,
    sends: Ptr,
    effects: Ptr,
) -> HRESULT {
    // SAFETY: the host's `CreateSourceVoice`.
    let create: extern "system" fn(
        Ptr,
        *mut Ptr,
        *const WaveFormat,
        u32,
        f32,
        Ptr,
        Ptr,
        Ptr,
    ) -> HRESULT = unsafe { original(this, ENGINE_METHODS, CREATE_SOURCE_VOICE) };
    let flags = flags & !XBOX_FLAGS;
    if format.is_null() || voice_out.is_null() {
        return create(
            this, voice_out, format, flags, max_ratio, callback, sends, effects,
        );
    }
    // SAFETY: the title's format, at least a `WAVEFORMATEX`.
    let wfx = unsafe { format.read_unaligned() };

    // 1. Opus source voice (unless multichannel; those play matching silence).
    if let Some(opus) = unsafe { opus_format(format, &wfx) } {
        let channels = opus.channels.clamp(1, 8);
        let pcm = pcm_format(channels, opus.rate);
        let hr = create(
            this,
            voice_out,
            &pcm,
            flags,
            max_ratio,
            callback,
            sends,
            effects,
        );
        if hr < 0 || voice_out.is_null() {
            return hr;
        }
        // SAFETY: made by the host.
        let made = unsafe { *voice_out };
        if made.is_null() {
            return hr;
        }
        let codec = if (1..=2).contains(&opus.channels) {
            match larp_opus::Decoder::new(opus.rate, usize::from(opus.channels)) {
                Ok(decoder) => Codec::Opus {
                    decoder: Some(decoder),
                    channels: opus.channels,
                    rate: opus.rate,
                    pre_skip: opus.pre_skip,
                    pre_skip_left: opus.pre_skip,
                    block_align: opus.block_align,
                },
                Err(_) => {
                    once!(
                        warn,
                        "XAudio2: Opus decoder unavailable; using a silent PCM16 voice"
                    );
                    Codec::Silence { channels }
                }
            }
        } else {
            once!(
                warn,
                channels,
                "XAudio2: multichannel Opus voice; using a silent PCM16 voice"
            );
            Codec::Silence { channels }
        };
        patch_source_voice(made);
        voices().insert(
            made as usize,
            Arc::new(Mutex::new(DecodedVoice {
                codec,
                kept: VecDeque::new(),
            })),
        );
        once!(
            info,
            channels,
            opus.rate,
            "XAudio2: Opus source voice, decoded here into a PCM16 voice"
        );
        return hr;
    }

    // 2. XMA2 source voice, decoded through the existing pure-Rust XMA decoder.
    if wfx.tag == WAVE_FORMAT_XMA2 && wfx.extra >= 34 {
        // SAFETY: `cbSize >= 34` makes the full `XMA2WAVEFORMATEX` readable.
        let xma2 = unsafe { format.cast::<Xma2Format>().read_unaligned() };
        let channels_u16 = xma2.wfx.channels;
        let rate = xma2.wfx.rate.max(1);
        let Some(stream_list) = streams(channels_u16, xma2.streams) else {
            let streams = xma2.streams;
            tracing::warn!(
                channels = channels_u16,
                streams,
                "XAudio2: an XMA2 format with channels and streams that do not fit"
            );
            return E_INVALIDARG;
        };
        let pcm = pcm_format(channels_u16, rate);
        let hr = create(
            this,
            voice_out,
            &pcm,
            flags,
            max_ratio,
            callback,
            sends,
            effects,
        );
        if hr < 0 || voice_out.is_null() {
            return hr;
        }
        // SAFETY: made by the host.
        let made = unsafe { *voice_out };
        if made.is_null() {
            return hr;
        }
        let channels = usize::from(channels_u16);
        let decoders = stream_list
            .iter()
            .map(|&c| (xma::Decoder::new(c, rate), c))
            .collect();
        patch_source_voice(made);
        voices().insert(
            made as usize,
            Arc::new(Mutex::new(DecodedVoice {
                codec: Codec::Xma {
                    decoders,
                    channels,
                },
                kept: VecDeque::new(),
            })),
        );
        once!(
            info,
            channels,
            rate,
            "XAudio2: an XMA2 source voice, decoded here into a PCM16 voice"
        );
        return hr;
    }

    // 3. Original XMA1 streams and any other compressed format the host
    // refuses: keep the title running with PCM16 silence of matching length.
    if wfx.tag == WAVE_FORMAT_XMA {
        let channels = wfx.channels.clamp(1, 8);
        let rate = if wfx.rate == 0 { 48_000 } else { wfx.rate };
        let pcm = pcm_format(channels, rate);
        let hr = create(
            this,
            voice_out,
            &pcm,
            flags,
            max_ratio,
            callback,
            sends,
            effects,
        );
        if hr < 0 || voice_out.is_null() {
            return hr;
        }
        // SAFETY: made by the host.
        let made = unsafe { *voice_out };
        if made.is_null() {
            return hr;
        }
        patch_source_voice(made);
        voices().insert(
            made as usize,
            Arc::new(Mutex::new(DecodedVoice {
                codec: Codec::Silence { channels },
                kept: VecDeque::new(),
            })),
        );
        once!(
            warn,
            channels,
            rate,
            "XAudio2: XMA1 voice; using a silent PCM16 voice"
        );
        return hr;
    }

    // Plain PCM/ADPCM/other host format: unchanged host voice.
    create(
        this, voice_out, format, flags, max_ratio, callback, sends, effects,
    )
}

extern "system" fn create_submix_voice(
    this: Ptr,
    voice_out: *mut Ptr,
    channels: u32,
    rate: u32,
    flags: u32,
    stage: u32,
    sends: Ptr,
    effects: Ptr,
) -> HRESULT {
    // SAFETY: the host's `CreateSubmixVoice`.
    let create: extern "system" fn(Ptr, *mut Ptr, u32, u32, u32, u32, Ptr, Ptr) -> HRESULT =
        unsafe { original(this, ENGINE_METHODS, CREATE_SUBMIX_VOICE) };
    create(
        this,
        voice_out,
        channels,
        rate,
        flags & !XBOX_FLAGS,
        stage,
        sends,
        effects,
    )
}

extern "system" fn create_mastering_voice(
    this: Ptr,
    voice_out: *mut Ptr,
    channels: u32,
    rate: u32,
    flags: u32,
    device: *const u16,
    effects: Ptr,
    category: u32,
) -> HRESULT {
    // SAFETY: the host's `CreateMasteringVoice`.
    let create: extern "system" fn(Ptr, *mut Ptr, u32, u32, u32, *const u16, Ptr, u32) -> HRESULT =
        unsafe { original(this, ENGINE_METHODS, CREATE_MASTERING_VOICE) };
    let flags = flags & !XBOX_FLAGS;
    let hr = create(
        this, voice_out, channels, rate, flags, device, effects, category,
    );
    if hr >= 0 {
        return hr;
    }
    // Console device ids or rates can be unknown to the host: retry with the
    // default endpoint, channel count and rate.
    once!(
        warn,
        "XAudio2: CreateMasteringVoice failed; retrying with default device settings"
    );
    create(
        this,
        voice_out,
        0,
        0,
        0,
        std::ptr::null(),
        effects,
        category,
    )
}

fn patch_source_voice(voice: Ptr) {
    patch(
        voice,
        SOURCE_METHODS,
        &[
            (DESTROY_VOICE, destroy_voice as *const () as usize),
            (
                SUBMIT_SOURCE_BUFFER,
                submit_source_buffer as *const () as usize,
            ),
            (
                FLUSH_SOURCE_BUFFERS,
                flush_source_buffers as *const () as usize,
            ),
        ],
    );
}

extern "system" fn submit_source_buffer(this: Ptr, buffer: *const Buffer, wma: Ptr) -> HRESULT {
    // SAFETY: the host's `SubmitSourceBuffer`.
    let submit: extern "system" fn(Ptr, *const Buffer, Ptr) -> HRESULT =
        unsafe { original(this, SOURCE_METHODS, SUBMIT_SOURCE_BUFFER) };
    let Some(voice) = voice(this) else {
        return submit(this, buffer, wma);
    };
    if buffer.is_null() {
        return E_POINTER;
    }
    // SAFETY: the title's buffer description.
    let asked = unsafe { buffer.read_unaligned() };
    let data: &[u8] = if asked.data.is_null() || asked.bytes == 0 {
        &[]
    } else {
        // SAFETY: the title's `bytes` of audio data.
        unsafe { std::slice::from_raw_parts(asked.data, asked.bytes as usize) }
    };
    let (pcm, channels) = {
        let mut v = lock(&voice);
        let channels = v.codec.channels().max(1);
        let pcm = decode_voice(&mut v.codec, data);
        let pcm = if pcm.is_empty() {
            silence_pcm(960, channels)
        } else {
            pcm
        };
        (pcm.into_boxed_slice(), channels)
    };
    let frames = (pcm.len() / channels.max(1)) as u32;
    let mut shown = fit(&asked, frames);
    shown.bytes = (pcm.len().saturating_mul(2)).min(u32::MAX as usize) as u32;
    shown.data = pcm.as_ptr().cast();
    // Not under our lock: the host may call the title's callback, which
    // submits another buffer.
    let hr = submit(this, &shown, std::ptr::null_mut());
    if hr < 0 {
        return hr;
    }
    lock(&voice).kept.push_back(pcm);
    // Keep only buffers that may still be queued or finishing.
    let get_state: extern "system" fn(Ptr, *mut VoiceState, u32) =
        unsafe { original(this, SOURCE_METHODS, GET_STATE) };
    let mut state = VoiceState {
        context: std::ptr::null_mut(),
        queued: u32::MAX,
        samples_played: 0,
    };
    get_state(this, &mut state, NO_SAMPLES_PLAYED);
    let queued = state.queued;
    let mut v = lock(&voice);
    while v.kept.len() > queued as usize + 1 {
        v.kept.pop_front();
    }
    hr
}

extern "system" fn flush_source_buffers(this: Ptr) -> HRESULT {
    // SAFETY: the host's `FlushSourceBuffers`.
    let flush: extern "system" fn(Ptr) -> HRESULT =
        unsafe { original(this, SOURCE_METHODS, FLUSH_SOURCE_BUFFERS) };
    let hr = flush(this);
    if let Some(voice) = voice(this) {
        let mut v = lock(&voice);
        match &mut v.codec {
            Codec::Xma { decoders, .. } => {
                for (decoder, _) in decoders {
                    decoder.reset();
                }
            }
            Codec::Opus {
                decoder: Some(decoder),
                pre_skip,
                pre_skip_left,
                ..
            } => {
                let _ = decoder.reset_state();
                *pre_skip_left = *pre_skip;
            }
            _ => {}
        }
    }
    hr
}

extern "system" fn destroy_voice(this: Ptr) {
    // SAFETY: the host's `DestroyVoice`; it returns once the engine no
    // longer reads the voice's buffers.
    let destroy: extern "system" fn(Ptr) = unsafe { original(this, SOURCE_METHODS, DESTROY_VOICE) };
    destroy(this);
    voices().remove(&(this as usize));
}

// Creation.

fn engine(out: *mut Ptr, hr: HRESULT) -> HRESULT {
    if hr >= 0 && !out.is_null() {
        // SAFETY: the title's out parameter, written by the host.
        let made = unsafe { *out };
        if !made.is_null() {
            patch(
                made,
                ENGINE_METHODS,
                &[
                    (
                        CREATE_SOURCE_VOICE,
                        create_source_voice as *const () as usize,
                    ),
                    (
                        CREATE_SUBMIX_VOICE,
                        create_submix_voice as *const () as usize,
                    ),
                    (
                        CREATE_MASTERING_VOICE,
                        create_mastering_voice as *const () as usize,
                    ),
                ],
            );
        }
    }
    hr
}

/// Keeps the process's multithreaded apartment for good, since the host
/// mastering voice opens the audio device through COM.
fn keep_com() {
    static KEPT: OnceLock<()> = OnceLock::new();
    KEPT.get_or_init(|| {
        let hr = crate::host::function("ole32.dll", "CoIncrementMTAUsage")
            .map_or(PROC_NOT_FOUND, |f| {
                // SAFETY: `CoIncrementMTAUsage(CO_MTA_USAGE_COOKIE*)`.
                let keep: extern "system" fn(*mut usize) -> HRESULT =
                    unsafe { std::mem::transmute(f) };
                keep(&mut 0)
            });
        if hr < 0 {
            tracing::warn!(
                hr = hr as u32,
                "XAudio2: the multithreaded apartment was not kept; a mastering voice may fail"
            );
        }
    });
}

fn host_create(out: *mut Ptr, flags: u32, processor: u32) -> HRESULT {
    keep_com();
    static CREATE: OnceLock<Option<usize>> = OnceLock::new();
    let Some(create) = *CREATE.get_or_init(|| {
        ["xaudio2_9.dll", "xaudio2_8.dll", "xaudio2_9redist.dll"]
            .into_iter()
            .find_map(|dll| crate::host::function(dll, "XAudio2Create"))
    }) else {
        once!(
            warn,
            "XAudio2: host XAudio2Create unavailable; returning PROC_NOT_FOUND"
        );
        return PROC_NOT_FOUND;
    };
    // SAFETY: the host's `XAudio2Create(IXAudio2**, UINT32, XAUDIO2_PROCESSOR)`.
    let create: extern "system" fn(*mut Ptr, u32, u32) -> HRESULT =
        unsafe { std::mem::transmute(create) };
    engine(out, create(out, flags & !XBOX_FLAGS, processor))
}

pub extern "system" fn XAudio2Create(out: *mut Ptr, flags: u32, processor: u32) -> HRESULT {
    host_create(out, flags, processor)
}

pub extern "system" fn XAudio2CreateWithVersionInfo(
    out: *mut Ptr,
    flags: u32,
    processor: u32,
    _ntddi: u32,
) -> HRESULT {
    host_create(out, flags, processor)
}

pub extern "system" fn XAudio2CreateWithSharedContexts(
    out: *mut Ptr,
    flags: u32,
    processor: u32,
    _contexts: Ptr,
) -> HRESULT {
    host_create(out, flags, processor)
}

fn build_module() -> HleModule {
    HleModule {
        name: "xaudio2",
        dlls: &[
            "xaudio2_9.dll",
            "xaudio2_8.dll",
            "xaudio2_7.dll",
            "xaudio2_9redist.dll",
        ],
        exports: vec![
            hle_export!(XAudio2Create),
            HleExport {
                name: "#1",
                address: XAudio2Create as *const () as usize,
            },
            hle_export!(XAudio2CreateWithVersionInfo),
            hle_export!(XAudio2CreateWithSharedContexts),
        ],
    }
}

pub(crate) fn module() -> &'static HleModule {
    static MODULE: OnceLock<HleModule> = OnceLock::new();
    MODULE.get_or_init(build_module)
}

pub fn serves(dll: &str) -> bool {
    module().serves(dll)
}

/// Looks up a general-profile XAudio2 export without registering it globally,
/// so the reference title keeps its existing host pass-through.
pub(crate) fn lookup(dll: &str, symbol: &str) -> Option<usize> {
    let module = module();
    if !module.serves(dll) {
        return None;
    }
    module
        .exports
        .iter()
        .find(|export| export.name == symbol)
        .map(|export| export.address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_match_the_headers() {
        assert_eq!(size_of::<WaveFormat>(), 18);
        assert_eq!(size_of::<Xma2Format>(), 18 + 34);
        assert_eq!(std::mem::offset_of!(Xma2Format, samples_encoded), 24);
        assert_eq!(std::mem::offset_of!(Xma2Format, blocks), 50);
        assert_eq!(size_of::<Buffer>(), 44);
        assert_eq!(std::mem::offset_of!(Buffer, play_begin), 16);
        assert_eq!(std::mem::offset_of!(Buffer, context), 36);
        assert_eq!(size_of::<VoiceState>(), 20);
        assert_eq!(std::mem::offset_of!(VoiceState, samples_played), 12);
        assert_eq!(size_of::<WaveFormatExtensible>(), 40);
    }

    #[test]
    fn streams_carry_one_or_two_channels() {
        assert_eq!(streams(1, 1), Some(vec![1]));
        assert_eq!(streams(2, 1), Some(vec![2]));
        assert_eq!(streams(6, 3), Some(vec![2, 2, 2]));
        assert_eq!(streams(5, 3), Some(vec![2, 2, 1]));
        assert_eq!(streams(2, 2), Some(vec![1, 1]));
        for (c, s) in [(3, 1), (0, 1), (1, 2), (2, 0)] {
            assert_eq!(streams(c, s), None, "{c} channels, {s} streams");
        }
    }

    fn buffer(play: (u32, u32), looped: (u32, u32, u32)) -> Buffer {
        Buffer {
            flags: 0x40,
            bytes: 0,
            data: std::ptr::null(),
            play_begin: play.0,
            play_length: play.1,
            loop_begin: looped.0,
            loop_length: looped.1,
            loop_count: looped.2,
            context: 0x1234 as Ptr,
        }
    }

    #[test]
    fn play_and_loop_regions_fit_the_decoded_samples() {
        let r = |b: Buffer| {
            (
                b.play_begin,
                b.play_length,
                b.loop_begin,
                b.loop_length,
                b.loop_count,
            )
        };
        let b = fit(&buffer((128, 512), (256, 128, 255)), 1024);
        assert_eq!(r(b), (128, 512, 256, 128, 255));
        assert_eq!((b.flags, b.context as usize), (0x40, 0x1234));
        assert_eq!(r(fit(&buffer((900, 512), (0, 0, 0)), 1024)), (0, 0, 0, 0, 0));
        assert_eq!(r(fit(&buffer((0, 0), (1000, 100, 2)), 1024)), (0, 0, 0, 0, 0));
        assert_eq!(r(fit(&buffer((0, 0), (10, 10, 0)), 1024)), (0, 0, 0, 0, 0));
        assert_eq!(r(fit(&buffer((0, 0), (512, 0, 1)), 1024)), (0, 0, 512, 0, 1));
    }

    #[test]
    fn opus_packets_are_extracted_from_awc_blocks_and_raw_buffers() {
        let p1 = [0xF8u8, 1, 2, 3];
        let p2 = [0xF8u8, 4, 5];
        let mut block = vec![0u8; 2048];
        let mut pos = 0;
        for pkt in [&p1[..], &p2[..]] {
            block[pos..pos + 2].copy_from_slice(&(pkt.len() as u16).to_le_bytes());
            block[pos + 2..pos + 2 + pkt.len()].copy_from_slice(pkt);
            pos += 2 + pkt.len();
        }
        let packets = extract_opus_packets(&block, 2048);
        assert_eq!(packets.len(), 2);
        assert_eq!(packets[0], &p1);
        assert_eq!(packets[1], &p2);

        let raw = extract_opus_packets(&p1, 2048);
        assert_eq!(raw.len(), 1);
        assert_eq!(raw[0], &p1);

        let mut two_blocks = block.clone();
        two_blocks.extend_from_slice(&block);
        assert_eq!(extract_opus_packets(&two_blocks, 2048).len(), 4);
    }

    #[test]
    fn host_engine_accepts_decoded_xma2_and_opus_voices() {
        let mut engine_out: Ptr = std::ptr::null_mut();
        let hr = XAudio2Create(&mut engine_out, 0x0400, 0);
        if hr < 0 || engine_out.is_null() {
            eprintln!("host XAudio2 unavailable ({hr:#x}); skipping");
            return;
        }
        let vt = table(engine_out);
        assert_eq!(
            unsafe { *vt.add(CREATE_SOURCE_VOICE) },
            create_source_voice as *const () as usize
        );
        let create: extern "system" fn(Ptr, *mut Ptr, *const WaveFormat, u32, f32, Ptr, Ptr, Ptr) -> HRESULT =
            unsafe { std::mem::transmute(*vt.add(CREATE_SOURCE_VOICE)) };
        let make_master: extern "system" fn(
            Ptr,
            *mut Ptr,
            u32,
            u32,
            u32,
            *const u16,
            Ptr,
            u32,
        ) -> HRESULT = unsafe { std::mem::transmute(*vt.add(CREATE_MASTERING_VOICE)) };
        let mut master: Ptr = std::ptr::null_mut();
        let master_hr = make_master(
            engine_out,
            &mut master,
            0,
            0,
            0,
            std::ptr::null(),
            std::ptr::null_mut(),
            0,
        );
        if master_hr < 0 || master.is_null() {
            eprintln!("host XAudio2 mastering voice unavailable ({master_hr:#x}); skipping");
            let release: extern "system" fn(Ptr) -> u32 =
                unsafe { std::mem::transmute(*vt.add(2)) };
            release(engine_out);
            return;
        }

        let xma = Xma2Format {
            wfx: WaveFormat {
                tag: WAVE_FORMAT_XMA2,
                channels: 2,
                rate: 48_000,
                bytes_per_second: 96_000,
                block_align: 2048,
                bits: 16,
                extra: 34,
            },
            streams: 1,
            channel_mask: 3,
            samples_encoded: 0,
            bytes_per_block: 2048,
            play_begin: 0,
            play_length: 0,
            loop_begin: 0,
            loop_length: 0,
            loop_count: 0,
            encoder_version: 0,
            blocks: 1,
        };
        let packet = [0u8; 2048];
        let mut voices_to_destroy = Vec::new();

        let mut voice_out: Ptr = std::ptr::null_mut();
        let hr = create(
            engine_out,
            &mut voice_out,
            (&raw const xma).cast(),
            0x0400,
            2.0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        assert_eq!(hr, 0, "XMA2 source voice");
        assert!(!voice_out.is_null());
        voices_to_destroy.push((voice_out, packet.as_ptr(), packet.len()));

        let opus = WaveFormatExtensible {
            wfx: WaveFormat {
                tag: WAVE_FORMAT_EXTENSIBLE,
                channels: 2,
                rate: 48_000,
                bytes_per_second: 96_000,
                block_align: 2048,
                bits: 16,
                extra: 22,
            },
            valid_bits: 16,
            channel_mask: 3,
            sub_format: OPUS_SUBFORMAT,
        };
        let opus_packet = [0xF8u8, 0xFF, 0xFE];
        let mut opus_out: Ptr = std::ptr::null_mut();
        let hr = create(
            engine_out,
            &mut opus_out,
            (&raw const opus).cast(),
            0x0400,
            2.0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        assert_eq!(hr, 0, "Opus source voice");
        assert!(!opus_out.is_null());
        voices_to_destroy.push((opus_out, opus_packet.as_ptr(), opus_packet.len()));

        for (voice, data, len) in voices_to_destroy {
            let vt = table(voice);
            assert_eq!(
                unsafe { *vt.add(SUBMIT_SOURCE_BUFFER) },
                submit_source_buffer as *const () as usize
            );
            let submit: extern "system" fn(Ptr, *const Buffer, Ptr) -> HRESULT =
                unsafe { std::mem::transmute(*vt.add(SUBMIT_SOURCE_BUFFER)) };
            let buffer = Buffer {
                flags: 0,
                bytes: len as u32,
                data,
                play_begin: 0,
                play_length: 0,
                loop_begin: 0,
                loop_length: 0,
                loop_count: 0,
                context: std::ptr::null_mut(),
            };
            assert_eq!(submit(voice, &buffer, std::ptr::null_mut()), 0);
            let destroy: extern "system" fn(Ptr) =
                unsafe { std::mem::transmute(*vt.add(DESTROY_VOICE)) };
            destroy(voice);
        }
        let destroy_master: extern "system" fn(Ptr) =
            unsafe { std::mem::transmute(*table(master).add(DESTROY_VOICE)) };
        destroy_master(master);
        let release: extern "system" fn(Ptr) -> u32 =
            unsafe { std::mem::transmute(*vt.add(2)) };
        release(engine_out);
    }
}
