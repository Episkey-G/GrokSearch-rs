use grok_search_rs::model::search::{ContentBlock, SearchMessage, SearchRequest, SearchTool};
use grok_search_rs::providers::{
    grok::GrokResponsesProvider, openai_compatible::OpenAICompatProvider,
};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Minimal scripted HTTP/1.1 server: serves one canned response per expected
/// request, records each request's Authorization header, then exits.
/// Responses close the connection so reqwest never tries to reuse it.
fn spawn_mock_server(responses: Vec<(u16, &'static str)>) -> (String, Arc<Mutex<Vec<String>>>) {
    spawn_script(
        responses
            .into_iter()
            .map(|(status, body)| (status, body.to_string(), String::new(), Duration::ZERO))
            .collect(),
    )
}

fn spawn_script(
    responses: Vec<(u16, String, String, Duration)>,
) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    let base = format!("http://{}", listener.local_addr().expect("local addr"));
    let seen_auth = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&seen_auth);

    std::thread::spawn(move || {
        for (status, body, extra_headers, delay) in responses {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("set read timeout");

            // Read headers, then the Content-Length body so the client has
            // fully written the request before we respond.
            let mut raw = Vec::new();
            let mut buf = [0u8; 1024];
            let header_end = loop {
                let n = stream.read(&mut buf).expect("read request");
                if n == 0 {
                    break raw.len();
                }
                raw.extend_from_slice(&buf[..n]);
                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
            };
            let head = String::from_utf8_lossy(&raw[..header_end]).to_string();
            let content_length = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())?
                })
                .unwrap_or(0);
            while raw.len() < header_end + content_length {
                let n = stream.read(&mut buf).expect("read body");
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
            }

            let auth = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("authorization")
                        .then(|| value.trim().to_string())
                })
                .unwrap_or_default();
            seen.lock().expect("auth log lock").push(auth);

            let reason = match status {
                200 => "OK",
                429 => "Too Many Requests",
                432 => "Plan Limit Exceeded",
                500 => "Internal Server Error",
                _ => "Mock",
            };
            std::thread::sleep(delay);
            let response = format!(
                "HTTP/1.1 {status} {reason}\r\n{extra_headers}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).ok();
        }
    });

    (base, seen_auth)
}

const GROK_OK: &str = r#"{"output_text":"answer", "citations":["https://example.com"]}"#;
const CHAT_OK: &str =
    r#"{"choices":[{"message":{"content":"answer"}}],"citations":["https://example.com"]}"#;
fn request() -> SearchRequest {
    SearchRequest {
        model: "grok-test".into(),
        system: None,
        messages: vec![SearchMessage {
            role: "user".into(),
            content: vec![ContentBlock::text("query")],
        }],
        tools: vec![SearchTool::web_search()],
        reasoning_effort: None,
    }
}

#[tokio::test]
async fn both_ai_transports_rotate_on_auth_failure() {
    for chat in [false, true] {
        let (base, log) = spawn_mock_server(vec![
            (401, "{}"),
            (200, if chat { CHAT_OK } else { GROK_OK }),
        ]);
        let result = if chat {
            OpenAICompatProvider::new(
                base,
                "key-a,key-b",
                "grok-test",
                true,
                Duration::from_secs(3),
            )
            .search(&request())
            .await
        } else {
            GrokResponsesProvider::new(base, "key-a,key-b", true, false, Duration::from_secs(3))
                .search(&request())
                .await
        };
        assert!(result.is_ok(), "rotation should succeed: {result:?}");
        let mut seen = log.lock().unwrap().clone();
        seen.sort();
        assert_eq!(seen, ["Bearer key-a", "Bearer key-b"]);
    }
}

#[tokio::test]
async fn both_ai_transports_retry_service_unavailable_without_changing_key() {
    for chat in [false, true] {
        let (base, log) = spawn_mock_server(vec![
            (503, "{}"),
            (200, if chat { CHAT_OK } else { GROK_OK }),
        ]);
        let result = if chat {
            OpenAICompatProvider::new(
                base,
                "key-a,key-b",
                "grok-test",
                true,
                Duration::from_secs(3),
            )
            .search(&request())
            .await
        } else {
            GrokResponsesProvider::new(base, "key-a,key-b", true, false, Duration::from_secs(3))
                .search(&request())
                .await
        };
        assert!(result.is_ok(), "retry should succeed: {result:?}");
        let seen = log.lock().unwrap().clone();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0], seen[1], "503 must retry the same key");
    }
}

#[tokio::test]
async fn retries_stop_after_two_and_auth_failure_never_retries_a_single_key() {
    for (status, expected) in [(429, 3), (503, 3), (401, 1), (403, 1), (400, 1)] {
        let (base, log) = spawn_mock_server(vec![(status, "{}  "); expected]);
        let error =
            GrokResponsesProvider::new(base, "only-key", true, false, Duration::from_secs(3))
                .search(&request())
                .await
                .unwrap_err();
        assert!(error.to_string().contains(&status.to_string()), "{error}");
        assert_eq!(log.lock().unwrap().len(), expected);
    }
}

