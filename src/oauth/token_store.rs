use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io::Write};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{GrokSearchError, Result};
use crate::oauth::constants::{
    DEFAULT_XAI_OAUTH_BASE_URL, XAI_ACCESS_TOKEN_REFRESH_SKEW_SECONDS, XAI_OAUTH_CLIENT_ID,
    XAI_OAUTH_ISSUER,
};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TokenStore {
    pub access_token: String,
    pub refresh_token: String,
    #[serde(default)]
    pub id_token: String,
    pub token_endpoint: String,
    #[serde(default = "default_base_url")]
    pub base_url: String,
    #[serde(default)]
    pub last_refresh: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthStatus {
    pub path: PathBuf,
    pub authenticated: bool,
    pub access_expires_at: Option<u64>,
    pub refresh_token_present: bool,
    pub base_url: Option<String>,
}

fn default_base_url() -> String {
    DEFAULT_XAI_OAUTH_BASE_URL.to_string()
}

pub fn load_token_store(path: &Path) -> Result<Option<TokenStore>> {
    if !path.exists() {
        return Ok(None);
    }
    let body = std::fs::read_to_string(path)
        .map_err(|err| GrokSearchError::OAuth(format!("oauth_token_read_failed: {err}")))?;
    let store = serde_json::from_str::<TokenStore>(&body)
        .map_err(|err| GrokSearchError::OAuth(format!("oauth_token_parse_failed: {err}")))?;
    Ok(Some(store))
}

pub fn save_token_store(path: &Path, store: &TokenStore) -> Result<()> {
    ensure_token_parent_dir(path)?;
    let payload = serde_json::to_string_pretty(store)
        .map_err(|err| GrokSearchError::OAuth(format!("oauth_token_serialize_failed: {err}")))?;
    let tmp = path.with_file_name(format!(
        "{}.tmp.{}",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("auth.json"),
        uuid::Uuid::new_v4().simple()
    ));
    write_token_tmp(&tmp, &payload)?;
    commit_token_file(&tmp, path)?;
    set_owner_only_file_permissions(path)?;
    Ok(())
}

fn ensure_token_parent_dir(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        create_owner_only_dir(parent)?;
        set_owner_only_dir_permissions(parent)?;
    }
    Ok(())
}

#[cfg(unix)]
fn create_owner_only_dir(parent: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;

    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(parent)
        .map_err(|err| GrokSearchError::OAuth(format!("oauth_token_dir_failed: {err}")))
}

#[cfg(not(unix))]
fn create_owner_only_dir(parent: &Path) -> Result<()> {
    fs::create_dir_all(parent)
        .map_err(|err| GrokSearchError::OAuth(format!("oauth_token_dir_failed: {err}")))
}

#[cfg(unix)]
fn set_owner_only_dir_permissions(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        .map_err(|err| GrokSearchError::OAuth(format!("oauth_token_dir_chmod_failed: {err}")))
}

#[cfg(not(unix))]
fn set_owner_only_dir_permissions(_path: &Path) -> Result<()> {
    Ok(())
}

#[cfg(unix)]
fn write_token_tmp(tmp: &Path, payload: &str) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;

    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(tmp)
        .map_err(|err| GrokSearchError::OAuth(format!("oauth_token_write_failed: {err}")))?;
    file.write_all(payload.as_bytes())
        .map_err(|err| GrokSearchError::OAuth(format!("oauth_token_write_failed: {err}")))?;
    set_owner_only_file_permissions(tmp)
}

#[cfg(not(unix))]
fn write_token_tmp(tmp: &Path, payload: &str) -> Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(tmp)
        .map_err(|err| GrokSearchError::OAuth(format!("oauth_token_write_failed: {err}")))?;
    file.write_all(payload.as_bytes())
        .map_err(|err| GrokSearchError::OAuth(format!("oauth_token_write_failed: {err}")))
}

