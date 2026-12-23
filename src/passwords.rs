// --- Bóveda local cifrada con AES-256-GCM y keyring del SO ---

use aes_gcm::aead::{Aead, KeyInit, OsRng};
use aes_gcm::{AeadCore, Aes256Gcm, Key, Nonce};

use crate::ipc::PasswordSummary;
use crate::storage::Storage;

const KEYRING_SERVICE: &str = "navito-browser";
const KEYRING_USER: &str = "vault_master_key_v1";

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
            .ok_or_else(|| "Bóveda de contraseñas no disponible".to_string())?;
        let (nonce, ciphertext) = encrypt_secret(cipher, plaintext)?;
        storage
            .save_encrypted_password(origin, username, &nonce, &ciphertext)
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
            .ok_or_else(|| "Bóveda de contraseñas no disponible".to_string())?;
        let (nonce, ciphertext) = storage
            .get_encrypted_password(id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "Credencial no encontrada".to_string())?;
        decrypt_secret(cipher, &nonce, &ciphertext)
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
            .ok_or_else(|| "Bóveda de contraseñas no disponible".to_string())?;
        let (nonce, ciphertext) = storage
            .get_encrypted_password_by_origin_user(origin, username)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "Credencial no encontrada".to_string())?;
        let password = decrypt_secret(cipher, &nonce, &ciphertext)?;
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

// --- Cifrado AES-256-GCM ---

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
        .map_err(|_| "Error cifrando contraseña".to_string())?;
    Ok((nonce.to_vec(), ciphertext))
}

fn decrypt_secret(cipher: &Aes256Gcm, nonce: &[u8], ciphertext: &[u8]) -> Result<String, String> {
    if nonce.len() != 12 {
        return Err("Nonce inválido".to_string());
    }
    let plaintext = cipher
        .decrypt(Nonce::from_slice(nonce), ciphertext)
        .map_err(|_| "Error descifrando contraseña".to_string())?;
    String::from_utf8(plaintext).map_err(|err| err.to_string())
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
}
