use reqwest::{Client, Response};
use serde_json::Value;
use std::time::Duration;

use crate::error::{GrokSearchError, Result};

/// Build a tuned `reqwest::Client`. The same client is shared across providers
/// so TLS sessions and keep-alive connections can be reused between providers
/// that hit different hosts. Falls back to a bare `Client::new()` if the
/// builder errors (preserves prior behavior for tests that construct providers
/// without env-driven config).
pub fn build_client(timeout: Duration) -> Client {
    Client::builder()
        .user_agent(concat!("grok-search-rs/", env!("CARGO_PKG_VERSION")))
        .timeout(timeout)
        .gzip(true)
        .pool_idle_timeout(Some(Duration::from_secs(90)))
        .tcp_keepalive(Some(Duration::from_secs(60)))
        .tcp_nodelay(true)
        .build()
        .unwrap_or_else(|_| Client::new())
}

/// True if `ip` is a globally-routable public address. Rejects loopback,
/// private, link-local (incl. cloud metadata 169.254.169.254), CGNAT,
/// unspecified, multicast, broadcast, and documentation ranges — for both IPv4
/// and IPv6 (including IPv4-mapped IPv6). Used by the public HTTP transport's
/// SSRF guard; gated to that build so it is never dead code in the stdio build.
#[cfg(feature = "http")]
pub(crate) fn is_public_ip(ip: &std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                // CGNAT 100.64.0.0/10
                || (o[0] == 100 && (o[1] & 0xc0) == 64))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_ip(&IpAddr::V4(v4));
            }
            let seg0 = v6.segments()[0];
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                // unique local fc00::/7
                || (seg0 & 0xfe00) == 0xfc00
                // link-local fe80::/10
                || (seg0 & 0xffc0) == 0xfe80)
        }
    }
}

/// Shared builder for the restricted (SSRF-aware) HTTP-transport client: the
/// tuning knobs plus a redirect policy that rejects redirects to non-public
/// targets. Callers finish with `.build()`, optionally after pinning DNS.
#[cfg(feature = "http")]
fn restricted_client_builder(timeout: Duration) -> reqwest::ClientBuilder {
    use reqwest::redirect::Policy;
    Client::builder()
        .user_agent(concat!("grok-search-rs/", env!("CARGO_PKG_VERSION")))
        .timeout(timeout)
        .gzip(true)
        .pool_idle_timeout(Some(Duration::from_secs(90)))
        .tcp_keepalive(Some(Duration::from_secs(60)))
        .tcp_nodelay(true)
        .redirect(Policy::custom(|attempt| {
            use std::net::ToSocketAddrs;
            if attempt.previous().len() > 5 {
                return attempt.error("too many redirects");
            }
            let Some(host) = attempt.url().host_str() else {
                return attempt.follow();
            };
            // Reject redirects that target — or resolve to — a non-public
            // address. Covers IP literals AND hostnames, closing redirect-based
            // SSRF / DNS-rebinding (a public URL that 30x's to an internal name).
            let ips: Vec<std::net::IpAddr> = match host.parse::<std::net::IpAddr>() {
                Ok(ip) => vec![ip],
                Err(_) => {
                    let port = attempt.url().port_or_known_default().unwrap_or(443);
                    match (host, port).to_socket_addrs() {
                        Ok(addrs) => addrs.map(|addr| addr.ip()).collect(),
                        Err(_) => return attempt.error("redirect host did not resolve"),
                    }
                }
            };
            if ips.iter().any(|ip| !is_public_ip(ip)) {
                return attempt.error("redirect to a non-public address is blocked");
            }
            attempt.follow()
        }))
}

/// Like [`build_client`] but rejects redirects to private/loopback IP-literal
/// targets (defense-in-depth against redirect-based SSRF) and caps redirect
/// depth. Used only by the public HTTP transport.
#[cfg(feature = "http")]
pub fn build_restricted_client(timeout: Duration) -> Client {
    restricted_client_builder(timeout)
        .build()
        .unwrap_or_else(|_| Client::new())
}

