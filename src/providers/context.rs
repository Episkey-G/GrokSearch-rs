use crate::error::{GrokSearchError, Result};
use crate::model::source::{FetchedPage, Source};
use crate::providers::http::post_json_with_status;
use reqwest::Client;
use serde_json::{json, Value};

#[derive(Clone)]
pub struct ContextProvider {
    client: Client,
    api_url: String,
    api_key: String,
}

impl ContextProvider {
    pub fn with_client(
        client: Client,
        api_url: impl Into<String>,
        api_key: impl Into<String>,
    ) -> Self {
        Self {
            client,
            api_url: api_url.into().trim_end_matches('/').to_string(),
            api_key: api_key.into(),
        }
    }

    pub async fn search(&self, query: &str, max_results: usize) -> Result<Vec<Source>> {
        if max_results == 0 {
            return Ok(Vec::new());
        }
        if query.trim().is_empty() || query.chars().count() > 500 {
            return Err(GrokSearchError::InvalidParams(
                "Context.dev query must contain 1–500 characters".into(),
            ));
        }
        let limit = max_results.min(100);
        let raw = self
            .post(
                "search",
                &json!({"query":query,"numResults":limit,"highlightsOptions":{"enabled":true}}),
            )
            .await?;
        complete(&raw, "partial")?;
        let results = raw
            .get("results")
            .and_then(Value::as_array)
            .ok_or_else(|| GrokSearchError::Parse("invalid Context.dev search results".into()))?;
        Ok(results
            .iter()
            .filter_map(|item| {
                let url = item
                    .get("url")
                    .and_then(Value::as_str)
                    .filter(|value| http_url(value))?;
                let mut source = Source::new(url, "context");
                if let Some(title) = item.get("title").and_then(Value::as_str) {
                    source = source.with_title(title);
                }
                let highlights = item
                    .get("highlights")
                    .filter(|value| value.get("code").and_then(Value::as_str) == Some("SUCCESS"))
                    .and_then(|value| value.get("highlights"))
                    .and_then(Value::as_array)
                    .map(|values| {
                        values
                            .iter()
                            .filter_map(Value::as_str)
                            .filter(|value| !value.trim().is_empty())
                            .collect::<Vec<_>>()
                            .join("\n")
                    });
                if let Some(description) =
                    highlights.filter(|value| !value.is_empty()).or_else(|| {
                        item.get("description")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                {
                    source = source.with_description(description);
                }
                Some(source)
            })
            .take(limit)
            .collect())
    }

    pub async fn scrape(&self, url: &str) -> Result<FetchedPage> {
        if !http_url(url) {
            return Err(GrokSearchError::InvalidParams(
                "Context.dev fetch requires an absolute HTTP(S) URL without credentials".into(),
            ));
        }
        let raw = self
            .post("scrape", &json!({"url":url,"formats":{"markdown":true}}))
            .await?;
        complete(&raw, "isPartial")?;
        let markdown = raw
            .get("markdown")
            .filter(|value| value.get("success").and_then(Value::as_bool) == Some(true));
        let content = markdown
            .and_then(|value| value.get("data"))
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                GrokSearchError::Provider(
                    "Context.dev scrape returned no successful Markdown".into(),
                )
            })?;
        Ok(FetchedPage {
            content: content.to_string(),
            title: raw
                .pointer("/metadata/title")
                .and_then(Value::as_str)
                .map(str::to_string),
            published_date: None,
        })
    }

    async fn post(&self, operation: &str, body: &Value) -> Result<Value> {
        let endpoint = format!("{}/web/{operation}", self.api_url);
        post_json_with_status(&self.client, &endpoint, &self.api_key, body, "Context.dev")
            .await
            .map_err(|failure| {
                if let Some(status) = failure.status {
                    return GrokSearchError::Provider(format!(
                        "Context.dev returned HTTP {status}"
                    ));
                }
                match failure.error {
                    GrokSearchError::Timeout(_) => {
                        GrokSearchError::Timeout("Context.dev request timed out".into())
                    }
                    GrokSearchError::Parse(_) => {
                        GrokSearchError::Parse("invalid Context.dev JSON response".into())
                    }
                    _ => GrokSearchError::Provider("Context.dev request failed".into()),
                }
            })
    }
}

fn complete(raw: &Value, field: &str) -> Result<()> {
    match raw.get(field) {
        None | Some(Value::Bool(false)) => Ok(()),
        _ => Err(GrokSearchError::Provider(
            "Context.dev returned an incomplete response".into(),
        )),
    }
}

fn http_url(value: &str) -> bool {
    url::Url::parse(value).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
    })
}
