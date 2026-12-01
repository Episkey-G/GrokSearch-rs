//! Verify optional conversation headers through the same service path as doctor.
use grok_search_rs::config::Config;
use grok_search_rs::service::SearchService;
use serde_json::json;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::time::Duration;

fn gateway(
    responses: Vec<(u16, serde_json::Value)>,
) -> (
    String,
    std::thread::JoinHandle<Vec<HashMap<String, String>>>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut requests = Vec::new();
        for (status, response) in responses {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut headers = HashMap::new();
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                let (key, value) = line.split_once(':').unwrap();
                headers.insert(key.to_ascii_lowercase(), value.trim().to_owned());
            }
            let len = headers.get("content-length").unwrap().parse().unwrap();
            reader.read_exact(&mut vec![0; len]).unwrap();
            let body = response.to_string();
            write!(stream, "HTTP/1.1 {status} Status\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            requests.push(headers);
        }
        requests
    });
    (url, server)
}

#[tokio::test]
async fn session_id_reaches_both_ai_transports_and_stays_stable() {
    for compatible in [false, true] {
        let (url, server) = gateway(vec![
            (
                200,
                json!({"output_text":"OK", "choices":[{"message":{"content":"OK"}}]})
            );
            2
        ]);
        let mut env = vec![("GROK_SEARCH_SESSION_ID", "conversation-test-123")];
        if compatible {
            env.extend([
                ("OPENAI_COMPATIBLE_API_URL", url.as_str()),
                ("OPENAI_COMPATIBLE_API_KEY", "test-key"),
            ]);
        } else {
            env.extend([
                ("GROK_SEARCH_URL", url.as_str()),
                ("GROK_SEARCH_API_KEY", "test-key"),
            ]);
        }
        let config = Config::from_env_map(env);
        assert!(!format!("{config:?}").contains("conversation-test-123"));
        assert!(!config
            .redacted_diagnostics()
            .contains("conversation-test-123"));
        let service = SearchService::new(config).unwrap();
        for _ in 0..2 {
            let report = service.doctor().await;
            assert_eq!(report["grok"]["reachable"], true);
            assert!(!report.to_string().contains("conversation-test-123"));
        }
        for headers in server.join().unwrap() {
            assert_eq!(
                headers.get("x-opencode-session").map(String::as_str),
                Some("conversation-test-123")
            );
            assert_eq!(
                headers.get("authorization").map(String::as_str),
                Some("Bearer test-key")
            );
            assert_eq!(
                headers.get("user-agent").map(String::as_str),
                Some(concat!("grok-search-rs/", env!("CARGO_PKG_VERSION")))
            );
        }
    }
}

#[test]
fn session_id_configuration_rejects_invalid_header_values_without_echoing_them() {
    for invalid in [
        "secret\r\ninjected: yes",
        "secret\n",
        "secret\tvalue",
        "秘密",
        "secret\u{7f}",
    ] {
        let config = Config::from_env_map([
            ("GROK_SEARCH_API_KEY", "key"),
            ("GROK_SEARCH_SESSION_ID", invalid),
        ]);
        let error = match SearchService::new(config) {
            Ok(_) => panic!("invalid session header accepted"),
            Err(error) => error,
        };
        assert!(matches!(
            error,
            grok_search_rs::error::GrokSearchError::InvalidParams(_)
        ));
        assert!(!error.to_string().contains(invalid));
    }
}

#[test]
fn session_id_loads_from_toml_with_env_precedence() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(
        &path,
        "grok_api_key = 'key'\ngrok_session_id = 'file-session'\n",
    )
    .unwrap();
    let config = Config::load_from([("GROK_SEARCH_CONFIG", path.to_str().unwrap())]);
    assert_eq!(config.grok_session_id.as_deref(), Some("file-session"));
    let config = Config::load_from([
        ("GROK_SEARCH_CONFIG", path.to_str().unwrap()),
        ("GROK_SEARCH_SESSION_ID", "env-session"),
    ]);
    assert_eq!(config.grok_session_id.as_deref(), Some("env-session"));
}

#[tokio::test]
async fn missing_or_blank_session_id_does_not_send_a_header() {
    let (url, server) = gateway(vec![(200, json!({"output_text":"OK"})); 2]);
    for session in [None, Some("   ")] {
        let mut env = vec![
            ("GROK_SEARCH_API_KEY", "key"),
            ("GROK_SEARCH_URL", url.as_str()),
        ];
        if let Some(session) = session {
            env.push(("GROK_SEARCH_SESSION_ID", session));
        }
        let service = SearchService::new(Config::from_env_map(env)).unwrap();
        let report = service.doctor().await;
        assert_eq!(report["grok"]["session_id_configured"], false);
    }
    for headers in server.join().unwrap() {
        assert!(!headers.contains_key("x-opencode-session"));
    }
}

#[tokio::test]
async fn session_id_echoed_in_an_upstream_error_is_redacted() {
    let session = "private-session-\"quoted\"";
    let (url, server) = gateway(vec![(400, json!({"error": session}))]);
    let config = Config::from_env_map([
        ("GROK_SEARCH_API_KEY", "key"),
        ("GROK_SEARCH_URL", url.as_str()),
        ("GROK_SEARCH_SESSION_ID", session),
    ]);
    let report = SearchService::new(config).unwrap().doctor().await;
    let detail = report["grok"]["detail"].as_str().unwrap();
    assert!(detail.contains("<REDACTED>"), "{detail}");
    assert!(!detail.contains("private-session"), "{detail}");
    assert_eq!(report["grok"]["session_id_configured"], true);
    server.join().unwrap();
}

#[tokio::test]
async fn session_id_is_preserved_through_key_rotation_and_retry() {
    for compatible in [false, true] {
        let (url, server) = gateway(vec![
            (401, json!({"error": "expired key"})),
            (503, json!({"error": "temporarily unavailable"})),
            (
                200,
                json!({"output_text":"OK", "choices":[{"message":{"content":"OK"}}]}),
            ),
        ]);
        let mut env = vec![
            ("GROK_SEARCH_SESSION_ID", "stable-conversation"),
            ("GROK_SEARCH_TIMEOUT_SECONDS", "3"),
        ];
        if compatible {
            env.extend([
                ("OPENAI_COMPATIBLE_API_URL", url.as_str()),
                ("OPENAI_COMPATIBLE_API_KEY", "first-key,second-key"),
            ]);
        } else {
            env.extend([
                ("GROK_SEARCH_URL", url.as_str()),
                ("GROK_SEARCH_API_KEY", "first-key,second-key"),
            ]);
        }
        let report = SearchService::new(Config::from_env_map(env))
            .unwrap()
            .doctor()
            .await;
        assert_eq!(report["grok"]["reachable"], true, "{report}");
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 3);
        assert_ne!(requests[0]["authorization"], requests[1]["authorization"]);
        assert_eq!(requests[1]["authorization"], requests[2]["authorization"]);
        for headers in requests {
            assert_eq!(headers["x-opencode-session"], "stable-conversation");
            assert_eq!(
                headers["user-agent"],
                concat!("grok-search-rs/", env!("CARGO_PKG_VERSION"))
            );
        }
    }
}