/// Like [`build_restricted_client`] but pins DNS for `host` to `addrs` (already
/// validated as public) so the connection cannot re-resolve the hostname to an
/// internal address between the SSRF check and the request (DNS-rebinding).
/// Used for caller-supplied Grok gateways (`X-Grok-Base-Url`) on the HTTP path.
#[cfg(feature = "http")]
pub fn build_restricted_client_pinned(
    timeout: Duration,
    host: &str,
    addrs: &[std::net::SocketAddr],
) -> Client {
    use reqwest::redirect::Policy;
    restricted_client_builder(timeout)
        .resolve_to_addrs(host, addrs)
        // The pin only covers the ORIGINAL host; a 3xx to another host would be
        // re-resolved unpinned (redirect-level DNS-rebinding SSRF). A Grok
        // gateway's /v1/responses endpoint never legitimately redirects, so
        // refuse to follow redirects at all on the pinned client.
        .redirect(Policy::none())
        .build()
        .unwrap_or_else(|_| Client::new())
}

/// Failure from [`post_json_with_status`]. `status` is the upstream HTTP
/// status when the request reached the server and came back non-2xx; `None`
/// for transport, timeout, body-read, and parse failures. Lets callers make
/// status-driven retry decisions (e.g. API-key rotation) without parsing
/// error strings.
pub struct HttpFailure {
    pub status: Option<u16>,
    pub retry_after: Option<Duration>,
    pub error: GrokSearchError,
}

impl HttpFailure {
    fn transport(error: GrokSearchError) -> Self {
        Self {
            status: None,
            retry_after: None,
            error,
        }
    }
}

/// Issue an authenticated JSON POST and normalize transport / status / parse
/// errors into `GrokSearchError`. `label` appears in error messages to
/// distinguish upstream providers (e.g. "Tavily", "Firecrawl", "Grok Responses").
pub async fn post_json(
    client: &Client,
    endpoint: &str,
    api_key: &str,
    body: &Value,
    label: &str,
) -> Result<Value> {
    post_json_with_status(client, endpoint, api_key, body, label)
        .await
        .map_err(|failure| failure.error)
}

/// One bounded AI attempt sequence. Key failover and transient retries share
/// the caller's deadline; the retry counter never resets when keys rotate.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn post_ai_json(
    client: &Client,
    endpoint: &str,
    credential: &dyn crate::credentials::CredentialProvider,
    body: &Value,
    label: &str,
    deadline: tokio::time::Instant,
    session_id: Option<&reqwest::header::HeaderValue>,
) -> Result<Value> {
    let timeout = || GrokSearchError::Timeout(format!("{label} request deadline reached"));
    let count = credential.credential_count().max(1);
    let start = credential.start_index();
    let mut offset = 0;
    let mut retries = 0;
    // Resolve once: errors may echo any configured key, not just the active one.
    let mut tokens = Vec::with_capacity(count);
    for index in 0..count {
        tokens.push(
            tokio::time::timeout_at(deadline, credential.bearer_token_at(index))
                .await
                .map_err(|_| timeout())??,
        );
    }
    loop {
        if tokio::time::Instant::now() >= deadline {
            return Err(timeout());
        }
        let token = &tokens[(start + offset) % count];
        let mut request = client.post(endpoint).bearer_auth(token).json(body);
        if let Some(value) = session_id {
            request = request.header("x-opencode-session", value);
        }
        let result = tokio::time::timeout_at(deadline, send_json(request, label))
            .await
            .map_err(|_| timeout())?;
        match result {
            Ok(value) => return Ok(value),
            Err(mut failure) => {
                failure.error = redact_ai_error(failure.error, &tokens, session_id);
                if failure
                    .status
                    .is_some_and(crate::providers::keyring::is_key_scoped_status)
                    && offset + 1 < count
                {
                    eprintln!(
                        "grok-search-rs: {label} key {}/{} hit HTTP {}; rotating to next key",
                        (start + offset) % count + 1,
                        count,
                        failure.status.unwrap_or_default()
                    );
                    offset += 1;
                    continue;
                }
                let transient = failure
                    .status
                    .is_some_and(|status| status == 429 || (500..=599).contains(&status))
                    || matches!(failure.error, GrokSearchError::Timeout(_));
                if !credential.supports_retry() || !transient || retries == 2 {
                    return Err(failure.error);
                }
                let backoff = Duration::from_millis(if retries == 0 { 250 } else { 1000 });
                let delay = failure.retry_after.unwrap_or(backoff).max(backoff);
                let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                if delay >= remaining {
                    return Err(failure.error);
                }
                retries += 1;
                tokio::time::sleep(delay).await;
            }
        }
    }
}