#[cfg(unix)]
fn set_owner_only_file_permissions(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .map_err(|err| GrokSearchError::OAuth(format!("oauth_token_chmod_failed: {err}")))
}

#[cfg(not(unix))]
fn set_owner_only_file_permissions(_path: &Path) -> Result<()> {
    Ok(())
}

fn commit_token_file(tmp: &Path, path: &Path) -> Result<()> {
    match std::fs::rename(tmp, path) {
        Ok(_) => Ok(()),
        Err(first_err) if path.exists() => {
            std::fs::remove_file(path).map_err(|err| {
                GrokSearchError::OAuth(format!("oauth_token_commit_failed: {err}"))
            })?;
            std::fs::rename(tmp, path).map_err(|err| {
                GrokSearchError::OAuth(format!(
                    "oauth_token_commit_failed: {err}; previous commit error: {first_err}"
                ))
            })
        }
        Err(err) => Err(GrokSearchError::OAuth(format!(
            "oauth_token_commit_failed: {err}"
        ))),
    }
}

pub fn delete_token_store(path: &Path) -> Result<bool> {
    if !path.exists() {
        return Ok(false);
    }
    std::fs::remove_file(path)
        .map_err(|err| GrokSearchError::OAuth(format!("oauth_logout_failed: {err}")))?;
    Ok(true)
}

pub fn auth_status(path: &Path) -> AuthStatus {
    let store = load_token_store(path).ok().flatten();
    let access = store
        .as_ref()
        .map(|s| s.access_token.as_str())
        .unwrap_or("");
    AuthStatus {
        path: path.to_path_buf(),
        authenticated: !access.is_empty(),
        access_expires_at: jwt_exp(access),
        refresh_token_present: store
            .as_ref()
            .map(|s| !s.refresh_token.is_empty())
            .unwrap_or(false),
        base_url: store
            .as_ref()
            .map(|s| s.base_url.clone())
            .filter(|s| !s.is_empty()),
    }
}

pub async fn get_access_token(client: &Client, path: &Path) -> Result<String> {
    let mut store = load_token_store(path)?.ok_or_else(|| {
        GrokSearchError::OAuth(
            "oauth_not_logged_in: run `grok-search-rs login` before using OAuth mode".to_string(),
        )
    })?;
    if store.access_token.is_empty() {
        return Err(GrokSearchError::OAuth(
            "oauth_not_logged_in: stored token is empty; run `grok-search-rs login`".to_string(),
        ));
    }
    if token_is_expiring(&store.access_token, XAI_ACCESS_TOKEN_REFRESH_SKEW_SECONDS) {
        refresh_token(client, path, &mut store).await?;
    }
    Ok(store.access_token)
}

pub fn jwt_exp(access_token: &str) -> Option<u64> {
    let payload = access_token.split('.').nth(1)?;
    let decoded = URL_SAFE_NO_PAD.decode(payload.as_bytes()).ok()?;
    let value = serde_json::from_slice::<Value>(&decoded).ok()?;
    value.get("exp")?.as_u64()
}

pub fn token_is_expiring(access_token: &str, skew_seconds: u64) -> bool {
    let Some(exp) = jwt_exp(access_token) else {
        return false;
    };
    exp <= now_unix().saturating_add(skew_seconds)
}

