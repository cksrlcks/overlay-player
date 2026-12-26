use std::path::Path;
use std::{fs, io};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// None when nothing usable is saved yet.
pub fn load<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    match fs::read(path) {
        Ok(json) => match serde_json::from_slice(&json) {
            Ok(value) => Ok(Some(value)),
            Err(_) => {
                // Keep the unreadable file so the next save does not overwrite it.
                fs::rename(path, path.with_extension("json.bad"))?;
                Ok(None)
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let write = || -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        // Write aside and swap, so a crash cannot leave half a file.
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
        fs::rename(tmp, path)
    };
    write().map_err(|e| format!("저장하지 못했습니다: {e}"))
}