fn redact_ai_error(
    error: GrokSearchError,
    tokens: &[String],
    session_id: Option<&reqwest::header::HeaderValue>,
) -> GrokSearchError {
    let redact = |mut text: String| {
        for secret in tokens
            .iter()
            .map(String::as_str)
            .chain(session_id.and_then(|v| v.to_str().ok()))
        {
            if secret.is_empty() {
                continue;
            }
            text = text.replace(secret, "<REDACTED>");
            if let Ok(encoded) = serde_json::to_string(secret) {
                text = text.replace(&encoded[1..encoded.len() - 1], "<REDACTED>");
            }
        }
        text
    };
    match error {
        GrokSearchError::Provider(text) => GrokSearchError::Provider(redact(text)),
        GrokSearchError::Timeout(text) => GrokSearchError::Timeout(redact(text)),
        GrokSearchError::Parse(text) => GrokSearchError::Parse(redact(text)),
        other => other,
    }
}

/// Validate a conversation header before any network request. Never echo its value.
pub(crate) fn parse_session_id(
    value: Option<&str>,
) -> Result<Option<reqwest::header::HeaderValue>> {
    let Some(value) = value else {
        return Ok(None);
    };
    if !value.bytes().all(|byte| (b' '..=b'~').contains(&byte)) {
        return Err(GrokSearchError::InvalidParams(
            "GROK_SEARCH_SESSION_ID must be a printable ASCII header value".into(),
        ));
    }
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    let mut header = reqwest::header::HeaderValue::from_str(value).map_err(|_| {
        GrokSearchError::InvalidParams("invalid GROK_SEARCH_SESSION_ID header value".into())
    })?;
    header.set_sensitive(true);
    Ok(Some(header))
}

/// Status-aware variant of [`post_json`]: identical behavior, but non-2xx
/// responses carry their HTTP status alongside the normalized error.
pub async fn post_json_with_status(
    client: &Client,
    endpoint: &str,
    api_key: &str,
    body: &Value,
    label: &str,
) -> std::result::Result<Value, HttpFailure> {
    send_json(client.post(endpoint).bearer_auth(api_key).json(body), label).await
}

/// Like [`post_json`], but authenticated with a provider-specific header
/// (e.g. TinyFish's `X-API-Key`) instead of a bearer `Authorization`.
pub async fn post_json_with_header_auth(
    client: &Client,
    endpoint: &str,
    header: (&str, &str),
    body: &Value,
    label: &str,
) -> Result<Value> {
    send_json(
        client.post(endpoint).header(header.0, header.1).json(body),
        label,
    )
    .await
    .map_err(|failure| failure.error)
}

/// Authenticated JSON GET with query parameters and a provider-specific auth
/// header, for GET-style search APIs (e.g. TinyFish). Same error
/// normalization as [`post_json`].
pub async fn get_json_with_header_auth(
    client: &Client,
    endpoint: &str,
    query: &[(&str, String)],
    header: (&str, &str),
    label: &str,
) -> Result<Value> {
    send_json(
        client.get(endpoint).query(query).header(header.0, header.1),
        label,
    )
    .await
    .map_err(|failure| failure.error)
}

