//! Mise à jour depuis les releases GitHub : comparer, télécharger, vérifier, remplacer l'app.

use std::io::BufRead;

use serde_json::Value;

use crate::{source, sys};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
use windows as platform;

use platform::ASSET;
pub use platform::{clean, restart};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Adresse fixée à la compilation ; `ARLOTV_UPDATE_API` ne sert qu'à construire un exe d'essai.
const API: &str = match option_env!("ARLOTV_UPDATE_API") {
    Some(url) => url,
    None => "https://api.github.com/repos/Arlonium/ArloTV/releases/latest",
};
const MAX_SIZE: u64 = 300 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    url: String,
    sha256: String,
    size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    /// À jour, refusée, ou pas de réponse.
    None,
    Available(Release),
    Downloading(Release, u8),
    /// L'app est remplacée : il reste à redémarrer.
    Ready(Release),
    Failed(Release, String),
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.trim().trim_start_matches('v').split('.').map(|p| p.parse().ok());
    let found = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(found)
}

/// Release plus récente que `current`, si elle contient l'app et son empreinte.
fn newer(release: &Value, current: &str) -> Option<Release> {
    let tag = release["tag_name"].as_str()?;
    if numbers(tag)? <= numbers(current)? {
        return None;
    }
    let asset = release["assets"].as_array()?.iter().find(|a| a["name"] == ASSET)?;
    Some(Release {
        version: tag.trim_start_matches('v').to_owned(),
        url: asset["browser_download_url"].as_str()?.to_owned(),
        sha256: asset["digest"].as_str()?.strip_prefix("sha256:")?.to_ascii_lowercase(),
        size: asset["size"].as_u64().filter(|s| (1..MAX_SIZE).contains(s))?,
    })
}

/// Silencieux en cas d'échec : une panne de GitHub ne regarde pas celui qui veut voir sa chaîne.
pub fn check() -> Option<Release> {
    let bytes = source::download(&source::agent(""), API, 1 << 22).ok()?;
    newer(&serde_json::from_slice(&bytes).ok()?, VERSION)
}

/// Télécharge la version, la vérifie, puis la met à la place de celle qui tourne.
pub fn install(release: &Release, progress: &dyn Fn(u8)) -> Result<(), String> {
    let mut reader = source::open(&source::agent(""), &release.url)?;
    let mut data = Vec::with_capacity(release.size as usize);
    let mut shown = 0;
    loop {
        let chunk = reader.fill_buf().map_err(|_| "Téléchargement interrompu.")?;
        if chunk.is_empty() {
            break;
        }
        let read = chunk.len();
        data.extend_from_slice(chunk);
        reader.consume(read);
        if data.len() as u64 > release.size {
            break;
        }
        let percent = (data.len() as u64 * 100 / release.size) as u8;
        if percent != shown {
            shown = percent;
            progress(percent);
        }
    }
    if sha256(&data).as_ref() != Some(&release.sha256) {
        return Err("Le fichier reçu est abîmé.".into());
    }
    platform::apply(&data)
}

fn sha256(data: &[u8]) -> Option<String> {
    sys::sha256(data).map(|hash| hash.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_plus_recente_seulement() {
        let release = |tag: &str, asset: &str| {
            serde_json::json!({"tag_name": tag, "assets": [{"name": "autre.txt"},
                {"name": asset, "size": 5, "digest": "sha256:AB", "browser_download_url": "https://x/e"}]})
        };
        let found = newer(&release("v0.10.0", ASSET), "0.9.3").unwrap();
        assert_eq!((found.version.as_str(), found.sha256.as_str(), found.size), ("0.10.0", "ab", 5));
        for tag in ["v0.9.3", "v0.9.2", "v0.8.99", "nightly", "v1.0", "v1.0.0-rc1"] {
            assert_eq!(newer(&release(tag, ASSET), "0.9.3"), None, "{tag}");
        }
        assert_eq!(newer(&release("v2.0.0", "ArloTV.zip"), "0.9.3"), None);
        assert_eq!(newer(&serde_json::json!({"message": "Not Found"}), "0.9.3"), None);
        assert!(numbers(VERSION).is_some());
    }
}
