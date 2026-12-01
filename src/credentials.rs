use std::path::PathBuf;

use async_trait::async_trait;
use reqwest::Client;

use crate::error::{GrokSearchError, Result};
use crate::oauth::token_store;
use crate::providers::keyring::KeyRing;

#[async_trait]
pub trait CredentialProvider: Send + Sync {
    async fn bearer_token(&self) -> Result<String>;
    fn credential_count(&self) -> usize {
        1
    }
    fn start_index(&self) -> usize {
        0
    }
    async fn bearer_token_at(&self, _index: usize) -> Result<String> {
        self.bearer_token().await
    }
    fn supports_retry(&self) -> bool {
        false
    }
    fn label(&self) -> &'static str;
}

pub struct StaticApiKeyCredential {
    keys: KeyRing,
}

impl StaticApiKeyCredential {
    pub fn new(api_key: String) -> Self {
        Self {
            keys: KeyRing::parse(&api_key),
        }
    }
}

#[async_trait]
impl CredentialProvider for StaticApiKeyCredential {
    async fn bearer_token(&self) -> Result<String> {
        self.bearer_token_at(self.start_index()).await
    }

    fn credential_count(&self) -> usize {
        self.keys.len()
    }
    fn start_index(&self) -> usize {
        self.keys.start()
    }
    fn supports_retry(&self) -> bool {
        true
    }
    async fn bearer_token_at(&self, index: usize) -> Result<String> {
        let key = self.keys.key(index);
        if key.trim().is_empty() {
            return Err(GrokSearchError::MissingConfig("GROK_SEARCH_API_KEY"));
        }
        Ok(key.to_string())
    }

    fn label(&self) -> &'static str {
        "api_key"
    }
}

pub struct OAuthCredential {
    client: Client,
    auth_path: PathBuf,
}

impl OAuthCredential {
    pub fn new(client: Client, auth_path: PathBuf) -> Self {
        Self { client, auth_path }
    }
}

#[async_trait]
impl CredentialProvider for OAuthCredential {
    async fn bearer_token(&self) -> Result<String> {
        token_store::get_access_token(&self.client, &self.auth_path).await
    }

    fn label(&self) -> &'static str {
        "oauth"
    }
}