/// Send a prepared JSON request and normalize transport / status / parse
/// failures into `HttpFailure`. Shared by the bearer- and header-auth helpers
/// so every provider gets identical error handling (including the SSE path).
async fn send_json(
    request: reqwest::RequestBuilder,
    label: &str,
) -> std::result::Result<Value, HttpFailure> {
    let mut response = request.send().await.map_err(|err| {
        HttpFailure::transport(if err.is_timeout() {
            GrokSearchError::Timeout(format!("{label} request timed out: {err}"))
        } else {
            GrokSearchError::Provider(format!("{label} request failed: {err}"))
        })
    })?;

    let status = response.status();
    let retry_after = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|value| {
            value
                .parse::<u64>()
                .ok()
                .map(Duration::from_secs)
                .or_else(|| {
                    httpdate::parse_http_date(value).ok().map(|date| {
                        date.duration_since(std::time::SystemTime::now())
                            .unwrap_or_default()
                    })
                })
        });
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();

    if status.is_success() && content_type.starts_with("text/event-stream") {
        return read_sse_json(&mut response, label)
            .await
            .map_err(HttpFailure::transport);
    }

    let bytes = response.bytes().await.map_err(|err| {
        HttpFailure::transport(if err.is_timeout() {
            GrokSearchError::Timeout(format!("{label} body read timed out: {err}"))
        } else {
            GrokSearchError::Provider(format!("{label} body read failed: {err}"))
        })
    })?;

    if !status.is_success() {
        let text = String::from_utf8_lossy(&bytes);
        return Err(HttpFailure {
            status: Some(status.as_u16()),
            retry_after,
            error: GrokSearchError::Provider(format!("{label} returned HTTP {status}: {text}")),
        });
    }

    serde_json::from_slice(&bytes).map_err(|err| {
        HttpFailure::transport(GrokSearchError::Parse(format!(
            "invalid {label} JSON: {err}"
        )))
    })
}

async fn read_sse_json(response: &mut Response, label: &str) -> Result<Value> {
    let mut buffer = Vec::new();
    let mut output_text = String::new();
    let mut chat_content = String::new();
    let mut last_json = None;
    let mut chat_metadata = None;

    while let Some(chunk) = response.chunk().await.map_err(|err| {
        if err.is_timeout() {
            GrokSearchError::Timeout(format!("{label} stream read timed out: {err}"))
        } else {
            GrokSearchError::Provider(format!("{label} stream read failed: {err}"))
        }
    })? {
        buffer.extend_from_slice(&chunk);

        while let Some((event, rest)) = split_sse_event(&buffer) {
            let event = event.to_vec();
            buffer = rest.to_vec();
            if let Some(value) = process_sse_event(
                &event,
                label,
                &mut last_json,
                &mut chat_metadata,
                &mut output_text,
                &mut chat_content,
            )? {
                return Ok(value);
            }
        }
    }

    if !buffer.is_empty() {
        let event = std::mem::take(&mut buffer);
        if let Some(value) = process_sse_event(
            &event,
            label,
            &mut last_json,
            &mut chat_metadata,
            &mut output_text,
            &mut chat_content,
        )? {
            return Ok(value);
        }
    }

    finish_sse_json(label, last_json, chat_metadata, output_text, chat_content)
}

struct SseEvent {
    name: Option<String>,
    data: Option<String>,
}

fn split_sse_event(buffer: &[u8]) -> Option<(&[u8], &[u8])> {
    let delimiter = [
        b"\n\n".as_slice(),
        b"\r\n\r\n".as_slice(),
        b"\r\r".as_slice(),
    ]
    .into_iter()
    .filter_map(|delimiter| find_bytes(buffer, delimiter).map(|index| (index, delimiter.len())))
    .min_by_key(|(index, _)| *index)?;
    Some((&buffer[..delimiter.0], &buffer[delimiter.0 + delimiter.1..]))
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn parse_sse_event(event: &[u8], label: &str) -> Result<SseEvent> {
    let event = std::str::from_utf8(event)
        .map_err(|err| GrokSearchError::Parse(format!("invalid {label} SSE UTF-8: {err}")))?;
    let event = event.strip_prefix('\u{feff}').unwrap_or(event);
    let mut name = None;
    let mut lines = Vec::new();
    for line in event.split(['\n', '\r']) {
        if let Some(event_name) = line.strip_prefix("event:") {
            name = Some(event_name.trim_start().to_string());
            continue;
        }
        if let Some(data) = line.strip_prefix("data:") {
            lines.push(data.trim_start());
        }
    }

    Ok(SseEvent {
        name,
        data: if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n"))
        },
    })
}

