//! Context requests through the public provider against an actual local HTTP gateway.
use grok_search_rs::config::Config;
use grok_search_rs::providers::context::ContextProvider;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::time::Duration;

fn gateway(status: u16, response: Value) -> (String, std::thread::JoinHandle<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind gateway");
    let base = format!("http://{}/gateway", listener.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("request");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(&mut stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let mut authorization = String::new();
        let mut length = 0;
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).unwrap();
            if header == "\r\n" {
                break;
            }
            if let Some((name, value)) = header.split_once(':') {
                if name.eq_ignore_ascii_case("authorization") {
                    authorization = value.trim().to_string();
                }
                if name.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse::<usize>().unwrap();
                }
            }
        }
        let mut bytes = vec![0; length];
        reader.read_exact(&mut bytes).unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        let response = response.to_string();
        write!(stream,"HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
        json!({"line":line.trim(),"authorization":authorization,"body":body})
    });
    (base, handle)
}

fn provider(base: &str, key: &str) -> ContextProvider {
    let config =
        Config::from_env_map([("CONTEXT_DEV_API_URL", base), ("CONTEXT_DEV_API_KEY", key)]);
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    ContextProvider::with_client(
        client,
        config.context_api_url,
        config.context_api_key.unwrap(),
    )
}

#[tokio::test]
async fn search_uses_highlights_and_normalized_versioned_gateway() {
    for suffix in ["", "/v1", "/v1/"] {
        let (base, server) = gateway(
            200,
            json!({"results":[
              {"url":"https://example.com","title":"Example","description":"basic","highlights":{"code":"SUCCESS","highlights":["Relevant passage","Second passage"]}},
              {"url":"https://example.org","description":"description only","highlights":{"code":"ERROR","message":"unsafe upstream detail"}},
              {"url":"file:///tmp/unsafe"}
            ]}),
        );
        let result = provider(&format!("{base}{suffix}"), "synthetic-key")
            .search("question", 3)
            .await
            .unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(
            result[0].description.as_deref(),
            Some("Relevant passage\nSecond passage")
        );
        assert_eq!(result[1].description.as_deref(), Some("description only"));
        assert_eq!(result[0].provider, "context");
        let request = server.join().unwrap();
        assert_eq!(request["line"], "POST /gateway/v1/web/search HTTP/1.1");
        assert_eq!(request["authorization"], "Bearer synthetic-key");
        assert_eq!(
            request["body"],
            json!({"query":"question","numResults":3,"highlightsOptions":{"enabled":true}})
        );
    }
}

#[tokio::test]
async fn scrape_reads_only_successful_markdown() {
    let (base, server) = gateway(
        200,
        json!({"url":"https://example.com","markdown":{"requested":true,"success":true,"data":"# Example"},"metadata":{"title":"Example"}}),
    );
    let page = provider(&base, "synthetic-key")
        .scrape("https://example.com")
        .await
        .unwrap();
    assert_eq!(page.content, "# Example");
    assert_eq!(page.title.as_deref(), Some("Example"));
    let request = server.join().unwrap();
    assert_eq!(request["line"], "POST /gateway/v1/web/scrape HTTP/1.1");
    assert_eq!(
        request["body"],
        json!({"url":"https://example.com","formats":{"markdown":true}})
    );
    for response in [
        json!({"markdown":{"success":false,"data":"unsafe"}}),
        json!({"markdown":{"success":true,"data":" "}}),
        json!({"isPartial":true,"markdown":{"success":true,"data":"partial"}}),
    ] {
        let (base, server) = gateway(200, response);
        assert!(provider(&base, "synthetic-key")
            .scrape("https://example.com")
            .await
            .is_err());
        server.join().unwrap();
    }
}

#[tokio::test]
async fn failure_payloads_cannot_echo_raw_or_escaped_credentials() {
    let key = "synthetic-quote-\"-key";
    for status in [401, 402, 429, 500] {
        let (base, server) = gateway(
            status,
            json!({"message":key,"escaped":serde_json::to_string(key).unwrap()}),
        );
        let error = provider(&base, key)
            .search("question", 1)
            .await
            .unwrap_err();
        let text = format!("{error:?} {error}");
        assert!(!text.contains(key));
        assert!(!text.contains("synthetic-quote"));
        assert!(!text.contains("escaped"));
        assert!(text.contains(&status.to_string()));
        server.join().unwrap();
    }
}

#[tokio::test]
async fn malformed_and_partial_search_are_not_complete_successes() {
    for response in [
        json!({"results":[],"partial":true}),
        json!({"results":"invalid"}),
        json!({"error":"synthetic-key"}),
        json!({"results":[],"partial":"invalid"}),
    ] {
        let (base, server) = gateway(200, response);
        assert!(provider(&base, "synthetic-key")
            .search("question", 1)
            .await
            .is_err());
        server.join().unwrap();
    }
    let (base, server) = gateway(200, json!({"results":[],"partial":false}));
    assert!(provider(&base, "synthetic-key")
        .search("question", 1)
        .await
        .unwrap()
        .is_empty());
    server.join().unwrap();
}

#[tokio::test]
async fn invalid_input_fails_without_contacting_gateway() {
    let p = provider("http://127.0.0.1:1", "synthetic-key");
    assert!(p.search("question", 0).await.unwrap().is_empty());
    assert!(p.search("", 1).await.is_err());
    assert!(p.search(&"q".repeat(501), 1).await.is_err());
    assert!(p.scrape("file:///tmp/unsafe").await.is_err());
}
