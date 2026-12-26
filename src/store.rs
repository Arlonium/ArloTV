//! Réglages et catalogues sur disque. Tout est compressé puis chiffré par Windows (DPAPI) :
//! seul ce compte Windows, sur ce PC, peut relire les identifiants.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub enum Source {
    Xtream { server: String, user: String, pass: String },
    M3u { url: String, epg: String },
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub source: Source,
    /// User-Agent demandé par certains fournisseurs ; vide = celui de l'app.
    pub user_agent: String,
    pub last_channel: String,
    pub favorites: BTreeSet<String>,
    /// Films et épisodes commencés : clé → (position, durée, date).
    pub resume: BTreeMap<String, (f64, f64, i64)>,
}

impl Default for Playlist {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            source: Source::M3u { url: String::new(), epg: String::new() },
            user_agent: String::new(),
            last_channel: String::new(),
            favorites: BTreeSet::new(),
            resume: BTreeMap::new(),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub playlists: Vec<Playlist>,
    pub active: usize,
    pub volume: f64,
    pub muted: bool,
    pub list_open: bool,
    /// Rogner l'image pour remplir le lecteur, sans bandes noires.
    pub fill: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { playlists: Vec::new(), active: 0, volume: 100.0, muted: false, list_open: true, fill: false }
    }
}

fn dir(var: &str) -> PathBuf {
    // ARLOTV_DATA : dossier de données séparé, pour les essais.
    let base = std::env::var_os("ARLOTV_DATA").or_else(|| std::env::var_os(var)).unwrap_or_default();
    let dir = PathBuf::from(base).join("ArloTV");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn cache_dir() -> PathBuf {
    dir("LOCALAPPDATA")
}

fn config_path() -> PathBuf {
    dir("APPDATA").join("reglages.dat")
}

fn catalog_path(id: &str) -> PathBuf {
    cache_dir().join(format!("catalogue-{id}.dat"))
}

fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(data.len()).ok()?, pbData: data.as_ptr() as *mut u8 };
        let mut out: CRYPT_INTEGER_BLOB = std::mem::zeroed();
        let (none, flags) = (std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN);
        let ok = if protect {
            CryptProtectData(&input, none, none as _, none as _, none as _, flags, &mut out)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), none as _, none as _, none as _, flags, &mut out)
        };
        if ok == 0 {
            return None;
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Some(bytes)
    }
}

fn save<T: Serialize>(path: PathBuf, value: &T) -> Result<(), String> {
    let json = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    let packed = zstd::encode_all(&json[..], 3).map_err(|e| e.to_string())?;
    let sealed = dpapi(&packed, true).ok_or("chiffrement refusé par Windows")?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, sealed).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| e.to_string())
}

fn load<T: DeserializeOwned>(path: PathBuf) -> Option<T> {
    let packed = dpapi(&std::fs::read(path).ok()?, false)?;
    serde_json::from_slice(&zstd::decode_all(&packed[..]).ok()?).ok()
}

pub fn save_config(config: &Config) -> Result<(), String> {
    save(config_path(), config)
}

pub fn load_config() -> Config {
    let path = config_path();
    load(path.clone()).unwrap_or_else(|| {
        // Fichier présent mais illisible : le mettre de côté plutôt que l'écraser.
        if path.exists() {
            let _ = std::fs::rename(&path, path.with_extension("illisible"));
        }
        Config::default()
    })
}

pub fn save_catalog<T: Serialize>(id: &str, catalog: &T) -> Result<(), String> {
    save(catalog_path(id), catalog)
}

pub fn load_catalog<T: DeserializeOwned>(id: &str) -> Option<T> {
    load(catalog_path(id))
}

pub fn catalog_age(id: &str) -> Option<std::time::Duration> {
    std::fs::metadata(catalog_path(id)).ok()?.modified().ok()?.elapsed().ok()
}

pub fn delete_catalog(id: &str) {
    let _ = std::fs::remove_file(catalog_path(id));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chiffrement_aller_retour() {
        let secret = b"motdepasse".repeat(200_000);
        let sealed = dpapi(&secret, true).unwrap();
        assert!(!sealed.windows(10).any(|w| w == b"motdepasse"));
        assert_eq!(dpapi(&sealed, false).unwrap(), secret);
        assert!(dpapi(b"n'importe quoi", false).is_none());
    }
}