fn is_completion_event_name(name: &str) -> bool {
    matches!(
        name,
        "done" | "end" | "complete" | "completed" | "response.completed"
    )
}

fn process_sse_event(
    event: &[u8],
    label: &str,
    last_json: &mut Option<Value>,
    chat_metadata: &mut Option<Value>,
    output_text: &mut String,
    chat_content: &mut String,
) -> Result<Option<Value>> {
    let event = parse_sse_event(event, label)?;
    let named_completion = event.name.as_deref().is_some_and(is_completion_event_name);
    let data = event.data.as_deref().map(str::trim);

    if named_completion && data.map(str::is_empty).unwrap_or(true) {
        return finish_sse_state(label, last_json, chat_metadata, output_text, chat_content)
            .map(Some);
    }

    let Some(data) = data else {
        return Ok(None);
    };
    if data.is_empty() {
        return Ok(None);
    }
    if data == "[DONE]" {
        return finish_sse_state(label, last_json, chat_metadata, output_text, chat_content)
            .map(Some);
    }

    let value: Value = serde_json::from_str(data)
        .map_err(|err| GrokSearchError::Parse(format!("invalid {label} SSE JSON: {err}")))?;
    collect_stream_delta(&value, output_text, chat_content);
    accumulate_chat_metadata(chat_metadata, &value);

    if let Some(kind) = response_terminal_error_type(&value) {
        return Err(GrokSearchError::Provider(format!(
            "{label} stream ended with {kind}: {}",
            response_terminal_error_detail(&value)
        )));
    }

    if value.get("type").and_then(Value::as_str) == Some("response.completed") {
        if let Some(response) = value.get("response") {
            return Ok(Some(response.clone()));
        }
        if !output_text.is_empty() {
            return Ok(Some(
                serde_json::json!({ "output_text": output_text.clone() }),
            ));
        }
        return Ok(Some(value));
    }

    if named_completion {
        *last_json = Some(value);
        return finish_sse_state(label, last_json, chat_metadata, output_text, chat_content)
            .map(Some);
    }

    *last_json = Some(value);
    Ok(None)
}

fn finish_sse_state(
    label: &str,
    last_json: &mut Option<Value>,
    chat_metadata: &mut Option<Value>,
    output_text: &mut String,
    chat_content: &mut String,
) -> Result<Value> {
    finish_sse_json(
        label,
        last_json.take(),
        chat_metadata.take(),
        std::mem::take(output_text),
        std::mem::take(chat_content),
    )
}

fn response_terminal_error_type(value: &Value) -> Option<&str> {
    match value.get("type").and_then(Value::as_str) {
        Some("response.failed" | "response.incomplete") => {
            value.get("type").and_then(Value::as_str)
        }
        _ => None,
    }
}

