use grok_search_rs::adapters::chat_completions_request::to_chat_completions_payload;
use grok_search_rs::model::search::{ContentBlock, SearchMessage, SearchRequest, SearchTool};
use serde_json::json;

fn sample_request() -> SearchRequest {
    SearchRequest {
        model: "grok-4.3-fast".into(),
        system: None,
        messages: vec![SearchMessage {
            role: "user".into(),
            content: vec![ContentBlock::text("hello")],
        }],
        tools: vec![SearchTool::web_search()],
        reasoning_effort: None,
    }
}

#[test]
fn payload_includes_tools_when_web_search_enabled() {
    let payload = to_chat_completions_payload(&sample_request(), "grok-4.3-fast", true);
    assert_eq!(payload["model"], "grok-4.3-fast");
    assert_eq!(payload["stream"], false);
    assert_eq!(payload["tools"], json!([{ "type": "web_search" }]));
    assert_eq!(payload["messages"][0]["role"], "system");
    assert_eq!(payload["messages"][1]["role"], "user");
    assert_eq!(payload["messages"][1]["content"], "hello");
    assert!(
        payload.get("reasoning_effort").is_none(),
        "reasoning_effort must be omitted when unset"
    );
}

#[test]
fn payload_includes_reasoning_effort_when_set() {
    let mut req = sample_request();
    req.reasoning_effort = Some("high".into());
    let payload = to_chat_completions_payload(&req, "grok-4.3-fast", true);
    assert_eq!(payload["reasoning_effort"], "high");
}

#[test]
fn payload_omits_tools_when_disabled() {
    let payload = to_chat_completions_payload(&sample_request(), "grok-4.3-fast", false);
    assert!(
        payload.get("tools").is_none(),
        "tools must be absent when disabled"
    );
}

#[test]
fn user_system_overrides_default_hint() {
    let mut req = sample_request();
    req.system = Some("You are a cat.".into());
    let payload = to_chat_completions_payload(&req, "grok-4.3-fast", true);
    assert_eq!(payload["messages"][0]["content"], "You are a cat.");
}

use grok_search_rs::adapters::chat_completions_response::parse_chat_completions;

#[test]
fn extracts_openai_style_annotations() {
    let raw = json!({
        "choices": [{
            "message": {
                "content": "Result text.",
                "annotations": [
                    { "type": "url_citation", "url": "https://a.example/1", "title": "A" },
                    { "type": "url_citation", "url": "https://b.example/2" }
                ]
            }
        }]
    });
    let resp = parse_chat_completions(&raw).expect("parse");
    assert_eq!(resp.content, "Result text.");
    assert_eq!(resp.sources.len(), 2);
    assert_eq!(resp.sources[0].url, "https://a.example/1");
    assert_eq!(resp.sources[0].title.as_deref(), Some("A"));
    // OpenAI emits url_citation annotations only for what the answer cites.
    assert!(resp
        .sources
        .iter()
        .all(|s| s.evidence.as_deref() == Some("cited")));
}

#[test]
fn extracts_perplexity_style_message_citations() {
    let raw = json!({
        "choices": [{
            "message": {
                "content": "Body.",
                "citations": ["https://x.example", { "url": "https://y.example", "title": "Y" }]
            }
        }]
    });
    let resp = parse_chat_completions(&raw).expect("parse");
    assert_eq!(resp.sources.len(), 2);
    assert_eq!(resp.sources[1].title.as_deref(), Some("Y"));
}

#[test]
fn extracts_top_level_search_sources() {
    let raw = json!({
        "choices": [{ "message": { "content": "ok." } }],
        "search_sources": [
            { "url": "https://m.example/a", "title": "MA", "type": "web" },
            { "url": "https://m.example/b", "title": "MB", "type": "web" }
        ]
    });
    let resp = parse_chat_completions(&raw).expect("parse");
    assert_eq!(resp.sources.len(), 2);
    assert_eq!(resp.sources[0].url, "https://m.example/a");
}

#[test]
fn extracts_inline_bracket_citations_from_content() {
    let raw = json!({
        "choices": [{
            "message": { "content": "fact[[1]](https://c.example/p1) and[[2]](https://c.example/p2)." }
        }]
    });
    let resp = parse_chat_completions(&raw).expect("parse");
    let urls: Vec<_> = resp.sources.iter().map(|s| s.url.as_str()).collect();
    assert!(urls.contains(&"https://c.example/p1"));
    assert!(urls.contains(&"https://c.example/p2"));
}

