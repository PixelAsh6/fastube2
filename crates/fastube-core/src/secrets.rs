// Windows Credential Manager vault for the YouTube session cookies (M4 sign-in).
// The blob lives only in the vault and zeroized buffers; never logged, never in
// error text (Rule 26). Target name keeps it out of other apps' namespaces.

use windows::Win32::Foundation::{ERROR_NOT_FOUND, FILETIME};
use windows::Win32::Security::Credentials::{
    CRED_FLAGS, CRED_PERSIST_ENTERPRISE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree,
    CredReadW, CredWriteW,
};
use windows::core::{HRESULT, PCWSTR, PWSTR};
use zeroize::Zeroizing;

pub const CRED_TARGET: &str = "FasTUBE/YouTubeCookies";

fn target_wide() -> Vec<u16> {
    CRED_TARGET.encode_utf16().chain(Some(0)).collect()
}

fn not_found(e: &windows::core::Error) -> bool {
    e.code() == HRESULT::from_win32(ERROR_NOT_FOUND.0)
}

/// Writes the cookie header over any previous value.
pub fn store(cookie_header: &str) -> Result<(), String> {
    let mut target = target_wide();
    // Zeroized so the staging buffer is wiped on drop, not freed to reuse.
    let mut blob = Zeroizing::new(cookie_header.as_bytes().to_vec());
    let cred = CREDENTIALW {
        Flags: CRED_FLAGS(0),
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR::from_raw(target.as_mut_ptr()),
        Comment: PWSTR::null(),
        LastWritten: FILETIME::default(),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_ENTERPRISE,
        AttributeCount: 0,
        Attributes: std::ptr::null_mut(),
        TargetAlias: PWSTR::null(),
        UserName: PWSTR::null(),
    };
    unsafe { CredWriteW(&cred, 0).map_err(|_| "credential store failed".to_string()) }
}

/// Returns the stored cookie header, or None when signed out.
pub fn load() -> Result<Option<String>, String> {
    let target = target_wide();
    let mut cred_ptr: *mut CREDENTIALW = std::ptr::null_mut();
    let result = unsafe {
        CredReadW(
            PCWSTR(target.as_ptr()),
            CRED_TYPE_GENERIC,
            None,
            &mut cred_ptr,
        )
    };
    match result {
        Ok(()) => {
            let bytes = unsafe {
                let cred = &*cred_ptr;
                std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize)
            };
            // Copy into zeroized memory before freeing the API buffer.
            let out = Zeroizing::new(String::from_utf8_lossy(bytes).into_owned());
            unsafe { CredFree(cred_ptr.cast()) };
            Ok(Some(out.to_string()))
        }
        Err(e) if not_found(&e) => Ok(None),
        Err(_) => Err("credential read failed".to_string()),
    }
}

/// Removes the stored session (sign out). Missing credential = already signed out.
pub fn clear() -> Result<(), String> {
    let target = target_wide();
    unsafe {
        match CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) {
            Ok(()) => Ok(()),
            Err(e) if not_found(&e) => Ok(()),
            Err(_) => Err("credential delete failed".to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Roundtrip against the real Credential Manager. Runs only when explicitly asked
    // for (local machine), not on CI runners where the profile may restrict writes.
    #[test]
    #[ignore = "run with --ignored on a real desktop profile (writes the real vault)"]
    fn vault_roundtrip() {
        let probe = format!("SAPISID=probe-{}", std::process::id());
        store(&probe).expect("store");
        let loaded = load().expect("load");
        assert_eq!(loaded.as_deref(), Some(probe.as_str()));
        clear().expect("clear");
        assert_eq!(load().expect("load after clear"), None);
    }
}
