// =====================================================================
//  Cose "di sistema": cartelle, salvataggio dei .wav, mostra nel file manager
// =====================================================================
use std::path::{Path, PathBuf};

fn music_dir() -> PathBuf {
    dirs::audio_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Music")))
        .unwrap_or_else(|| if cfg!(windows) { PathBuf::from("C:\\") } else { PathBuf::from("/") })
}

/// Cartella di export predefinita: Musica/Drum Chops
pub fn default_dir() -> String {
    music_dir().join("Drum Chops").to_string_lossy().into_owned()
}

/// cartella da cui far partire il selettore
pub fn start_dir(start: &str) -> PathBuf {
    let p = PathBuf::from(start.trim());
    if p.is_dir() {
        p
    } else {
        music_dir()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DirStatus {
    Exists,
    Missing, // verra' creata al primo export
    Invalid,
}

/// La cartella esiste? (per il LED accanto al campo PATH)
pub fn dir_status(dir: &str) -> DirStatus {
    let d = Path::new(dir.trim());
    if dir.trim().is_empty() || !d.is_absolute() {
        return DirStatus::Invalid;
    }
    match std::fs::metadata(d) {
        Ok(m) if m.is_dir() => DirStatus::Exists,
        Ok(_) => DirStatus::Invalid,
        Err(_) => DirStatus::Missing,
    }
}

/// Salva il .wav (non sovrascrive mai: aggiunge _2, _3, ...).
pub fn save_wav(dir: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
    let dir = Path::new(dir.trim());
    if dir.as_os_str().is_empty() || !dir.is_absolute() {
        let es = if cfg!(windows) { "C:\\Users\\Te\\Music\\Kicks" } else { "/home/te/Musica/Kicks" };
        return Err(format!("Percorso non valido: scrivi un percorso completo, es. {es}"));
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

/// Mostra il file nel file manager
pub fn reveal(path: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", path)).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let p = Path::new(path);
        // prima prova il file manager via D-Bus (seleziona il file), poi apre la cartella
        let uri = format!("file://{}", path);
        let ok = std::process::Command::new("dbus-send")
            .args([
                "--session",
                "--dest=org.freedesktop.FileManager1",
                "--type=method_call",
                "/org/freedesktop/FileManager1",
                "org.freedesktop.FileManager1.ShowItems",
                &format!("array:string:{uri}"),
                "string:",
            ])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            if let Some(dir) = p.parent() {
                let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
            }
        }
    }
}