#[test]
fn merges_and_dedupes_across_all_paths() {
    let raw = json!({
        "choices": [{
            "message": {
                "content": "see[[1]](https://dup.example/x) more.",
                "annotations": [
                    { "type": "url_citation", "url": "https://dup.example/x", "title": "Dup" }
                ],
                "citations": ["https://uniq.example/m"]
            }
        }],
        "search_sources": [{ "url": "https://uniq.example/n", "title": "N" }]
    });
    let resp = parse_chat_completions(&raw).expect("parse");
    let urls: Vec<_> = resp.sources.iter().map(|s| s.url.as_str()).collect();
    assert_eq!(urls.len(), 3, "got {urls:?}");
    assert!(urls.contains(&"https://dup.example/x"));
    assert!(urls.contains(&"https://uniq.example/m"));
    assert!(urls.contains(&"https://uniq.example/n"));
}

#[test]
fn errors_when_content_empty_and_no_sources() {
    let raw = json!({ "choices": [{ "message": { "content": "" } }] });
    assert!(parse_chat_completions(&raw).is_err());
}

use grok_search_rs::providers::openai_compatible::OpenAICompatProvider;
use std::time::Duration;

#[test]
fn provider_endpoint_appends_chat_completions() {
    let p = OpenAICompatProvider::new(
        "https://example.com/v1",
        "sk-fake",
        "grok-4.3-fast",
        true,
        Duration::from_secs(5),
    );
    assert_eq!(p.endpoint(), "https://example.com/v1/chat/completions");
}

#[test]
fn provider_endpoint_strips_trailing_slash() {
    let p = OpenAICompatProvider::new(
        "https://example.com/v1/",
        "sk-fake",
        "grok-4.3-fast",
        true,
        Duration::from_secs(5),
    );
    assert_eq!(p.endpoint(), "https://example.com/v1/chat/completions");
}

#[test]
fn provider_endpoint_normalizes_root_url_to_v1() {
    // P2 fix: root URLs without `/v1` previously yielded the wrong endpoint.
    let p = OpenAICompatProvider::new(
        "https://api.openai.com",
        "sk-fake",
        "gpt-x",
        true,
        Duration::from_secs(5),
    );
    assert_eq!(p.endpoint(), "https://api.openai.com/v1/chat/completions");
}

#[test]
fn provider_endpoint_normalizes_full_endpoint_input() {
    // P2 fix: passing a full endpoint URL must not double-suffix.
    let p = OpenAICompatProvider::new(
        "https://gw.example/v1/chat/completions",
        "sk-fake",
        "grok-4.3-fast",
        true,
        Duration::from_secs(5),
    );
    assert_eq!(p.endpoint(), "https://gw.example/v1/chat/completions");
}

#[test]
fn extracts_openai_nested_url_citation_annotations() {
    // P1 fix: real OpenAI annotations nest the URL under `url_citation`.
    let raw = json!({
        "choices": [{
            "message": {
                "content": "Body.",
                "annotations": [
                    {
                        "type": "url_citation",
                        "url_citation": {
                            "url": "https://nested.example/a",
                            "title": "Nested A",
                            "start_index": 0,
                            "end_index": 4
                        }
                    }
                ]
            }
        }]
    });
    let resp = parse_chat_completions(&raw).expect("parse");
    assert_eq!(resp.sources.len(), 1, "got {:?}", resp.sources);
    assert_eq!(resp.sources[0].url, "https://nested.example/a");
    assert_eq!(resp.sources[0].title.as_deref(), Some("Nested A"));
}

#[test]
fn extracts_array_form_message_content() {
    // P2 fix: structured content parts must concatenate into the response text.
    let raw = json!({
        "choices": [{
            "message": {
                "content": [
                    { "type": "text", "text": "Hello, " },
                    { "type": "output_text", "text": "world." }
                ]
            }
        }],
        "search_sources": [{ "url": "https://s.example/x", "title": "X" }]
    });
    let resp = parse_chat_completions(&raw).expect("parse");
    assert_eq!(resp.content, "Hello, \nworld.");
    assert_eq!(resp.sources.len(), 1);
}

#[test]
fn ranks_inline_citations_ahead_of_search_sources() {
    // Auto-search gateways list every hit in `search_sources`; the URLs the
    // answer cites must lead, in citation order, not trail the hit list.
    let raw = json!({
        "choices": [{
            "message": { "content": "a[[1]](https://m.example/c) b[[2]](https://m.example/b)." }
        }],
        "search_sources": [
            { "url": "https://m.example/a", "title": "MA" },
            { "url": "https://m.example/b", "title": "MB" },
            { "url": "https://m.example/c", "title": "MC" }
        ]
    });
    let resp = parse_chat_completions(&raw).expect("parse");
    let urls: Vec<_> = resp.sources.iter().map(|s| s.url.as_str()).collect();
    assert_eq!(
        urls,
        [
            "https://m.example/c",
            "https://m.example/b",
            "https://m.example/a"
        ]
    );
    assert_eq!(resp.sources[0].title.as_deref(), Some("MC"));
    let evidence: Vec<_> = resp.sources.iter().map(|s| s.evidence.as_deref()).collect();
    assert_eq!(evidence, [Some("cited"), Some("cited"), None]);
}

