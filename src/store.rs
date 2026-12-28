//! Réglages et catalogues sur disque. Tout est compressé puis chiffré avec l'aide du système
//! (`sys::protect`) : seul ce compte, sur cet ordinateur, peut relire les identifiants.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::sys;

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

fn dir(base: PathBuf) -> PathBuf {
    // ARLOTV_DATA : dossier de données séparé, pour les essais.
    let dir = std::env::var_os("ARLOTV_DATA").map_or(base, PathBuf::from).join("ArloTV");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn cache_dir() -> PathBuf {
    dir(sys::cache_base())
}

fn config_path() -> PathBuf {
    dir(sys::config_base()).join("reglages.dat")
}

fn catalog_path(id: &str) -> PathBuf {
    cache_dir().join(format!("catalogue-{id}.dat"))
}

fn save<T: Serialize>(path: PathBuf, value: &T) -> Result<(), String> {
    let json = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    let packed = zstd::encode_all(&json[..], 3).map_err(|e| e.to_string())?;
    let sealed = sys::protect(&packed).ok_or("chiffrement refusé par le système")?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, sealed).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| e.to_string())
}

fn load<T: DeserializeOwned>(path: PathBuf) -> Option<T> {
    let packed = sys::unprotect(&std::fs::read(path).ok()?)?;
    serde_json::from_slice(&zstd::decode_all(&packed[..]).ok()?).ok()
}

pub fn save_config(config: &Config) -> Result<(), String> {
    save(config_path(), config)
}

/// Vrai si des réglages existent mais que le système refuse la clé pour les lire.
pub fn is_locked() -> bool {
    config_path().exists() && !sys::can_unprotect()
}

pub fn load_config() -> Config {
    let path = config_path();
    load(path.clone()).unwrap_or_else(|| {
        // Fichier présent mais illisible : le mettre de côté plutôt que l'écraser. Si c'est la clé
        // qui manque, il est bon : on le laisse, et rien ne pourra l'écraser sans elle.
        if path.exists() && sys::can_unprotect() {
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
