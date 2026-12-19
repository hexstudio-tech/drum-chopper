// =====================================================================
//  Drum Chopper - guscio desktop (Tauri / Rust)
//  Apre la finestra e si occupa delle cose "di sistema":
//  scegliere cartelle, aprire file audio, salvare i .wav sul disco.
//  Tutta l'interfaccia e l'audio stanno in ../renderer (HTML/JS).
// =====================================================================
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::WebviewWindow;

fn music_dir() -> PathBuf {
    dirs::audio_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Music")))
        .unwrap_or_else(|| PathBuf::from("C:\\"))
}

/// Cartella di export predefinita: Musica\Drum Chops
#[tauri::command]
fn default_dir() -> String {
    music_dir().join("Drum Chops").to_string_lossy().into_owned()
}

/// Selettore cartella nativo
#[tauri::command]
async fn pick_folder(window: WebviewWindow, start: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let start = PathBuf::from(start);
        let dir = if start.is_dir() { start } else { music_dir() };
        rfd::FileDialog::new()
            .set_title("Scegli la cartella di export")
            .set_directory(dir)
            .set_parent(&window)
            .pick_folder()
            .map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .ok()
    .flatten()
}

/// Apri file audio: risponde con byte grezzi = [lunghezza nome u32][nome utf-8][dati file]
/// (vuoto se annullato). I byte viaggiano senza conversioni, quindi anche file grandi sono veloci.
#[tauri::command]
async fn open_audio(window: WebviewWindow) -> Response {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_title("Apri file audio")
            .add_filter("Audio", &["wav", "mp3", "flac", "aif", "aiff", "ogg", "m4a"])
            .set_parent(&window)
            .pick_file()
    })
    .await
    .ok()
    .flatten();
    let Some(p) = picked else { return Response::new(Vec::new()) };
    let Ok(data) = std::fs::read(&p) else { return Response::new(Vec::new()) };
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut out = Vec::with_capacity(4 + name.len() + data.len());
    out.extend_from_slice(&(name.len() as u32).to_le_bytes());
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(&data);
    Response::new(out)
}

/// La cartella esiste? (per il LED accanto al campo PATH)
#[tauri::command]
fn dir_status(dir: String) -> &'static str {
    let d = Path::new(dir.trim());
    if dir.trim().is_empty() || !d.is_absolute() {
        return "invalid";
    }
    match std::fs::metadata(d) {
        Ok(m) if m.is_dir() => "exists",
        Ok(_) => "invalid",
        Err(_) => "missing", // verra' creata al primo export
    }
}

#[derive(Serialize)]
struct SaveResult {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Salva il .wav (non sovrascrive mai: aggiunge _2, _3, ...).
/// Cartella e nome arrivano negli header (codificati), i byte del wav nel corpo.
#[tauri::command]
fn save_wav(request: Request<'_>) -> SaveResult {
    let header = |k: &str| {
        request
            .headers()
            .get(k)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| urlencoding::decode(v).ok())
            .map(|v| v.into_owned())
            .unwrap_or_default()
    };
    let dir = header("x-dir");
    let name = header("x-name");
    let InvokeBody::Raw(bytes) = request.body() else {
        return SaveResult { ok: false, path: None, error: Some("dati audio mancanti".into()) };
    };
    match save(&dir, &name, bytes) {
        Ok(p) => SaveResult { ok: true, path: Some(p), error: None },
        Err(e) => SaveResult { ok: false, path: None, error: Some(e) },
    }
}

fn save(dir: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
    let dir = Path::new(dir.trim());
    if dir.as_os_str().is_empty() || !dir.is_absolute() {
        return Err("Percorso non valido: scrivi un percorso completo, es. C:\\Users\\Te\\Music\\Kicks".into());
    }
    let mut base: String = name
        .trim()
        .trim_end_matches(".wav")
        .trim_end_matches(".WAV")
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) || (c as u32) < 0x20 { '_' } else { c })
        .collect();
    base = base.trim().to_string();
    if base.is_empty() {
        base = "sample".into();
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("impossibile creare la cartella: {e}"))?;
    let mut file = dir.join(format!("{base}.wav"));
    let mut n = 2;
    while file.exists() {
        file = dir.join(format!("{base}_{n}.wav"));
        n += 1;
    }
    std::fs::write(&file, bytes).map_err(|e| format!("impossibile scrivere il file: {e}"))?;
    Ok(file.to_string_lossy().into_owned())
}

/// Mostra il file in Esplora risorse
#[tauri::command]
fn reveal(path: String) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", path))
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            default_dir,
            pick_folder,
            open_audio,
            dir_status,
            save_wav,
            reveal
        ])
        .run(tauri::generate_context!())
        .expect("errore all'avvio di Drum Chopper");
}