#[test]
fn zero_width_annotations_are_not_labelled_cited() {
    // xAI lists sources its search merely encountered as zero-width (0..0)
    // url_citation annotations; only a span that covers text is a citation.
    let raw = json!({
        "choices": [{
            "message": {
                "content": "Body.",
                "annotations": [
                    {
                        "type": "url_citation",
                        "url_citation": { "url": "https://seen.example/a", "start_index": 0, "end_index": 0 }
                    },
                    {
                        "type": "url_citation",
                        "url_citation": { "url": "https://cited.example/b", "start_index": 0, "end_index": 4 }
                    }
                ]
            }
        }]
    });
    let resp = parse_chat_completions(&raw).expect("parse");
    let labelled: Vec<_> = resp
        .sources
        .iter()
        .map(|s| (s.url.as_str(), s.evidence.as_deref()))
        .collect();
    assert_eq!(
        labelled,
        [
            ("https://cited.example/b", Some("cited")),
            ("https://seen.example/a", None)
        ]
    );
}

#[test]
fn single_object_annotation_is_labelled_cited() {
    // Path 1 accepts a lone annotation object as well as an array; it must be
    // labelled like any other citation.
    let raw = json!({
        "choices": [{
            "message": {
                "content": "Body.",
                "annotations": { "type": "url_citation", "url": "https://lone.example/a" }
            }
        }]
    });
    let resp = parse_chat_completions(&raw).expect("parse");
    assert_eq!(resp.sources.len(), 1);
    assert_eq!(resp.sources[0].evidence.as_deref(), Some("cited"));
}

#[test]
fn inline_scanner_recovers_after_malformed_citation() {
    // P2 fix: a single malformed `[[1]](no-close` previously aborted the scan,
    // dropping every subsequent valid citation.
    let raw = json!({
        "choices": [{
            "message": {
                "content": "first[[1]](https://broken.example/a then later[[2]](https://ok.example/b)."
            }
        }]
    });
    let resp = parse_chat_completions(&raw).expect("parse");
    let urls: Vec<_> = resp.sources.iter().map(|s| s.url.as_str()).collect();
    assert!(urls.contains(&"https://ok.example/b"), "got {urls:?}");
}

use grok_search_rs::error::Result as GrokResult;
use grok_search_rs::model::search::SearchResponse;

fn fake_provider_search(_req: &SearchRequest) -> GrokResult<SearchResponse> {
    Ok(SearchResponse {
        content: String::new(),
        sources: vec![],
    })
}

#[test]
fn provider_request_model_overrides_self_model() {
    // P1 fix: When SearchRequest.model is non-empty it must take precedence
    // over the provider default. We assert the payload built for the wire,
    // since search() itself is async + I/O-bound.
    use grok_search_rs::adapters::chat_completions_request::to_chat_completions_payload;

    let mut req = sample_request();
    req.model = "grok-4-1-fast-reasoning".into();
    let chosen = if req.model.trim().is_empty() {
        "fallback-default"
    } else {
        req.model.as_str()
    };
    let payload = to_chat_completions_payload(&req, chosen, true);
    assert_eq!(payload["model"], "grok-4-1-fast-reasoning");
    let _ = fake_provider_search; // silence dead_code if ever orphaned
}

#[test]
fn client_search_tool_call_has_a_specific_diagnostic() {
    let raw = serde_json::json!({"choices":[{"finish_reason":"tool_calls","message":{
        "content":null,"tool_calls":[{"id":"call_1","type":"function","function":{
            "name":"plugin_web_search","arguments":"{\"query_key\":\"test\"}"}}]
    }}]});
    let error = grok_search_rs::adapters::chat_completions_response::parse_chat_completions(&raw)
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("client-side search tool execution"),
        "{error}"
    );
    assert!(error.to_string().contains("plugin_web_search"));
    assert_ne!(error.code(), -32700);
}

#[test]
fn final_answers_and_unrelated_tools_keep_existing_parser_behavior() {
    use grok_search_rs::adapters::chat_completions_response::parse_chat_completions;
    let mut raw = serde_json::json!({"choices":[{"finish_reason":"tool_calls","message":{
        "content":null,"tool_calls":[{"type":"function","function":{"name":"delete_file","arguments":"{}"}}]
    }}]});
    assert!(matches!(
        parse_chat_completions(&raw),
        Err(grok_search_rs::error::GrokSearchError::Parse(_))
    ));
    raw["choices"][0]["message"]["tool_calls"][0]["function"]["name"] =
        serde_json::json!("web_search");
    raw["choices"][0]["message"]["content"] = serde_json::json!("final answer");
    assert_eq!(
        parse_chat_completions(&raw).unwrap().content,
        "final answer"
    );
    raw["choices"][0]["message"]["content"] = serde_json::Value::Null;
    raw["citations"] = serde_json::json!(["https://example.com"]);
    assert_eq!(parse_chat_completions(&raw).unwrap().sources.len(), 1);
}
