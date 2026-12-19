// =====================================================================
//  Impostazioni salvate (percorso, nome, EQ, fade...) in un file JSON
//  nella cartella di configurazione dell'utente.
// =====================================================================
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::dsp::EqParams;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub fade_in: f64,
    pub fade_out: f64,
    pub vol_db: f64,
    pub sens: f64,
    pub pre_ms: f64,
    pub auto_end: bool,
    pub dir: String,
    pub name: String,
    #[serde(rename = "loop")]
    pub looping: bool,
    pub eq: EqParams,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            fade_in: 0.5,
            fade_out: 20.0,
            vol_db: 0.0,
            sens: 50.0,
            pre_ms: 3.0,
            auto_end: false,
            dir: String::new(),
            name: "KICK_DEEZ".into(),
            looping: false,
            eq: EqParams::default(),
        }
    }
}

fn path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("drum-chopper").join("settings.json"))
}

pub fn load() -> Settings {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(s: &Settings) {
    let Some(p) = path() else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(json) = serde_json::to_string_pretty(s) {
        // scrittura atomica: prima un file temporaneo, poi lo si rinomina
        let tmp = p.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}
