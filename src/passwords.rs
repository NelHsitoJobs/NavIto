// --- Bóveda local cifrada con AES-256-GCM y keyring del SO ---

use std::fs;
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit, OsRng};
use aes_gcm::{AeadCore, Aes256Gcm, Key, Nonce};

use crate::addons::navito_root;
use crate::importer::ImportedPassword;
use crate::ipc::PasswordSummary;
use crate::storage::Storage;

const KEYRING_SERVICE: &str = "navito-browser";
const KEYRING_USER: &str = "vault_master_key_v1";
const DPAPI_PREFIX: &[u8; 3] = b"DP1";
const VAULT_KEY_FILENAME: &str = "vault_key.dpapi";
const KEY_MISMATCH_ERROR: &str =
    "This password was encrypted with a different or unavailable vault key. Delete it and save it again.";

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
        let cipher = match load_or_create_master_key() {
            Ok(key_bytes) => Some(Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key_bytes))),
            Err(err) => {
                eprintln!("[passwords] failed to initialize master key: {err}");
                None
            }
        };
        Self { cipher }
    }

    #[cfg(test)]
    fn with_key(key_bytes: [u8; 32]) -> Self {
        Self {
            cipher: Some(Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key_bytes))),
        }
    }

    pub fn save_password(
        &self,
        storage: &Storage,
        origin: &str,
        username: &str,
        plaintext: &str,
    ) -> Result<(), String> {
        let normalized_origin = normalize_credential_origin(origin)?;
        let normalized_user = username.trim();
        if normalized_user.chars().any(char::is_control) {
            return Err("Username contains invalid control characters.".to_string());
        }
        if plaintext.is_empty() {
            return Err("Password cannot be empty.".to_string());
        }
        let cipher = self
            .cipher
            .as_ref()
            .ok_or_else(|| "Password vault unavailable".to_string())?;
        let (nonce, ciphertext) = protect_for_storage(cipher, plaintext)?;
        storage
            .save_encrypted_password(&normalized_origin, normalized_user, &nonce, &ciphertext)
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
        match unprotect_from_storage(cipher, &nonce, &ciphertext) {
            Ok(password) => Ok(password),
            Err(err) => {
                if err == KEY_MISMATCH_ERROR {
                    eprintln!(
                        "[passwords] AES-256-GCM decrypt failed for credential id={id} (nonce_len={}): encryption key mismatch or corrupted ciphertext",
                        nonce.len()
                    );
                } else {
                    eprintln!(
                        "[passwords] failed to decrypt credential id={id} (nonce_len={}): {err}",
                        nonce.len()
                    );
                }
                Err(err)
            }
        }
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

    pub fn update_password(
        &self,
        storage: &mut Storage,
        id: i64,
        origin: &str,
        username: &str,
        plaintext: &str,
    ) -> Result<(), String> {
        let normalized_origin = normalize_credential_origin(origin)?;
        let normalized_user = username.trim();
        if normalized_user.chars().any(char::is_control) {
            return Err("Username contains invalid control characters.".to_string());
        }
        if plaintext.is_empty() {
            return Err("Password cannot be empty.".to_string());
        }
        let cipher = self
            .cipher
            .as_ref()
            .ok_or_else(|| "Password vault unavailable".to_string())?;
        let (nonce, ciphertext) = protect_for_storage(cipher, plaintext)?;
        let rows = storage
            .update_encrypted_password(id, &normalized_origin, normalized_user, &nonce, &ciphertext)
            .map_err(|err| {
                let msg = err.to_string();
                if msg.contains("UNIQUE constraint") {
                    "A credential for this site and username already exists.".to_string()
                } else {
                    msg
                }
            })?;
        if rows == 0 {
            return Err("Credential not found".to_string());
        }
        Ok(())
    }

    pub fn export_passwords_csv(&self, storage: &Storage) -> Result<(String, usize, usize), String> {
        let cipher = self
            .cipher
            .as_ref()
            .ok_or_else(|| "Password vault unavailable".to_string())?;
        let rows = storage
            .list_encrypted_passwords()
            .map_err(|err| err.to_string())?;
        let mut csv = String::from("name,url,username,password\n");
        let mut exported = 0_usize;
        let mut unreadable_skipped = 0_usize;
        for (_id, origin, username, nonce, ciphertext, _updated_at) in rows {
            match unprotect_from_storage(cipher, &nonce, &ciphertext) {
                Ok(password) => {
                    let name = origin_host_label(&origin);
                    csv.push_str(&csv_escape(&name));
                    csv.push(',');
                    csv.push_str(&csv_escape(&origin));
                    csv.push(',');
                    csv.push_str(&csv_escape(&username));
                    csv.push(',');
                    csv.push_str(&csv_escape(&password));
                    csv.push('\n');
                    exported += 1;
                }
                Err(_) => {
                    unreadable_skipped += 1;
                }
            }
        }
        Ok((csv, exported, unreadable_skipped))
    }

    pub fn clean_vault(&self, storage: &mut Storage) -> Result<(usize, usize), String> {
        let cipher = self
            .cipher
            .as_ref()
            .ok_or_else(|| "Password vault unavailable".to_string())?;
        let rows = storage
            .list_encrypted_passwords()
            .map_err(|err| err.to_string())?;
        let mut seen = std::collections::HashSet::new();
        let mut unreadable_ids = Vec::new();
        let mut duplicate_ids = Vec::new();
        for (id, origin, username, nonce, ciphertext, _updated_at) in rows {
            if unprotect_from_storage(cipher, &nonce, &ciphertext).is_err() {
                unreadable_ids.push(id);
                continue;
            }
            let key = (origin.trim().to_ascii_lowercase(), username.trim().to_string());
            if !seen.insert(key) {
                duplicate_ids.push(id);
            }
        }
        for id in &unreadable_ids {
            storage.delete_password(*id).map_err(|err| err.to_string())?;
        }
        for id in &duplicate_ids {
            storage.delete_password(*id).map_err(|err| err.to_string())?;
        }
        Ok((unreadable_ids.len(), duplicate_ids.len()))
    }
}

