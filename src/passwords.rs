// --- Bóveda local cifrada con AES-256-GCM y keyring del SO ---

use aes_gcm::aead::{Aead, KeyInit, OsRng};
use aes_gcm::{AeadCore, Aes256Gcm, Key, Nonce};

use crate::importer::ImportedPassword;
use crate::ipc::PasswordSummary;
use crate::storage::Storage;

const KEYRING_SERVICE: &str = "navito-browser";
const KEYRING_USER: &str = "vault_master_key_v1";
const DPAPI_PREFIX: &[u8; 3] = b"DP1";

pub const LOGIN_DETECTOR_SCRIPT: &str = r#"
(() => {
  if (window.__navitoLoginHooked) return;
  window.__navitoLoginHooked = true;
  document.addEventListener("submit", (event) => {
    const form = event.target;
    if (!(form instanceof HTMLFormElement)) return;
    const passInput = form.querySelector('input[type="password"]');
    if (!passInput || !passInput.value) return;
    const userInput = form.querySelector('input[type="email"], input[name*="user" i], input[name*="mail" i], input[type="text"]');
    const username = userInput && userInput.value ? userInput.value.trim() : "";
    if (window.ipc && window.ipc.postMessage) {
      window.ipc.postMessage(JSON.stringify({
        type: "SavePassword",
        origin: location.origin,
        username,
        password: passInput.value
      }));
    }
  }, true);
})();
"#;

pub struct PasswordVault {
    cipher: Option<Aes256Gcm>,
}

impl PasswordVault {
    // --- Inicialización de clave maestra ---

    pub fn new() -> Self {
        let cipher = load_or_create_master_key()
            .ok()
            .map(|key_bytes| Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key_bytes)));
        Self { cipher }
    }

    pub fn save_password(
        &self,
        storage: &Storage,
        origin: &str,
        username: &str,
        plaintext: &str,
    ) -> Result<(), String> {
        let cipher = self
            .cipher
            .as_ref()
            .ok_or_else(|| "Password vault unavailable".to_string())?;
        let (nonce, ciphertext) = protect_for_storage(cipher, plaintext)?;
        storage
            .save_encrypted_password(origin, username, &nonce, &ciphertext)
            .map_err(|err| err.to_string())
    }

    pub fn import_passwords(
        &self,
        storage: &mut Storage,
        items: &[ImportedPassword],
    ) -> Result<(usize, usize), String> {
        let cipher = self
            .cipher
            .as_ref()
            .ok_or_else(|| "Password vault unavailable".to_string())?;
        let mut encrypted = Vec::with_capacity(items.len());
        for item in items {
            let (nonce, ciphertext) = protect_for_storage(cipher, &item.password)?;
            encrypted.push((
                item.origin.clone(),
                item.username.clone(),
                nonce,
                ciphertext,
            ));
        }
        storage
            .import_encrypted_passwords_batch(&encrypted)
            .map_err(|err| err.to_string())
    }

    pub fn list_summaries(&self, storage: &Storage) -> Result<Vec<PasswordSummary>, String> {
        storage
            .list_password_summaries()
            .map_err(|err| err.to_string())
    }

    pub fn reveal_password(&self, storage: &Storage, id: i64) -> Result<String, String> {
        let cipher = self
            .cipher
            .as_ref()
            .ok_or_else(|| "Password vault unavailable".to_string())?;
        let (nonce, ciphertext) = storage
            .get_encrypted_password(id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "Credential not found".to_string())?;
        unprotect_from_storage(cipher, &nonce, &ciphertext)
    }

    pub fn autofill_script(
        &self,
        storage: &Storage,
        origin: &str,
        username: &str,
    ) -> Result<String, String> {
        let cipher = self
            .cipher
            .as_ref()
            .ok_or_else(|| "Password vault unavailable".to_string())?;
        let (nonce, ciphertext) = storage
            .get_encrypted_password_by_origin_user(origin, username)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "Credential not found".to_string())?;
        let password = unprotect_from_storage(cipher, &nonce, &ciphertext)?;
        let user_json = serde_json::to_string(username).map_err(|err| err.to_string())?;
        let pass_json = serde_json::to_string(&password).map_err(|err| err.to_string())?;
        Ok(format!(
            "(() => {{ const u = document.querySelector('input[type=\"email\"], input[name*=\"user\" i], input[type=\"text\"]'); const p = document.querySelector('input[type=\"password\"]'); if (u) {{ u.value = {user_json}; u.dispatchEvent(new Event('input', {{ bubbles: true }})); }} if (p) {{ p.value = {pass_json}; p.dispatchEvent(new Event('input', {{ bubbles: true }})); }} }})();"
        ))
    }

    pub fn delete_password(&self, storage: &Storage, id: i64) -> Result<(), String> {
        storage.delete_password(id).map_err(|err| err.to_string())
    }
}