#[tokio::test]
async fn retry_after_beyond_deadline_returns_immediately_for_seconds_and_http_date() {
    for value in [
        "60".to_string(),
        httpdate::fmt_http_date(std::time::SystemTime::now() + Duration::from_secs(60)),
    ] {
        let (base, log) = spawn_script(vec![(
            429,
            "{}".into(),
            format!("Retry-After: {value}\r\n"),
            Duration::ZERO,
        )]);
        let provider =
            GrokResponsesProvider::new(base, "only-key", true, false, Duration::from_secs(2));
        let start = std::time::Instant::now();
        let error = provider.search(&request()).await.unwrap_err();
        assert!(error.to_string().contains("429"));
        assert!(start.elapsed() < Duration::from_millis(500));
        assert_eq!(log.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn upstream_timeout_retries_same_key_within_shared_deadline() {
    let (base, log) = spawn_script(vec![
        (
            200,
            GROK_OK.into(),
            String::new(),
            Duration::from_millis(100),
        ),
        (200, GROK_OK.into(), String::new(), Duration::ZERO),
    ]);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(50))
        .build()
        .unwrap();
    let provider = GrokResponsesProvider::with_client(client, base, "key-a,key-b", true, false);
    provider
        .search_with_deadline(
            &request(),
            tokio::time::Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap();
    let seen = log.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0], seen[1]);
}

#[tokio::test]
async fn all_key_failures_preserve_last_status_but_redact_every_configured_key() {
    let body = r#"{"error":"bad key-a-secret and key-b-secret"}"#;
    let (base, log) = spawn_mock_server(vec![(401, body), (403, body)]);
    let error = GrokResponsesProvider::new(
        base,
        "key-a-secret,key-b-secret",
        true,
        false,
        Duration::from_secs(2),
    )
    .search(&request())
    .await
    .unwrap_err()
    .to_string();
    assert!(error.contains("403"));
    assert!(
        !error.contains("key-a-secret") && !error.contains("key-b-secret"),
        "{error}"
    );
    assert_eq!(log.lock().unwrap().len(), 2);
}

struct OAuthLikeCredential;
#[async_trait::async_trait]
impl grok_search_rs::credentials::CredentialProvider for OAuthLikeCredential {
    async fn bearer_token(&self) -> grok_search_rs::error::Result<String> {
        Ok("oauth-token".into())
    }
    fn label(&self) -> &'static str {
        "oauth"
    }
}

#[tokio::test]
async fn oauth_credentials_keep_single_attempt_behavior() {
    let (base, log) = spawn_mock_server(vec![(429, "{}")]);
    let provider = GrokResponsesProvider::with_credential_client(
        reqwest::Client::new(),
        base,
        Arc::new(OAuthLikeCredential),
        true,
        false,
    );
    assert!(provider.search(&request()).await.is_err());
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn malformed_success_does_not_retry() {
    let (base, log) = spawn_mock_server(vec![(200, "not JSON")]);
    assert!(
        GrokResponsesProvider::new(base, "key-a,key-b", true, false, Duration::from_secs(2))
            .search(&request())
            .await
            .is_err()
    );
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn retry_budget_does_not_reset_after_key_rotation() {
    let (base, log) = spawn_mock_server(vec![(503, "{}"), (401, "{}"), (503, "{}"), (503, "{}")]);
    let error =
        GrokResponsesProvider::new(base, "key-a,key-b", true, false, Duration::from_secs(3))
            .search(&request())
            .await
            .unwrap_err();
    assert!(error.to_string().contains("503"));
    let seen = log.lock().unwrap();
    assert_eq!(
        seen.len(),
        4,
        "one initial + one key failover + two global retries"
    );
    assert_eq!(seen[0], seen[1]);
    assert_ne!(seen[1], seen[2]);
    assert_eq!(seen[2], seen[3]);
}

#[tokio::test]
async fn both_ai_transports_rotate_on_forbidden_and_rate_limit() {
    for status in [403, 429] {
        for chat in [false, true] {
            let (base, log) = spawn_mock_server(vec![
                (status, "{}"),
                (200, if chat { CHAT_OK } else { GROK_OK }),
            ]);
            let result = if chat {
                OpenAICompatProvider::new(
                    base,
                    "key-a,key-b",
                    "grok-test",
                    true,
                    Duration::from_secs(2),
                )
                .search(&request())
                .await
            } else {
                GrokResponsesProvider::new(base, "key-a,key-b", true, false, Duration::from_secs(2))
                    .search(&request())
                    .await
            };
            assert!(result.is_ok(), "{result:?}");
            let seen = log.lock().unwrap();
            assert_eq!(seen.len(), 2);
            assert_ne!(seen[0], seen[1]);
        }
    }
}

#[tokio::test]
async fn client_tool_request_is_diagnosed_without_another_http_request() {
    let body = r#"{"choices":[{"finish_reason":"tool_calls","message":{"content":null,"tool_calls":[{"type":"function","function":{"name":"plugin_web_search","arguments":"{}"}}]}}]}"#;
    let (base, log) = spawn_mock_server(vec![(200, body)]);
    let error =
        OpenAICompatProvider::new(base, "key-a,key-b", "model", true, Duration::from_secs(1))
            .search(&request())
            .await
            .unwrap_err();
    assert!(matches!(
        error,
        grok_search_rs::error::GrokSearchError::ClientSearchToolRequired(_)
    ));
    assert_eq!(log.lock().unwrap().len(), 1);
}
