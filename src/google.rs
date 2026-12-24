//! Googleログイン(OAuth 2.0 認可コードフロー + PKCE)のうち、Googleとの通信部分。
use base64::prelude::{Engine, BASE64_URL_SAFE_NO_PAD};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::time::Duration;

#[derive(Clone)]
pub struct GoogleConfig {
    pub client_id: String,
    pub client_secret: String,
    /// このアプリの公開URL（末尾のスラッシュなし）。
    pub public_url: String,
    pub token_url: String,
    pub userinfo_url: String,
}

/// 連携に使うGoogleアカウントの情報。メールアドレスは取得も保存もしない。
#[derive(Debug, Deserialize)]
pub struct GoogleUser {
    pub sub: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
}

impl GoogleConfig {
    /// 環境変数が揃っていなければ`None`。その場合、Googleログインは画面に出ない。
    pub fn from_env() -> Option<Self> {
        let var = |name| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
        Some(Self {
            client_id: var("GOOGLE_CLIENT_ID")?,
            client_secret: var("GOOGLE_CLIENT_SECRET")?,
            public_url: var("PUBLIC_URL")?.trim_end_matches('/').to_string(),
            token_url: "https://oauth2.googleapis.com/token".to_string(),
            userinfo_url: "https://openidconnect.googleapis.com/v1/userinfo".to_string(),
        })
    }

    fn redirect_uri(&self) -> String {
        format!("{}/auth/google/callback", self.public_url)
    }

    pub fn authorize_url(&self, state: &str, verifier: &str) -> String {
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let query = [
            ("response_type", "code"),
            ("client_id", &self.client_id),
            ("redirect_uri", &self.redirect_uri()),
            ("scope", "openid profile"),
            ("state", state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("prompt", "select_account"),
        ]
        .map(|(k, v)| format!("{k}={}", urlencoding::encode(v)))
        .join("&");
        format!("https://accounts.google.com/o/oauth2/v2/auth?{query}")
    }

    /// 認可コードをGoogleのユーザー情報に引き換える。
    pub async fn fetch_user(&self, code: String, verifier: String) -> Result<GoogleUser, String> {
        let config = self.clone();
        tokio::task::spawn_blocking(move || config.fetch_user_blocking(&code, &verifier))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    fn fetch_user_blocking(&self, code: &str, verifier: &str) -> Result<GoogleUser, ureq::Error> {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .build()
            .new_agent();
        let token: TokenResponse = agent
            .post(&self.token_url)
            .send_form([
                ("grant_type", "authorization_code"),
                ("code", code),
                ("client_id", &self.client_id),
                ("client_secret", &self.client_secret),
                ("redirect_uri", &self.redirect_uri()),
                ("code_verifier", verifier),
            ])?
            .body_mut()
            .read_json()?;
        agent
            .get(&self.userinfo_url)
            .header("Authorization", format!("Bearer {}", token.access_token))
            .call()?
            .body_mut()
            .read_json()
    }
}