impl Default for PasswordVault {
    fn default() -> Self {
        Self::new()
    }
}

// --- Cifrado AES-256-GCM y envoltorio Windows DPAPI ---

fn load_or_create_master_key() -> Result<[u8; 32], String> {
    let entry =
        keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER).map_err(|err| err.to_string())?;
    if let Ok(secret) = entry.get_secret()
        && secret.len() == 32
    {
        let mut key = [0u8; 32];
        key.copy_from_slice(&secret);
        return Ok(key);
    }

    let generated = Aes256Gcm::generate_key(OsRng);
    let mut key = [0u8; 32];
    key.copy_from_slice(generated.as_slice());
    entry.set_secret(&key).map_err(|err| err.to_string())?;
    Ok(key)
}

fn encrypt_secret(cipher: &Aes256Gcm, plaintext: &str) -> Result<(Vec<u8>, Vec<u8>), String> {
    let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
    let ciphertext = cipher
        .encrypt(&nonce, plaintext.as_bytes())
        .map_err(|_| "Error encrypting password".to_string())?;
    Ok((nonce.to_vec(), ciphertext))
}

fn decrypt_secret(cipher: &Aes256Gcm, nonce: &[u8], ciphertext: &[u8]) -> Result<String, String> {
    if nonce.len() != 12 {
        return Err("Invalid nonce".to_string());
    }
    let plaintext = cipher
        .decrypt(Nonce::from_slice(nonce), ciphertext)
        .map_err(|_| "Error decrypting password".to_string())?;
    String::from_utf8(plaintext).map_err(|err| err.to_string())
}

fn protect_for_storage(cipher: &Aes256Gcm, plaintext: &str) -> Result<(Vec<u8>, Vec<u8>), String> {
    let (nonce_12, gcm_ct) = encrypt_secret(cipher, plaintext)?;
    #[cfg(target_os = "windows")]
    {
        let stored_ct = dpapi_protect(&gcm_ct)?;
        let mut stored_nonce = Vec::with_capacity(15);
        stored_nonce.extend_from_slice(DPAPI_PREFIX);
        stored_nonce.extend_from_slice(&nonce_12);
        Ok((stored_nonce, stored_ct))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok((nonce_12, gcm_ct))
    }
}

fn unprotect_from_storage(
    cipher: &Aes256Gcm,
    nonce: &[u8],
    ciphertext: &[u8],
) -> Result<String, String> {
    if nonce.len() == 15 && &nonce[..3] == DPAPI_PREFIX {
        #[cfg(target_os = "windows")]
        {
            let gcm_ct = dpapi_unprotect(ciphertext)?;
            return decrypt_secret(cipher, &nonce[3..], &gcm_ct);
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = ciphertext;
            return Err("DPAPI-protected password cannot be decrypted on this OS".to_string());
        }
    }
    if nonce.len() == 12 {
        return decrypt_secret(cipher, nonce, ciphertext);
    }
    Err("Invalid nonce".to_string())
}

#[cfg(target_os = "windows")]
mod win_dpapi {
    use std::ffi::c_void;
    use std::ptr;

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            p_data_in: *const DataBlob,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;

        fn CryptUnprotectData(
            p_data_in: *const DataBlob,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(h_mem: *mut c_void) -> *mut c_void;
        fn GetLastError() -> u32;
    }

    struct LocalAllocGuard(*mut u8);

