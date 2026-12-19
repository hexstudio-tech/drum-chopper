// =====================================================================
//  Lettura dei file audio (wav, mp3, flac, aiff, ogg, m4a) con symphonia
// =====================================================================
use std::path::Path;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

pub struct Decoded {
    /// al massimo 2 canali (come prima: i primi due)
    pub chans: Vec<Vec<f32>>,
    pub sr: u32,
}

pub const EXTENSIONS: [&str; 7] = ["wav", "mp3", "flac", "aif", "aiff", "ogg", "m4a"];

pub fn is_supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn decode_file(path: &Path) -> Result<Decoded, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| format!("formato non riconosciuto ({e})"))?;
    let track = format.default_track(TrackType::Audio).ok_or("nessuna traccia audio")?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or("parametri del codec mancanti")?
        .clone();
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|e| format!("codec non supportato ({e})"))?;

    let mut sr = params.sample_rate.unwrap_or(0);
    let mut chans: Vec<Vec<f32>> = Vec::new();
    let mut tmp: Vec<f32> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(Error::ResetRequired) => break,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => {
                if chans.is_empty() {
                    return Err(e.to_string());
                }
                break;
            }
        };
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                let spec = buf.spec();
                let nch = spec.channels().count().max(1);
                if sr == 0 {
                    sr = spec.rate();
                }
                let keep = nch.min(2);
                if chans.is_empty() {
                    chans = vec![Vec::new(); keep];
                }
                let frames = buf.frames();
                tmp.clear();
                tmp.resize(frames * nch, 0.0);
                buf.copy_to_slice_interleaved(&mut tmp[..]);
                for (c, ch) in chans.iter_mut().enumerate().take(keep) {
                    ch.reserve(frames);
                    ch.extend(tmp.chunks_exact(nch).map(|fr| fr[c]));
                }
            }
            Err(Error::DecodeError(_)) | Err(Error::IoError(_)) => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    if chans.is_empty() || chans[0].is_empty() || sr == 0 {
        return Err("nessun campione audio nel file".into());
    }
    let n = chans.iter().map(|c| c.len()).min().unwrap_or(0);
    for c in &mut chans {
        c.truncate(n);
    }
    Ok(Decoded { chans, sr })
}