fn response_terminal_error_detail(value: &Value) -> String {
    value
        .pointer("/error/message")
        .or_else(|| value.pointer("/response/error/message"))
        .or_else(|| value.get("error"))
        .map(|detail| match detail {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
        .unwrap_or_else(|| value.to_string())
}

fn accumulate_chat_metadata(acc: &mut Option<Value>, value: &Value) {
    if value.get("choices").is_none()
        && value.get("citations").is_none()
        && value.get("search_sources").is_none()
    {
        return;
    }

    if acc.is_none() {
        *acc = Some(serde_json::json!({}));
    }
    let Some(raw) = acc.as_mut().and_then(Value::as_object_mut) else {
        return;
    };

    for key in ["citations", "search_sources"] {
        if let Some(items) = value.get(key) {
            append_json_array(raw, key, items);
        }
    }

    for pointer in [
        "/choices/0/message/annotations",
        "/choices/0/message/citations",
        "/choices/0/delta/annotations",
        "/choices/0/delta/citations",
    ] {
        let Some(items) = value.pointer(pointer) else {
            continue;
        };
        let key = pointer.rsplit('/').next().unwrap_or_default();
        let choices = raw
            .entry("choices".to_string())
            .or_insert_with(|| serde_json::json!([{ "delta": {} }]));
        if choices.as_array().map(Vec::is_empty).unwrap_or(true) {
            *choices = serde_json::json!([{ "delta": {} }]);
        }
        if let Some(delta) = choices
            .pointer_mut("/0/delta")
            .and_then(Value::as_object_mut)
        {
            append_json_array(delta, key, items);
        }
    }
}

fn append_json_array(map: &mut serde_json::Map<String, Value>, key: &str, value: &Value) {
    let entry = map
        .entry(key.to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    if !entry.is_array() {
        *entry = Value::Array(Vec::new());
    }
    let Some(out) = entry.as_array_mut() else {
        return;
    };
    match value {
        Value::Array(items) => out.extend(items.iter().cloned()),
        other => out.push(other.clone()),
    }
}

fn synthesize_chat_json(
    last_json: Option<Value>,
    chat_metadata: Option<Value>,
    chat_content: String,
) -> Value {
    let mut raw = chat_metadata
        .or(last_json)
        .unwrap_or_else(|| serde_json::json!({}));
    if !raw.is_object() {
        raw = serde_json::json!({});
    }

    let message = raw
        .pointer("/choices/0/message")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let delta = raw
        .pointer("/choices/0/delta")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));

    let mut message = match message {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    if let Value::Object(delta) = delta {
        for key in ["annotations", "citations"] {
            if !message.contains_key(key) {
                if let Some(value) = delta.get(key) {
                    message.insert(key.to_string(), value.clone());
                }
            }
        }
    }
    message.insert("content".to_string(), Value::String(chat_content));

    let choice = serde_json::json!({ "message": Value::Object(message) });
    if let Some(object) = raw.as_object_mut() {
        object.insert("choices".to_string(), Value::Array(vec![choice]));
        raw
    } else {
        serde_json::json!({ "choices": [choice] })
    }
}

fn collect_stream_delta(value: &Value, output_text: &mut String, chat_content: &mut String) {
    if value.get("type").and_then(Value::as_str) == Some("response.output_text.delta") {
        if let Some(delta) = value.get("delta").and_then(Value::as_str) {
            output_text.push_str(delta);
        }
    }

    if let Some(content) = value.pointer("/choices/0/delta/content") {
        match content {
            Value::String(text) => chat_content.push_str(text),
            Value::Array(parts) => {
                for part in parts {
                    if let Some(text) = part
                        .get("text")
                        .or_else(|| part.get("content"))
                        .and_then(Value::as_str)
                    {
                        chat_content.push_str(text);
                    }
                }
            }
            _ => {}
        }
    }
}

fn finish_sse_json(
    label: &str,
    last_json: Option<Value>,
    chat_metadata: Option<Value>,
    output_text: String,
    chat_content: String,
) -> Result<Value> {
    if !output_text.is_empty() {
        return Ok(serde_json::json!({ "output_text": output_text }));
    }
    if !chat_content.is_empty() {
        return Ok(synthesize_chat_json(last_json, chat_metadata, chat_content));
    }
    if chat_metadata.is_some() {
        return Ok(synthesize_chat_json(last_json, chat_metadata, chat_content));
    }
    last_json.ok_or_else(|| {
        GrokSearchError::Parse(format!("{label} SSE stream ended without JSON data"))
    })
}
