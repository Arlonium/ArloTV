use std::path::PathBuf;

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_SHA256_ALG_HANDLE, BCryptHash, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};

pub fn config_base() -> PathBuf {
    std::env::var_os("APPDATA").unwrap_or_default().into()
}

pub fn cache_base() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").unwrap_or_default().into()
}

/// DPAPI n'a pas de clé à aller chercher : il est toujours prêt.
pub fn can_unprotect() -> bool {
    true
}

/// Chiffre pour ce compte Windows, sur ce PC (DPAPI).
pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    dpapi(data, true)
}

pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    dpapi(data, false)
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

pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    let mut out = [0u8; 32];
    let len = u32::try_from(data.len()).ok()?;
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, std::ptr::null(), 0, data.as_ptr(), len, out.as_mut_ptr(), 32) };
    (status == 0).then_some(out)
}

/// Secondes à ajouter à l'heure UTC pour avoir l'heure locale.
pub fn utc_offset() -> i64 {
    unsafe {
        let mut tz: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let extra = match GetTimeZoneInformation(&mut tz) {
            1 => tz.StandardBias,
            2 => tz.DaylightBias,
            _ => 0,
        };
        -60 * (tz.Bias + extra) as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chiffrement_aller_retour() {
        let secret = b"motdepasse".repeat(200_000);
        let sealed = protect(&secret).unwrap();
        assert!(!sealed.windows(10).any(|w| w == b"motdepasse"));
        assert_eq!(unprotect(&sealed).unwrap(), secret);
        assert!(unprotect(b"n'importe quoi").is_none());
    }
}