fn origin_host_label(origin: &str) -> String {
    let trimmed = origin.trim();
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let end = without_scheme
        .find(['/', '?', '#'])
        .unwrap_or(without_scheme.len());
    without_scheme[..end].to_string()
}

pub fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\r', '\n']) {
        let escaped = field.replace('"', "\"\"");
        format!("\"{escaped}\"")
    } else {
        field.to_string()
    }
}

impl Default for PasswordVault {
    fn default() -> Self {
        Self::new()
    }
}

// --- Validación de origen de credenciales ---

pub fn normalize_credential_origin(raw: &str) -> Result<String, String> {
    if raw.chars().any(char::is_control) {
        return Err("Origin contains invalid control characters.".to_string());
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Origin cannot be empty.".to_string());
    }

    let (scheme, rest) = if let Some(after) = trimmed.strip_prefix("https://") {
        ("https", after)
    } else if let Some(after) = trimmed.strip_prefix("http://") {
        ("http", after)
    } else if let Some(idx) = trimmed.find("://") {
        let s = &trimmed[..idx];
        if s.eq_ignore_ascii_case("https") {
            ("https", &trimmed[idx + 3..])
        } else if s.eq_ignore_ascii_case("http") {
            ("http", &trimmed[idx + 3..])
        } else {
            return Err("Only http:// and https:// origins are supported.".to_string());
        }
    } else {
        return Err("Origin must start with http:// or https://.".to_string());
    };

    let authority_end = rest
        .find(['/', '?', '#'])
        .unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return Err("Origin host cannot be empty.".to_string());
    }
    if authority.contains('@') || authority.chars().any(char::is_whitespace) {
        return Err("Origin host is invalid.".to_string());
    }

    let (host_raw, port_opt) = if let Some(stripped) = authority.strip_prefix('[') {
        let close = stripped
            .find(']')
            .ok_or_else(|| "Invalid IPv6 host in origin.".to_string())?;
        let ipv6 = &stripped[..close];
        if ipv6.is_empty() {
            return Err("Origin host cannot be empty.".to_string());
        }
        let remainder = &stripped[close + 1..];
        let port = if remainder.is_empty() {
            None
        } else if let Some(port_str) = remainder.strip_prefix(':') {
            Some(parse_origin_port(port_str)?)
        } else {
            return Err("Invalid origin authority.".to_string());
        };
        (format!("[{ipv6}]"), port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        if h.contains(':') {
            return Err("Invalid host format in origin.".to_string());
        }
        (h.to_string(), Some(parse_origin_port(p)?))
    } else {
        (authority.to_string(), None)
    };

    let host_lower = host_raw.to_ascii_lowercase();
    if host_lower.is_empty() {
        return Err("Origin host cannot be empty.".to_string());
    }

    let default_port = if scheme == "https" { 443 } else { 80 };
    match port_opt {
        Some(port) if port != default_port => Ok(format!("{scheme}://{host_lower}:{port}")),
        _ => Ok(format!("{scheme}://{host_lower}")),
    }
}