async fn refresh_token(client: &Client, path: &Path, store: &mut TokenStore) -> Result<()> {
    if store.refresh_token.is_empty() || store.token_endpoint.is_empty() {
        return Err(GrokSearchError::OAuth(
            "oauth_refresh_missing_token: run `grok-search-rs login` again".to_string(),
        ));
    }
    if !store
        .token_endpoint
        .starts_with(&format!("{XAI_OAUTH_ISSUER}/"))
    {
        return Err(GrokSearchError::OAuth(
            "oauth_refresh_invalid_endpoint: token endpoint is not auth.x.ai".to_string(),
        ));
    }

    let response = client
        .post(&store.token_endpoint)
        .header("Accept", "application/json")
        .form(&[
            ("grant_type", "refresh_token"),
            ("client_id", XAI_OAUTH_CLIENT_ID),
            ("refresh_token", store.refresh_token.as_str()),
        ])
        .send()
        .await
        .map_err(|err| GrokSearchError::OAuth(format!("oauth_refresh_failed: {err}")))?;

    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|err| GrokSearchError::OAuth(format!("oauth_refresh_body_failed: {err}")))?;
    if !status.is_success() {
        return Err(GrokSearchError::OAuth(format!(
            "oauth_refresh_failed: upstream returned HTTP {status}{}",
            refresh_failure_detail(&body, store)
        )));
    }
    let payload = serde_json::from_str::<Value>(&body)
        .map_err(|err| GrokSearchError::OAuth(format!("oauth_refresh_parse_failed: {err}")))?;
    let access_token = payload
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            GrokSearchError::OAuth(
                "oauth_refresh_missing_access_token: run `grok-search-rs login` again".to_string(),
            )
        })?;

    store.access_token = access_token.to_string();
    if let Some(refresh) = payload.get("refresh_token").and_then(Value::as_str) {
        if !refresh.is_empty() {
            store.refresh_token = refresh.to_string();
        }
    }
    if let Some(id_token) = payload.get("id_token").and_then(Value::as_str) {
        store.id_token = id_token.to_string();
    }
    store.last_refresh = now_unix().to_string();
    save_token_store(path, store)
}

/// Longest body excerpt an error may carry. A misconfigured proxy in front of
/// the token endpoint can answer with a whole HTML page; what diagnoses the
/// failure is the first line of an OAuth rejection, not the page.
const REFRESH_ERROR_DETAIL_MAX: usize = 200;

