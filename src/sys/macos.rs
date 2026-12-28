use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};

fn library() -> PathBuf {
    std::env::home_dir().unwrap_or_default().join("Library")
}

pub fn config_base() -> PathBuf {
    library().join("Application Support")
}

pub fn cache_base() -> PathBuf {
    library().join("Caches")
}

// ---------------------------------------------------------------- chiffrement

type Key = [u8; 32];

const NONCE: usize = 12;
/// Code de sortie de `security` quand l'élément n'existe pas.
const NOT_FOUND: i32 = 44;

/// Faux si le trousseau est verrouillé ou refusé : les fichiers sont peut-être bons, mais illisibles.
pub fn can_unprotect() -> bool {
    key().is_some()
}

/// Chiffre avec la clé d'ArloTV, gardée dans le trousseau de la session.
pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    seal(&key()?, data)
}

pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    open(&key()?, data)
}

fn random<const N: usize>() -> Option<[u8; N]> {
    let mut out = [0u8; N];
    (unsafe { libc::getentropy(out.as_mut_ptr().cast(), N) } == 0).then_some(out)
}

fn seal(key: &Key, data: &[u8]) -> Option<Vec<u8>> {
    let nonce = random::<NONCE>()?;
    let sealed = Aes256Gcm::new(key.into()).encrypt(&Nonce::from(nonce), data).ok()?;
    Some([&nonce[..], &sealed].concat())
}

fn open(key: &Key, data: &[u8]) -> Option<Vec<u8>> {
    let (nonce, sealed) = data.split_first_chunk::<NONCE>()?;
    Aes256Gcm::new(key.into()).decrypt(&Nonce::from(*nonce), sealed).ok()
}

/// Demandée une seule fois, même en cas d'échec : des réglages illisibles au lancement seraient
/// sinon remplacés par des réglages vides si le trousseau s'ouvrait ensuite.
fn key() -> Option<Key> {
    static KEY: OnceLock<Option<Key>> = OnceLock::new();
    *KEY.get_or_init(|| match find_key() {
        Err(NOT_FOUND) => create_key(),
        found => found.ok(),
    })
}

/// Le trousseau est lu et écrit par l'outil `security` de macOS. En direct, macOS lierait la clé à
/// la signature de l'app ; sans certificat Apple, elle change à chaque version, et chaque mise à
/// jour demanderait le mot de passe de la session.
fn find_key() -> Result<Key, i32> {
    let found = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-s", "ArloTV", "-a", "cle", "-w"])
        .stderr(Stdio::null())
        .output()
        .map_err(|_| -1)?;
    if !found.status.success() {
        return Err(found.status.code().unwrap_or(-1));
    }
    parse_key(String::from_utf8_lossy(&found.stdout).trim()).ok_or(-1)
}

fn create_key() -> Option<Key> {
    let key = random::<32>()?;
    let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    // Par l'entrée standard : les arguments d'un programme sont visibles de tous.
    let mut tool = Command::new("/usr/bin/security")
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let line = format!("add-generic-password -s ArloTV -a cle -w {hex}\n");
    let written = tool.stdin.take()?.write_all(line.as_bytes());
    tool.wait().ok()?;
    written.ok()?;
    // Seule une clé relue est sûre : sinon, les fichiers seraient perdus au prochain lancement.
    find_key().ok().filter(|found| *found == key)
}

fn parse_key(hex: &str) -> Option<Key> {
    let bytes: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect::<Option<_>>()?;
    bytes.try_into().ok()
}

// ---------------------------------------------------------------- empreinte et temps

unsafe extern "C" {
    /// CommonCrypto, dans libSystem.
    fn CC_SHA256(data: *const u8, len: u32, out: *mut u8) -> *mut u8;
}

pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    let mut out = [0u8; 32];
    let len = u32::try_from(data.len()).ok()?;
    unsafe { CC_SHA256(data.as_ptr(), len, out.as_mut_ptr()) };
    Some(out)
}

/// Secondes à ajouter à l'heure UTC pour avoir l'heure locale.
pub fn utc_offset() -> i64 {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut local: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut local).is_null() { 0 } else { local.tm_gmtoff }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Sans le trousseau : celui d'un serveur de CI est verrouillé.
    #[test]
    fn chiffrement_aller_retour() {
        let (key, other) = (random::<32>().unwrap(), random::<32>().unwrap());
        let secret = b"motdepasse".repeat(200_000);
        let sealed = seal(&key, &secret).unwrap();
        assert!(!sealed.windows(10).any(|w| w == b"motdepasse"));
        assert_eq!(open(&key, &sealed).unwrap(), secret);
        assert_ne!(seal(&key, &secret).unwrap(), sealed);
        assert!(open(&other, &sealed).is_none());
        assert!(open(&key, b"n'importe quoi").is_none());
        assert!(open(&key, b"court").is_none());
    }

    #[test]
    fn cle_du_trousseau() {
        let hex = "00ff".repeat(16);
        assert_eq!(parse_key(&hex).unwrap()[..2], [0x00, 0xff]);
        for bad in ["", "00f", "zz", "é0", &"00".repeat(31), &"00".repeat(33)] {
            assert!(parse_key(bad).is_none(), "{bad}");
        }
    }
}