fn parse_origin_port(port_str: &str) -> Result<u16, String> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Invalid port in origin.".to_string());
    }
    let port: u16 = port_str
        .parse()
        .map_err(|_| "Invalid port in origin.".to_string())?;
    if port == 0 {
        return Err("Invalid port in origin.".to_string());
    }
    Ok(port)
}

// --- Cifrado AES-256-GCM y envoltorio Windows DPAPI ---

pub fn vault_key_path() -> Option<PathBuf> {
    navito_root().map(|root| root.join(VAULT_KEY_FILENAME))
}

fn write_key_file_dpapi(path: &Path, key: &[u8; 32]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| format!("create vault key dir failed: {err}"))?;
    }
    let protected = dpapi_protect(key)?;
    let tmp_path = path.with_extension("dpapi.tmp");
    fs::write(&tmp_path, &protected).map_err(|err| format!("write temp vault key failed: {err}"))?;
    if let Err(rename_err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("commit vault key file failed: {rename_err}"));
    }
    Ok(())
}

fn read_key_file_dpapi(path: &Path) -> Result<[u8; 32], String> {
    let protected = fs::read(path).map_err(|err| format!("read vault key file failed: {err}"))?;
    let decrypted = dpapi_unprotect(&protected)?;
    if decrypted.len() != 32 {
        return Err(format!(
            "unexpected vault key length ({})",
            decrypted.len()
        ));
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&decrypted);
    Ok(key)
}

fn load_or_create_master_key() -> Result<[u8; 32], String> {
    let key_file = vault_key_path();
    let entry_res = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER);
    let keyring_get = || match &entry_res {
        Ok(entry) => entry.get_secret().map_err(|err| err.to_string()),
        Err(err) => Err(err.to_string()),
    };
    let keyring_set = |key: &[u8; 32]| match &entry_res {
        Ok(entry) => entry.set_secret(key).map_err(|err| err.to_string()),
        Err(err) => Err(err.to_string()),
    };
    load_or_create_master_key_with(keyring_get, keyring_set, key_file.as_deref())
}

