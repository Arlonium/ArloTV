//! Sous Windows, une version est un exe : il prend la place de celui qui tourne.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Fichier de la release destiné à ce système.
pub const ASSET: &str = "ArloTV.exe";
const DETACHED_PROCESS: u32 = 0x8;

fn exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("Exe introuvable : {e}"))
}

pub fn apply(data: &[u8]) -> Result<(), String> {
    replace(&exe()?, data)
}

/// Windows refuse d'écrire sur un exe qui tourne, mais accepte de le renommer.
fn replace(exe: &Path, data: &[u8]) -> Result<(), String> {
    let (new, old) = (exe.with_extension("new"), exe.with_extension("old"));
    let refused = |e: std::io::Error| format!("Impossible d'écrire dans le dossier d'ArloTV : {e}");
    std::fs::write(&new, data).map_err(refused)?;
    let _ = std::fs::remove_file(&old);
    let swapped = std::fs::rename(exe, &old).and_then(|_| {
        std::fs::rename(&new, exe).inspect_err(|_| {
            let _ = std::fs::rename(&old, exe);
        })
    });
    swapped.map_err(|e| {
        let _ = std::fs::remove_file(&new);
        refused(e)
    })
}

pub fn restart() -> Result<(), String> {
    std::process::Command::new(exe()?)
        .creation_flags(DETACHED_PROCESS)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Relance ArloTV à la main : {e}"))
}

/// Efface la version précédente, une fois qu'elle a fini de se fermer.
pub fn clean() {
    let Ok(old) = exe().map(|e| e.with_extension("old")) else { return };
    for _ in 0..20 {
        if !old.exists() || std::fs::remove_file(&old).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remplacement() {
        let dir = std::env::temp_dir().join(format!("arlotv-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("ArloTV.exe");
        std::fs::write(&exe, b"ancien").unwrap();
        replace(&exe, b"nouveau").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"nouveau");
        assert_eq!(std::fs::read(dir.join("ArloTV.old")).unwrap(), b"ancien");
        assert!(!dir.join("ArloTV.new").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