/// Render the token endpoint's rejection as a diagnosable suffix.
///
/// RFC 6749 puts the actionable part in `error` / `error_description`:
/// `invalid_grant` means the refresh token is spent and `login` fixes it,
/// `invalid_client` means it never will. Reporting the status code alone makes
/// those indistinguishable — the caller reads `HTTP 400 Bad Request` either way
/// and cannot tell whether to re-authenticate or stop trying.
///
/// Never echoes a credential. A conforming server does not repeat the tokens
/// back, but this string reaches `doctor` output and client-visible errors, so
/// the store's own tokens are redacted before anything is quoted.
fn refresh_failure_detail(body: &str, store: &TokenStore) -> String {
    let body = redact_store_tokens(body.trim(), store);
    if body.is_empty() {
        return String::new();
    }
    let payload = serde_json::from_str::<Value>(&body).ok();
    let field = |name: &str| {
        payload
            .as_ref()
            .and_then(|value| value.get(name))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let code = field("error");
    let summary = match (code.as_deref(), field("error_description")) {
        (Some(code), Some(description)) => format!("{code}: {}", one_line(&description)),
        (Some(code), None) => code.to_string(),
        (None, Some(description)) => one_line(&description),
        // Not an OAuth error object: quote the body itself, bounded.
        (None, None) => one_line(&body),
    };
    if code.as_deref() == Some("invalid_grant") {
        format!(" ({summary}); run `grok-search-rs login` again")
    } else {
        format!(" ({summary})")
    }
}

/// Collapse to one bounded line: these errors are read in a terminal and inside
/// JSON tool output, where embedded newlines and a whole HTML page are noise.
fn one_line(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= REFRESH_ERROR_DETAIL_MAX {
        return collapsed;
    }
    collapsed
        .chars()
        .take(REFRESH_ERROR_DETAIL_MAX)
        .chain(std::iter::once('\u{2026}'))
        .collect()
}

/// Replace any of the store's own tokens with a placeholder. The length guard
/// keeps an empty or near-empty field from matching at every position.
fn redact_store_tokens(text: &str, store: &TokenStore) -> String {
    let mut out = text.to_string();
    for secret in [
        store.refresh_token.as_str(),
        store.access_token.as_str(),
        store.id_token.as_str(),
    ] {
        if secret.chars().count() >= 8 {
            out = out.replace(secret, "<REDACTED>");
        }
    }
    out
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;

    fn fake_jwt(exp: u64) -> String {
        let payload = URL_SAFE_NO_PAD.encode(format!(r#"{{"exp":{exp}}}"#));
        format!("header.{payload}.sig")
    }

    #[test]
    fn parses_jwt_exp() {
        assert_eq!(jwt_exp(&fake_jwt(12345)), Some(12345));
    }

    #[test]
    fn detects_expiring_tokens() {
        assert!(token_is_expiring(&fake_jwt(1), 120));
        assert!(!token_is_expiring(&fake_jwt(now_unix() + 10_000), 120));
    }

    #[test]
    fn damaged_token_file_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auth.json");
        std::fs::write(&path, "{not json").unwrap();
        assert!(load_token_store(&path).is_err());
    }

    #[test]
    fn save_and_load_token_store_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auth.json");
        let store = TokenStore {
            access_token: "access".into(),
            refresh_token: "refresh".into(),
            id_token: "id".into(),
            token_endpoint: "https://auth.x.ai/token".into(),
            base_url: DEFAULT_XAI_OAUTH_BASE_URL.into(),
            last_refresh: "now".into(),
        };
        save_token_store(&path, &store).unwrap();
        assert_eq!(load_token_store(&path).unwrap(), Some(store));
    }

    fn store_with(refresh: &str) -> TokenStore {
        TokenStore {
            access_token: "access-token-value".into(),
            refresh_token: refresh.into(),
            id_token: "id-token-value".into(),
            token_endpoint: "https://auth.x.ai/token".into(),
            base_url: DEFAULT_XAI_OAUTH_BASE_URL.into(),
            last_refresh: String::new(),
        }
    }

    #[test]
    fn invalid_grant_detail_names_the_cause_and_the_fix() {
        let detail = refresh_failure_detail(
            r#"{"error":"invalid_grant","error_description":"refresh token expired"}"#,
            &store_with("refresh-token-value"),
        );
        assert_eq!(
            detail,
            " (invalid_grant: refresh token expired); run `grok-search-rs login` again"
        );
    }

    #[test]
    fn other_oauth_errors_do_not_advise_a_relogin() {
        // `login` cannot fix a client the issuer rejects, so suggesting it would
        // send the operator down the one path that is guaranteed not to work.
        let detail = refresh_failure_detail(
            r#"{"error":"invalid_client","error_description":"unknown client"}"#,
            &store_with("refresh-token-value"),
        );
        assert_eq!(detail, " (invalid_client: unknown client)");
    }

    #[test]
    fn a_non_oauth_body_is_collapsed_to_one_bounded_line() {
        let body = format!("<html>\n  <body>{}</body>\n</html>", "x".repeat(400));
        let detail = refresh_failure_detail(&body, &store_with("refresh-token-value"));
        assert!(detail.starts_with(" (<html> <body>xxx"), "{detail}");
        assert!(detail.ends_with("\u{2026})"), "{detail}");
        assert!(!detail.contains('\n'), "{detail}");
        assert!(
            detail.chars().count() <= REFRESH_ERROR_DETAIL_MAX + 8,
            "{detail}"
        );
    }

    #[test]
    fn a_body_echoing_a_token_is_redacted() {
        let detail = refresh_failure_detail(
            r#"{"error":"invalid_grant","error_description":"refresh-token-value is spent"}"#,
            &store_with("refresh-token-value"),
        );
        assert!(!detail.contains("refresh-token-value"), "{detail}");
        assert!(detail.contains("<REDACTED> is spent"), "{detail}");
    }

    #[test]
    fn an_empty_body_adds_no_suffix() {
        assert_eq!(
            refresh_failure_detail("   ", &store_with("refresh-token-value")),
            ""
        );
    }
}
