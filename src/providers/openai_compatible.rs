use crate::adapters::chat_completions_request::to_chat_completions_payload;
use crate::adapters::chat_completions_response::parse_chat_completions;
use crate::config::normalize_v1_base;
use crate::credentials::{CredentialProvider, StaticApiKeyCredential};
use crate::error::Result;
use crate::model::search::{SearchRequest, SearchResponse};
use crate::providers::http::{build_client, parse_session_id, post_ai_json};
use reqwest::Client;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone)]
pub struct OpenAICompatProvider {
    client: Client,
    session_id: Option<reqwest::header::HeaderValue>,
    timeout: Duration,
    api_url: String,
    credential: Arc<dyn CredentialProvider>,
    model: String,
    include_web_search_tool: bool,
}

impl OpenAICompatProvider {
    pub fn new(
        api_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
        include_web_search_tool: bool,
        timeout: Duration,
    ) -> Self {
        let mut provider = Self::with_client(
            build_client(timeout),
            api_url,
            api_key,
            model,
            include_web_search_tool,
        );
        provider.timeout = timeout;
        provider
    }

    /// Construct with an externally provided `reqwest::Client`. Used by
    /// `SearchService::new` to share one tuned client; the `new(..., timeout)`
    /// form remains for callers that want a per-provider client (tests).
    pub fn with_client(
        client: Client,
        api_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
        include_web_search_tool: bool,
    ) -> Self {
        Self {
            client,
            session_id: None,
            timeout: Duration::from_secs(45),
            // Mirror the Responses provider: accept root URLs, `/v1` bases, or
            // full endpoints, and converge on a `/v1` base. Without this,
            // `https://api.openai.com` would produce
            // `https://api.openai.com/chat/completions` (missing `/v1`).
            api_url: normalize_v1_base(&api_url.into()),
            credential: Arc::new(StaticApiKeyCredential::new(api_key.into())),
            model: model.into(),
            include_web_search_tool,
        }
    }

    /// Set an explicit upstream conversation header without changing shared clients.
    pub fn with_session_id(mut self, session_id: Option<&str>) -> Result<Self> {
        self.session_id = parse_session_id(session_id)?;
        Ok(self)
    }

    pub fn endpoint(&self) -> String {
        format!("{}/chat/completions", self.api_url)
    }

    pub async fn search(&self, request: &SearchRequest) -> Result<SearchResponse> {
        self.search_with_deadline(request, tokio::time::Instant::now() + self.timeout)
            .await
    }

    pub async fn search_with_deadline(
        &self,
        request: &SearchRequest,
        deadline: tokio::time::Instant,
    ) -> Result<SearchResponse> {
        // Honor per-request model overrides (e.g. WebSearchInput.model) the same
        // way the Responses path does; fall back to the provider default only when
        // the request leaves the field empty.
        let model = if request.model.trim().is_empty() {
            self.model.as_str()
        } else {
            request.model.as_str()
        };
        let payload = to_chat_completions_payload(request, model, self.include_web_search_tool);
        let raw = post_ai_json(
            &self.client,
            &self.endpoint(),
            self.credential.as_ref(),
            &payload,
            "OpenAI-compatible",
            deadline,
            self.session_id.as_ref(),
        )
        .await?;
        parse_chat_completions(&raw)
    }
}