fn load_or_create_master_key_with<G, S>(
    keyring_get: G,
    keyring_set: S,
    key_file_path: Option<&Path>,
) -> Result<[u8; 32], String>
where
    G: FnOnce() -> Result<Vec<u8>, String>,
    S: Fn(&[u8; 32]) -> Result<(), String>,
{
    match keyring_get() {
        Ok(secret) if secret.len() == 32 => {
            let mut key = [0u8; 32];
            key.copy_from_slice(&secret);
            #[cfg(target_os = "windows")]
            if let Some(path) = key_file_path
                && !path.exists()
                && let Err(err) = write_key_file_dpapi(path, &key)
            {
                eprintln!("[passwords] failed to mirror keyring key to DPAPI file: {err}");
            }
            return Ok(key);
        }
        Ok(secret) => {
            eprintln!(
                "[passwords] keyring entry has invalid length ({})",
                secret.len()
            );
        }
        Err(err) => {
            eprintln!("[passwords] keyring read failed: {err}");
        }
    }

    #[cfg(target_os = "windows")]
    if let Some(path) = key_file_path
        && path.exists()
    {
        match read_key_file_dpapi(path) {
            Ok(key) => {
                if let Err(err) = keyring_set(&key) {
                    eprintln!("[passwords] keyring mirror write failed: {err}");
                }
                return Ok(key);
            }
            Err(err) => {
                eprintln!("[passwords] failed to read DPAPI vault key file: {err}");
            }
        }
    }

    let generated = Aes256Gcm::generate_key(OsRng);
    let mut key = [0u8; 32];
    key.copy_from_slice(generated.as_slice());

    #[cfg(target_os = "windows")]
    let file_result = match key_file_path {
        Some(path) => write_key_file_dpapi(path, &key),
        None => Err("vault key path unavailable".to_string()),
    };
    #[cfg(target_os = "windows")]
    if let Err(ref err) = file_result {
        eprintln!("[passwords] failed to persist DPAPI vault key file: {err}");
    }

    let keyring_result = keyring_set(&key);
    if let Err(ref err) = keyring_result {
        eprintln!("[passwords] failed to persist key to OS keyring: {err}");
    }

    #[cfg(target_os = "windows")]
    if file_result.is_err() && keyring_result.is_err() {
        return Err(format!(
            "Failed to persist vault master key to DPAPI file ({}) and OS keyring ({})",
            file_result.err().unwrap_or_default(),
            keyring_result.err().unwrap_or_default()
        ));
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = key_file_path;
        if let Err(err) = keyring_result {
            return Err(format!(
                "Failed to persist vault master key to OS keyring ({err})"
            ));
        }
    }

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
        .map_err(|_| KEY_MISMATCH_ERROR.to_string())?;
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

    #[test]
    fn decrypt_secret_reports_clear_error_on_tampered_or_wrong_key() {
        let key_a = Aes256Gcm::generate_key(OsRng);
        let key_b = Aes256Gcm::generate_key(OsRng);
        let cipher_a = Aes256Gcm::new(&key_a);
        let cipher_b = Aes256Gcm::new(&key_b);
        let (nonce, mut ciphertext) = encrypt_secret(&cipher_a, "hunter2").unwrap();

        let wrong_key_err = decrypt_secret(&cipher_b, &nonce, &ciphertext).unwrap_err();
        assert_eq!(wrong_key_err, KEY_MISMATCH_ERROR);

        ciphertext[0] ^= 0xFF;
        let tampered_err = decrypt_secret(&cipher_a, &nonce, &ciphertext).unwrap_err();
        assert_eq!(tampered_err, KEY_MISMATCH_ERROR);
    }

    #[test]
    fn normalize_credential_origin_accepts_http_lan_and_https() {
        assert_eq!(
            normalize_credential_origin("http://127.0.0.1:7000").unwrap(),
            "http://127.0.0.1:7000"
        );
        assert_eq!(
            normalize_credential_origin("http://192.168.1.50:8080/login").unwrap(),
            "http://192.168.1.50:8080"
        );
        assert_eq!(
            normalize_credential_origin("https://example.com").unwrap(),
            "https://example.com"
        );
        assert_eq!(
            normalize_credential_origin("https://Example.COM:443/path?a=1").unwrap(),
            "https://example.com"
        );
        assert_eq!(
            normalize_credential_origin("http://localhost:3000/signin").unwrap(),
            "http://localhost:3000"
        );
        assert!(normalize_credential_origin("javascript:alert(1)").is_err());
        assert!(normalize_credential_origin("file:///a").is_err());
        assert!(normalize_credential_origin("data:text/html,hi").is_err());
        assert!(normalize_credential_origin("app://settings").is_err());
        assert!(normalize_credential_origin("").is_err());
        assert!(normalize_credential_origin("   ").is_err());
        assert!(normalize_credential_origin("http:///no-host").is_err());
        assert!(normalize_credential_origin("https://example.com\r\n").is_err());
    }

    #[test]
    fn sqlite_password_lifecycle_roundtrip() {
        let storage = Storage::open_in_memory().unwrap();
        let key = [0x42u8; 32];
        let vault = PasswordVault::with_key(key);

        vault
            .save_password(&storage, "http://127.0.0.1:7000/login", "admin", "lan-secret")
            .unwrap();
        vault
            .save_password(&storage, "https://example.com", "alice@example.com", "web-secret")
            .unwrap();
        assert!(
            vault
                .save_password(&storage, "https://example.com", "bob", "")
                .is_err()
        );

        let items = vault.list_summaries(&storage).unwrap();
        assert_eq!(items.len(), 2);

        let lan = items
            .iter()
            .find(|item| item.origin == "http://127.0.0.1:7000")
            .unwrap();
        let web = items
            .iter()
            .find(|item| item.origin == "https://example.com")
            .unwrap();

        assert_eq!(vault.reveal_password(&storage, lan.id).unwrap(), "lan-secret");
        assert_eq!(vault.reveal_password(&storage, web.id).unwrap(), "web-secret");

        vault.delete_password(&storage, lan.id).unwrap();
        let remaining = vault.list_summaries(&storage).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, web.id);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn master_key_persists_with_dpapi_and_falls_back_when_keyring_fails() {
        let temp_dir = std::env::temp_dir().join(format!(
            "navito_vault_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let key_path = temp_dir.join("vault_key.dpapi");

        let created = load_or_create_master_key_with(
            || Err("keyring unavailable".to_string()),
            |_| Err("keyring write failed".to_string()),
            Some(&key_path),
        )
        .unwrap();
        assert!(key_path.exists());

        let mirrored_to_keyring = std::cell::RefCell::new(None::<[u8; 32]>);
        let recovered = load_or_create_master_key_with(
            || Err("keyring unavailable".to_string()),
            |key| {
                *mirrored_to_keyring.borrow_mut() = Some(*key);
                Ok(())
            },
            Some(&key_path),
        )
        .unwrap();
        assert_eq!(recovered, created);
        assert_eq!(*mirrored_to_keyring.borrow(), Some(created));

        let both_failed = load_or_create_master_key_with(
            || Err("keyring unavailable".to_string()),
            |_| Err("keyring write failed".to_string()),
            None,
        );
        assert!(both_failed.is_err());

        let _ = fs::remove_dir_all(&temp_dir);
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

    #[test]
    fn csv_export_escapes_special_chars_and_skips_corrupted_rows() {
        let storage = Storage::open_in_memory().unwrap();
        let vault = PasswordVault::with_key([0x55u8; 32]);
        let other_vault = PasswordVault::with_key([0x99u8; 32]);

        let tricky_pass = "p,a\"ss\nline2\rline3";
        vault
            .save_password(&storage, "https://example.com", "user,\"one\"", tricky_pass)
            .unwrap();
        other_vault
            .save_password(&storage, "https://corrupt.example", "bad", "cannot-decrypt")
            .unwrap();

        let (csv, exported, unreadable_skipped) = vault.export_passwords_csv(&storage).unwrap();
        assert_eq!(exported, 1);
        assert_eq!(unreadable_skipped, 1);
        assert!(csv.starts_with("name,url,username,password\n"));
        assert_eq!(csv_escape("simple"), "simple");
        assert_eq!(csv_escape("a,b"), "\"a,b\"");
        assert_eq!(csv_escape("a\"b"), "\"a\"\"b\"");
        assert_eq!(csv_escape("a\nb"), "\"a\nb\"");

        let parsed = crate::importer::parse_chrome_passwords_csv(&csv).unwrap();
        assert_eq!(parsed.invalid, 0);
        assert_eq!(parsed.items.len(), 1);
        assert_eq!(parsed.items[0].origin, "https://example.com");
        assert_eq!(parsed.items[0].username, "user,\"one\"");
        assert_eq!(parsed.items[0].password, tricky_pass);
    }

    #[test]
    fn update_password_modifies_credential_in_place() {
        let mut storage = Storage::open_in_memory().unwrap();
        let vault = PasswordVault::with_key([0x33u8; 32]);

        vault
            .save_password(&storage, "https://example.com", "alice", "old-pass")
            .unwrap();
        vault
            .save_password(&storage, "https://other.example", "bob", "bob-pass")
            .unwrap();
        let before = vault.list_summaries(&storage).unwrap();
        let alice_id = before
            .iter()
            .find(|item| item.origin == "https://example.com")
            .unwrap()
            .id;

        vault
            .update_password(
                &mut storage,
                alice_id,
                "https://NEW.example.com:443/login",
                "alice2",
                "new-secret!",
            )
            .unwrap();

        let after = vault.list_summaries(&storage).unwrap();
        assert_eq!(after.len(), 2);
        let updated = after.iter().find(|item| item.id == alice_id).unwrap();
        assert_eq!(updated.origin, "https://new.example.com");
        assert_eq!(updated.username, "alice2");
        assert_eq!(
            vault.reveal_password(&storage, alice_id).unwrap(),
            "new-secret!"
        );

        let dup_err = vault
            .update_password(&mut storage, alice_id, "https://other.example", "bob", "x")
            .unwrap_err();
        assert!(dup_err.contains("already exists"));

        let missing_err = vault
            .update_password(&mut storage, 99999, "https://example.com", "ghost", "x")
            .unwrap_err();
        assert_eq!(missing_err, "Credential not found");
    }

    #[test]
    fn clean_vault_removes_unreadable_and_duplicate_entries() {
        let mut storage = Storage::open_in_memory().unwrap();
        let vault = PasswordVault::with_key([0x77u8; 32]);
        let wrong_vault = PasswordVault::with_key([0x11u8; 32]);

        vault
            .save_password(&storage, "https://dup.example", "alice", "older-pass")
            .unwrap();
        let (nonce, ct) = protect_for_storage(vault.cipher.as_ref().unwrap(), "newer-pass").unwrap();
        storage
            .save_encrypted_password("https://DUP.example", "alice", &nonce, &ct)
            .unwrap();
        wrong_vault
            .save_password(&storage, "https://bad.example", "ghost", "unreadable")
            .unwrap();
        vault
            .save_password(&storage, "https://good.example", "bob", "keep-me")
            .unwrap();

        let (unreadable_removed, duplicates_removed) = vault.clean_vault(&mut storage).unwrap();
        assert_eq!(unreadable_removed, 1);
        assert_eq!(duplicates_removed, 1);

        let remaining = vault.list_summaries(&storage).unwrap();
        assert_eq!(remaining.len(), 2);
        assert!(remaining.iter().any(|i| i.origin == "https://good.example"));
        let kept_dup = remaining
            .iter()
            .find(|i| i.origin.eq_ignore_ascii_case("https://dup.example"))
            .unwrap();
        assert_eq!(
            vault.reveal_password(&storage, kept_dup.id).unwrap(),
            "newer-pass"
        );
    }
}
