use crate::adapters::sources::{dedupe_sources, extract_inline_bracket_citations, rank_used_first};
use crate::error::{GrokSearchError, Result};
use crate::model::search::SearchResponse;
use crate::model::source::Source;
use serde_json::Value;

const PROVIDER_LABEL: &str = "openai_compatible";

/// Parse an OpenAI-style chat-completions response. Source extraction runs
/// four paths in priority order, de-dupes by URL preserving order, then labels
/// and ranks the cited URLs (paths 1 and 4) first:
///
///   1. `choices[0].message.annotations[].url_citation` — OpenAI standard
///   2. `choices[0].message.citations` and top-level `citations` —
///      Perplexity / various OpenAI-compat gateways
///   3. top-level `search_sources` — marybrown-style auto-search gateways
///   4. inline `[[n]](url)` markers in the content text — last-resort fallback
pub fn parse_chat_completions(raw: &Value) -> Result<SearchResponse> {
    let content = raw
        .pointer("/choices/0/message/content")
        .map(extract_content_text)
        .unwrap_or_default()
        .trim()
        .to_string();

    let mut sources: Vec<Source> = Vec::new();
    let mut cited: Vec<Source> = Vec::new();

    // path 1: message.annotations
    if let Some(anns) = raw.pointer("/choices/0/message/annotations") {
        collect_sources_from_value(anns, &mut sources);
        // Array or a lone object, like `collect_sources_from_value`.
        let anns = anns
            .as_array()
            .map_or(std::slice::from_ref(anns), Vec::as_slice);
        for ann in anns {
            if cites_answer_text(ann) {
                collect_one(ann, &mut cited);
            }
        }
    }

    // path 2a: message.citations
    if let Some(cits) = raw.pointer("/choices/0/message/citations") {
        collect_sources_from_value(cits, &mut sources);
    }
    // path 2b: top-level citations
    if let Some(cits) = raw.get("citations") {
        collect_sources_from_value(cits, &mut sources);
    }

    // path 3: top-level search_sources
    if let Some(ss) = raw.get("search_sources") {
        collect_sources_from_value(ss, &mut sources);
    }

    // path 4: inline [[n]](url) in the content — also the ranking signal, so
    // the cited URLs lead auto-search `search_sources` lists
    let mut inline = Vec::new();
    extract_inline_bracket_citations(&content, PROVIDER_LABEL, &mut inline);
    sources.extend(inline.iter().cloned());
    cited.extend(inline);

    dedupe_sources(&mut sources);
    rank_used_first(&mut sources, &cited, &[]);

    if content.is_empty() && sources.is_empty() {
        if raw
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
            == Some("tool_calls")
        {
            let names: Vec<&str> = raw
                .pointer("/choices/0/message/tool_calls")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|call| call.get("type").and_then(Value::as_str) == Some("function"))
                .filter_map(|call| call.pointer("/function/name").and_then(Value::as_str))
                .filter(|name| matches!(*name, "web_search" | "plugin_web_search" | "search_web"))
                .collect();
            if !names.is_empty() {
                return Err(GrokSearchError::ClientSearchToolRequired(names.join(", ")));
            }
        }
        return Err(GrokSearchError::Parse(
            "chat/completions response is empty and has no sources".to_string(),
        ));
    }

    Ok(SearchResponse { content, sources })
}

/// OpenAI emits `url_citation` annotations for what the answer cites. A
/// zero-width (0..0) span is the shape xAI uses to list sources its search
/// merely encountered, so it is no evidence of use; an annotation without
/// indices has no span to check and counts as cited.
fn cites_answer_text(annotation: &Value) -> bool {
    let citation = annotation.get("url_citation").unwrap_or(annotation);
    let index = |key| citation.get(key).and_then(Value::as_u64);
    match (index("start_index"), index("end_index")) {
        (Some(start), Some(end)) => end > start,
        _ => true,
    }
}

fn collect_sources_from_value(value: &Value, out: &mut Vec<Source>) {
    match value {
        Value::Array(items) => {
            for item in items {
                collect_one(item, out);
            }
        }
        Value::Object(_) => collect_one(value, out),
        _ => {}
    }
}

/// Reduce a `message.content` value to a plain string. OpenAI now returns
/// content either as `String` (legacy) or as an array of typed parts
/// (`[{type:"text", text:"..."}, {type:"output_text", text:"..."}]`). Concat
/// every textual chunk so structured responses don't get treated as empty.
fn extract_content_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(parts) => {
            let mut buf = String::new();
            for part in parts {
                match part {
                    Value::String(s) => {
                        if !buf.is_empty() {
                            buf.push('\n');
                        }
                        buf.push_str(s);
                    }
                    Value::Object(_) => {
                        if let Some(t) = part
                            .get("text")
                            .or_else(|| part.get("content"))
                            .or_else(|| part.get("value"))
                            .and_then(Value::as_str)
                        {
                            if !buf.is_empty() {
                                buf.push('\n');
                            }
                            buf.push_str(t);
                        }
                    }
                    _ => {}
                }
            }
            buf
        }
        Value::Object(_) => value
            .get("text")
            .or_else(|| value.get("content"))
            .or_else(|| value.get("value"))
            .and_then(Value::as_str)
            .map(|s| s.to_string())
            .unwrap_or_default(),
        _ => String::new(),
    }
}

fn collect_one(item: &Value, out: &mut Vec<Source>) {
    if let Some(url) = item.as_str() {
        if url.starts_with("http://") || url.starts_with("https://") {
            out.push(Source::new(url, PROVIDER_LABEL));
        }
        return;
    }
    // OpenAI standard annotation: { type:"url_citation", url_citation:{url,title,...} }
    // Unwrap one level so the rest of this fn treats the nested object as the source.
    let item = item.get("url_citation").unwrap_or(item);
    let Some(url) = item
        .get("url")
        .or_else(|| item.get("uri"))
        .or_else(|| item.get("href"))
        .or_else(|| item.get("link"))
        .and_then(Value::as_str)
    else {
        return;
    };
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return;
    }
    let mut source = Source::new(url, PROVIDER_LABEL);
    if let Some(t) = item
        .get("title")
        .or_else(|| item.get("name"))
        .and_then(Value::as_str)
    {
        source = source.with_title(t);
    }
    if let Some(d) = item
        .get("description")
        .or_else(|| item.get("snippet"))
        .or_else(|| item.get("content"))
        .and_then(Value::as_str)
    {
        source = source.with_description(d);
    }
    if let Some(p) = item
        .get("published_date")
        .or_else(|| item.get("publishedDate"))
        .and_then(Value::as_str)
    {
        source = source.with_published_date(p);
    }
    out.push(source);
}
