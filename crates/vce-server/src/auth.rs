use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use uuid::Uuid;

pub const USER_SESSION_COOKIE: &str = "vce_user_session";

/// In-memory admin token store for `/admexam` and admin fallback protection.
#[derive(Clone, Default)]
pub struct AdminTokenStore {
    tokens: Arc<RwLock<HashSet<String>>>,
}

impl AdminTokenStore {
    pub async fn issue(&self) -> String {
        let token = Uuid::new_v4().to_string();
        self.tokens.write().await.insert(token.clone());
        token
    }

    pub async fn is_valid(&self, token: Option<&str>) -> bool {
        let Some(t) = token else {
            return false;
        };
        self.tokens.read().await.contains(t)
    }

    pub async fn revoke(&self, token: &str) {
        self.tokens.write().await.remove(token);
    }
}

#[derive(Clone)]
pub struct PendingOAuthState {
    pub pkce_verifier: String,
    pub redirect_to: String,
    pub created_at: Instant,
}

/// Short-lived in-memory OAuth2 state + PKCE verifier store (10-minute TTL).
#[derive(Clone, Default)]
pub struct OAuthStateStore {
    entries: Arc<RwLock<HashMap<String, PendingOAuthState>>>,
}

impl OAuthStateStore {
    pub async fn create(&self, pkce_verifier: String, redirect_to: String) -> String {
        let state = generate_random_token(24);
        let mut map = self.entries.write().await;
        let now = Instant::now();
        map.retain(|_, v| now.duration_since(v.created_at) < Duration::from_secs(600));
        map.insert(
            state.clone(),
            PendingOAuthState {
                pkce_verifier,
                redirect_to,
                created_at: now,
            },
        );
        state
    }

    pub async fn take(&self, state: &str) -> Option<PendingOAuthState> {
        let mut map = self.entries.write().await;
        let entry = map.remove(state)?;
        if Instant::now().duration_since(entry.created_at) < Duration::from_secs(600) {
            Some(entry)
        } else {
            None
        }
    }
}

/// Hashes a password with Argon2id.
pub fn hash_password(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| e.to_string())
}

/// Verifies a plaintext password against an Argon2 PHC string.
pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// Extracts bearer token from `Authorization: Bearer <token>` or `X-Admin-Token` header.
pub fn extract_admin_token(headers: &axum::http::HeaderMap) -> Option<String> {
    if let Some(val) = headers.get("x-admin-token").and_then(|v| v.to_str().ok()) {
        return Some(val.trim().to_string());
    }
    if let Some(val) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(stripped) = val.strip_prefix("Bearer ") {
            return Some(stripped.trim().to_string());
        }
    }
    None
}

pub fn generate_random_token(num_bytes: usize) -> String {
    let mut buf = vec![0u8; num_bytes];
    OsRng.fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

pub fn generate_pkce_pair() -> (String, String) {
    let verifier = generate_random_token(32);
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(digest);
    (verifier, challenge)
}

pub fn hash_session_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    hex::encode(digest)
}

pub fn extract_cookie(headers: &axum::http::HeaderMap, name: &str) -> Option<String> {
    let cookie_header = headers
        .get(axum::http::header::COOKIE)
        .and_then(|v| v.to_str().ok())?;
    for part in cookie_header.split(';') {
        let mut kv = part.trim().splitn(2, '=');
        let k = kv.next()?.trim();
        let v = kv.next().unwrap_or("").trim();
        if k == name && !v.is_empty() {
            return Some(v.to_string());
        }
    }
    None
}

pub fn build_session_cookie(token: &str, max_age_secs: i64, secure: bool) -> String {
    let sec = if secure { "; Secure" } else { "" };
    format!(
        "{USER_SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}{sec}"
    )
}

pub fn build_clear_session_cookie(secure: bool) -> String {
    let sec = if secure { "; Secure" } else { "" };
    format!("{USER_SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{sec}")
}
