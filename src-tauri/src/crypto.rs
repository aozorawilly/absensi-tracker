use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Key, Nonce,
};
use rand::RngCore;

const OBFUSCATION_KEY: &[u8; 32] = b"AbsensiTrackerLocalCacheKey2026!";

pub fn encrypt_blob(data: &[u8]) -> Result<Vec<u8>, String> {
    let key = Key::<Aes256Gcm>::from_slice(OBFUSCATION_KEY);
    let cipher = Aes256Gcm::new(key);
    
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    
    match cipher.encrypt(nonce, data) {
        Ok(ciphertext) => {
            let mut final_blob = Vec::with_capacity(nonce_bytes.len() + ciphertext.len());
            final_blob.extend_from_slice(&nonce_bytes);
            final_blob.extend_from_slice(&ciphertext);
            Ok(final_blob)
        },
        Err(e) => Err(format!("Encryption failed: {}", e))
    }
}

pub fn decrypt_blob(encrypted_data: &[u8]) -> Result<Vec<u8>, String> {
    if encrypted_data.len() < 12 {
        return Err("Encrypted blob too short".to_string());
    }
    
    let key = Key::<Aes256Gcm>::from_slice(OBFUSCATION_KEY);
    let cipher = Aes256Gcm::new(key);
    
    let nonce = Nonce::from_slice(&encrypted_data[0..12]);
    let ciphertext = &encrypted_data[12..];
    
    cipher.decrypt(nonce, ciphertext).map_err(|e| format!("Decryption failed: {}", e))
}