    impl Drop for LocalAllocGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = LocalFree(self.0.cast::<c_void>());
                }
            }
        }
    }

    pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
        let len = u32::try_from(data.len()).map_err(|_| "DPAPI input too large".to_string())?;
        let input = DataBlob {
            cb_data: len,
            pb_data: if len == 0 {
                ptr::null_mut()
            } else {
                data.as_ptr().cast_mut()
            },
        };
        let mut output = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        let _guard = LocalAllocGuard(output.pb_data);
        if ok == 0 {
            let err = unsafe { GetLastError() };
            return Err(format!("DPAPI CryptProtectData failed (error={err})"));
        }
        if output.cb_data == 0 {
            return Ok(Vec::new());
        }
        if output.pb_data.is_null() {
            return Err("DPAPI returned a null output buffer".to_string());
        }
        let slice = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize) };
        Ok(slice.to_vec())
    }

    pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
        let len = u32::try_from(data.len()).map_err(|_| "DPAPI input too large".to_string())?;
        let input = DataBlob {
            cb_data: len,
            pb_data: if len == 0 {
                ptr::null_mut()
            } else {
                data.as_ptr().cast_mut()
            },
        };
        let mut output = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        let _guard = LocalAllocGuard(output.pb_data);
        if ok == 0 {
            let err = unsafe { GetLastError() };
            return Err(format!("DPAPI CryptUnprotectData failed (error={err})"));
        }
        if output.cb_data == 0 {
            return Ok(Vec::new());
        }
        if output.pb_data.is_null() {
            return Err("DPAPI returned a null output buffer".to_string());
        }
        let slice = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize) };
        Ok(slice.to_vec())
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    win_dpapi::protect(data)
}

#[cfg(target_os = "windows")]
pub(crate) fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    win_dpapi::unprotect(data)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn dpapi_protect(_data: &[u8]) -> Result<Vec<u8>, String> {
    Err("DPAPI is only available on Windows".to_string())
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn dpapi_unprotect(_data: &[u8]) -> Result<Vec<u8>, String> {
    Err("DPAPI is only available on Windows".to_string())
}

// --- Pruebas unitarias de cifrado ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypts_and_decrypts_roundtrip() {
        let key = Aes256Gcm::generate_key(OsRng);
        let cipher = Aes256Gcm::new(&key);
        let (nonce, ciphertext) = encrypt_secret(&cipher, "s3cr3t!P@ss").unwrap();
        assert_ne!(ciphertext, b"s3cr3t!P@ss");
        let recovered = decrypt_secret(&cipher, &nonce, &ciphertext).unwrap();
        assert_eq!(recovered, "s3cr3t!P@ss");
    }

    #[test]
    fn storage_wrapper_supports_dpapi_and_legacy_12_byte_nonces() {
        let key = Aes256Gcm::generate_key(OsRng);
        let cipher = Aes256Gcm::new(&key);

        let (legacy_nonce, legacy_ct) = encrypt_secret(&cipher, "legacy-pass").unwrap();
        assert_eq!(legacy_nonce.len(), 12);
        assert_eq!(
            unprotect_from_storage(&cipher, &legacy_nonce, &legacy_ct).unwrap(),
            "legacy-pass"
        );

        let (wrapped_nonce, wrapped_ct) = protect_for_storage(&cipher, "modern-pass").unwrap();
        #[cfg(target_os = "windows")]
        {
            assert_eq!(wrapped_nonce.len(), 15);
            assert_eq!(&wrapped_nonce[..3], DPAPI_PREFIX);
        }
        assert_eq!(
            unprotect_from_storage(&cipher, &wrapped_nonce, &wrapped_ct).unwrap(),
            "modern-pass"
        );

        assert!(unprotect_from_storage(&cipher, &[0u8; 8], &wrapped_ct).is_err());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn dpapi_roundtrip_and_empty_input() {
        let secret = b"navito-dpapi-roundtrip-payload";
        let protected = dpapi_protect(secret).unwrap();
        assert_ne!(protected.as_slice(), secret);
        let unprotected = dpapi_unprotect(&protected).unwrap();
        assert_eq!(unprotected.as_slice(), secret);

        // Windows CryptProtectData rejects empty blobs (cb_data == 0); AES-GCM output is always >= 16 bytes.
        match dpapi_protect(b"") {
            Ok(empty_protected) => {
                let empty_unprotected = dpapi_unprotect(&empty_protected).unwrap();
                assert!(empty_unprotected.is_empty());
            }
            Err(err) => {
                assert!(err.contains("CryptProtectData failed"), "unexpected: {err}");
            }
        }
        assert!(dpapi_unprotect(b"").is_err());
    }
}
