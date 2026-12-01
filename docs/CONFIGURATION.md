# Configuration

GrokSearch-rs reads configuration from two sources, merged with the following precedence:

1. **Process environment variables** (highest — what your MCP client passes in `env`).
2. **Global TOML config file** — `$GROK_SEARCH_CONFIG` if set, otherwise `<home>/.config/grok-search-rs/config.toml` on every platform. `<home>` is `$HOME` on Unix / Git Bash, `%USERPROFILE%` on native Windows shells (PowerShell, cmd).
3. **Built-in defaults** (lowest).

The config file is optional; missing files are skipped silently. See the [Config file](#config-file) section below for the TOML schema. The AI provider contract is intentionally narrow: configure a Grok/OpenAI-compatible root URL and the server calls `/v1/responses`.

> **Configuring the remote HTTP transport?** The server stores no credentials — each request supplies its keys as **HTTP headers**, not env. The variable tables in this document use **env-key names**; the header for each is in the mapping table under [Configuration channels](#configuration-channels-stdio-env-vs-remote-headers) directly below.

## Configuration channels (stdio env vs remote headers)

Which channel carries your config is decided by the MCP **transport**, not a project setting — the two transports have no other way to receive per-instance config:

- **stdio (local):** the MCP client spawns `grok-search-rs` as a child process and can only hand it **environment variables** (the `env` block in your client config). There is no HTTP, so there are no headers.
- **Streamable HTTP (remote):** the client talks to an already-running, multi-tenant server that stores **no** credentials. The only per-request channel is **HTTP headers**; server-side env would be shared across every caller, so per-request secrets are deliberately never read from it.

Both carry the **same configuration values** — only the delivery differs. Everything else in this document uses the **env-key** name; on the remote transport, send the matching header from this table:

| Setting | stdio env key | remote HTTP header |
|---|---|---|
| Grok API key | `GROK_SEARCH_API_KEY` | `X-Grok-Api-Key` |
| Grok gateway URL | `GROK_SEARCH_URL` | `X-Grok-Base-Url` |
| Grok model | `GROK_SEARCH_MODEL` | `X-Grok-Model` |
| Grok reasoning effort | `GROK_SEARCH_REASONING_EFFORT` | `X-Grok-Reasoning-Effort` |
| Tavily API key | `TAVILY_API_KEY` | `X-Tavily-Api-Key` |
| Firecrawl API key | `FIRECRAWL_API_KEY` | `X-Firecrawl-Api-Key` |
| TinyFish API key | `TINYFISH_API_KEY` | `X-Tinyfish-Api-Key` |
| Exa API key | `EXA_API_KEY` | `X-Exa-Api-Key` |
| GitHub token | `GITHUB_TOKEN` | `X-GitHub-Token` |

Only these nine are accepted as headers — the caller's per-request secrets plus the gateway/model/reasoning that pair with the caller's key. Most other settings here (timeouts, budgets, enrichment knobs, Tavily/Firecrawl base URLs, feature toggles) are **operator-fixed**: set once in the server's own environment, never per request. `GROK_SEARCH_URL` / `GROK_SEARCH_MODEL` / `GROK_SEARCH_REASONING_EFFORT` have operator defaults too; the `X-Grok-Base-Url` / `X-Grok-Model` / `X-Grok-Reasoning-Effort` headers override them per request. **Two groups are stdio-only — stripped over HTTP, not operator-fixed:** OAuth (`GROK_SEARCH_AUTH_MODE` / `GROK_SEARCH_AUTH_FILE`) and the OpenAI-compatible chat-completions transport (`OPENAI_COMPATIBLE_API_URL` / `_API_KEY` / `_MODEL`). The remote server serves Grok **Responses** only; to run a chat-completions relay, use the stdio transport.

The header is `X-` + the env key in `Kebab-Case`, but a few names are historical (the `GROK_SEARCH_` prefix collapses to `X-Grok-`, and `GROK_SEARCH_URL` → `X-Grok-Base-Url`) — **read names off the table above rather than deriving them by hand.**

### Minimal setup — each transport

Remote (hosted or self-hosted) — headers:

```bash
claude mcp add --transport http grok-search-rs https://<host>/groksearch_rs/mcp \
  --header "X-Grok-Api-Key: <key>" \
  --header "X-Grok-Base-Url: https://<gateway>/v1" \
  --header "X-Grok-Model: <model>" \
  --header "X-Tavily-Api-Key: tvly-..."
```

Local (stdio) — the same values as `env`:

```json
{
  "mcpServers": {
    "grok-search-rs": {
      "command": "grok-search-rs",
      "env": {
        "GROK_SEARCH_API_KEY": "<key>",
        "GROK_SEARCH_URL": "https://<gateway>/v1",
        "GROK_SEARCH_MODEL": "<model>",
        "TAVILY_API_KEY": "tvly-..."
      }
    }
  }
}
```

## Grok Responses

| Variable | Default | Description |
|---|---|---|
| `GROK_SEARCH_AUTH_MODE` | `api_key` | `api_key` uses `GROK_SEARCH_API_KEY`; `oauth` uses the local token file created by `grok-search-rs login`. |
| `GROK_SEARCH_API_KEY` | required in `api_key` mode | Bearer token for the configured Grok-compatible gateway. |
| `GROK_SEARCH_AUTH_FILE` | `<home>/.config/grok-search-rs/auth.json` | Optional OAuth token file override. |
| `GROK_SEARCH_URL` | `https://api.x.ai` | Root URL, `/v1` base URL, or endpoint-like URL. The service normalizes it to a `/v1` base. |
| `GROK_SEARCH_MODEL` | `grok-4-1-fast-reasoning` | Model sent in the Responses payload. |
| `GROK_SEARCH_REASONING_EFFORT` | unset (provider default) | Optional reasoning intensity: `low` / `medium` / `high` / `xhigh` (model-dependent). Responses payload uses nested `reasoning.effort`; chat-completions uses top-level `reasoning_effort`. Overridable per request via `X-Grok-Reasoning-Effort` (HTTP) or the `web_search.reasoning_effort` tool arg (stdio + HTTP). |
| `GROK_SEARCH_WEB_SEARCH` | `true` | Sends Responses `{"type":"web_search"}`. |
| `GROK_SEARCH_X_SEARCH` | `false` | Sends Responses `{"type":"x_search"}` only when enabled. |

Boolean values accept `1`, `true`, or `yes` as enabled. Any other value is treated as disabled.

Example:

```bash
GROK_SEARCH_API_KEY=...
GROK_SEARCH_URL=https://api.x.ai
GROK_SEARCH_MODEL=grok-4-1-fast-reasoning
GROK_SEARCH_X_SEARCH=false
```

The example above calls `https://api.x.ai/v1/responses`.

### OAuth mode

OAuth mode keeps the normal Responses payload and only changes where the Bearer token comes from. The binary handles login and MCP stdio; it does not start a background HTTP proxy.

```bash
grok-search-rs login
grok-search-rs status
grok-search-rs logout
```

`login` opens xAI OAuth in a browser, listens once on `http://127.0.0.1:56121/callback`, and writes `access_token`, `refresh_token`, `id_token`, `token_endpoint`, `base_url`, and `last_refresh` to `auth.json`. `status` prints token presence, expiry, and the auth file path without printing the token. `logout` removes the local auth file.

OAuth mode reuses Hermes' xAI OAuth client id. This may violate xAI terms or create account risk, and Windows stores the token as a normal local file. Do not share the token file.

Minimal Codex config:

```toml
[mcp_servers.grok-search-rs]
command = "grok-search-rs"

[mcp_servers.grok-search-rs.env]
GROK_SEARCH_AUTH_MODE = "oauth"
GROK_SEARCH_MODEL = "grok-4.3"
GROK_SEARCH_WEB_SEARCH = "true"
```

## Tavily

| Variable | Default | Description |
|---|---|---|
| `TAVILY_API_KEY` | unset | Enables Tavily-backed source enrichment, fallback, fetch, and map. Accepts a single key or a comma-separated list (`tvly-a,tvly-b`); multiple keys rotate round-robin per request, with automatic failover to the next key on key-scoped errors (HTTP 401/403/429/432/433). |
| `TAVILY_API_URL` | `https://api.tavily.com` | Tavily API base URL. |
| `TAVILY_ENABLED` | `true` | Optional override. Set to `false` only when you want to disable Tavily even if `TAVILY_API_KEY` is configured. |
| `GROK_SEARCH_EXTRA_SOURCES` | `3` | Adds enrichment sources after a verifiable Grok result, served by the first source-chain provider with results. Set `0` to disable enrichment. |
| `GROK_SEARCH_FALLBACK_SOURCES` | `5` | Number of fallback sources to cache when Grok is unverifiable. |

## Firecrawl

| Variable | Default | Description |
|---|---|---|
| `FIRECRAWL_API_KEY` | unset | Enables Firecrawl fallback for `web_fetch` and supplemental fallback sources. |
| `FIRECRAWL_API_URL` | `https://api.firecrawl.dev` | Firecrawl API base URL. Defaults to `/v2`; explicit `/v1` or `/v2` is preserved. |
| `FIRECRAWL_ENABLED` | `true` | Optional override. Set to `false` to disable Firecrawl even if a key is configured. |

Firecrawl uses [`POST /v2/search`](https://docs.firecrawl.dev/api-reference/endpoint/search)
and `POST /v2/scrape` by default. Search consumes web results from the v2
`data.web` response; legacy `data` arrays and flat `results` arrays are also accepted.
The search request uses Firecrawl's default web source.

For a gateway mounted at `http://localhost:9010/firecrawl`, set
`FIRECRAWL_API_URL=http://localhost:9010/firecrawl` or
`http://localhost:9010/firecrawl/v2`. Both send requests to
`/firecrawl/v2/search` and `/firecrawl/v2/scrape`, preserving the gateway prefix.
For a legacy v1 deployment, explicitly set a base ending in `/v1`.

## TinyFish

Free Search & Fetch APIs built for agents (no credits consumed; rate limits apply — 30 req/min on the free plan, and the account still needs Search API access). Search results are keyword-ranked with structured titles/snippets; fetch renders JS-heavy pages and extracts PDFs.

| Variable | Default | Description |
|---|---|---|
| `TINYFISH_API_KEY` | unset | Enables TinyFish in the source chain (supplemental sources + generic fetch). One key serves both endpoints. |
| `TINYFISH_SEARCH_API_URL` | `https://api.search.tinyfish.ai` | Search endpoint (GET). |
| `TINYFISH_FETCH_API_URL` | `https://api.fetch.tinyfish.ai` | Fetch endpoint (POST). |
| `TINYFISH_ENABLED` | `true` | Optional override. Set to `false` to disable TinyFish even if a key is configured. |

Domain filters map to TinyFish's dedicated `include_domains` / `exclude_domains` parameters (the `site:` / `-site:` query operators are deprecated upstream for domain filtering because they collide with other query syntax); `recency_days` maps to `recency_minutes`.

## Exa

Semantic (embeddings-first) search with native `includeDomains` / `excludeDomains` / published-date filtering — strong on descriptive queries, papers, and official-domain discovery. Paid per request.

| Variable | Default | Description |
|---|---|---|
| `EXA_API_KEY` | unset | Enables Exa in the source chain (supplemental sources + `/contents` fetch). |
| `EXA_API_URL` | `https://api.exa.ai` | Exa API base URL. |
| `EXA_ENABLED` | `true` | Optional override. Set to `false` to disable Exa even if a key is configured. |

`web_search`'s `category` parameter maps to Exa's `category` field: `company`, `publication`, `news`, `personal site`, `people`, or `financial report`. The `company` and `people` categories cannot be combined with `recency_days`; `people` also rejects `exclude_domains`, following [Exa’s API restrictions](https://exa.ai/docs/reference/search). Invalid combinations fail before calling any provider. `publication` returns research papers (arXiv, journals, proceedings) and also asks Grok to prefer peer-reviewed papers and arXiv preprints. Exa is the only provider with a category filter, so a categorized request needs `EXA_API_KEY`; without it the request gets no supplemental sources. The reason (Exa missing, failing, or empty, plus every skipped provider) is named in the zero-source error when Grok also fails, and in a `no supplemental sources for category=…` stderr line when Grok still answers.

## Source chain

Supplemental sources and generic (non-specialist) fetch walk an ordered provider chain; the first provider with usable output wins and later ones are pure fallback. Providers that cannot honor domain/recency filters (Firecrawl) are skipped for filtered requests, and every provider except Exa is skipped for requests carrying `category` — a categorized request is served by Exa or gets no supplemental sources, never unfiltered results from another provider. The whole chain shares one request deadline (`GROK_SEARCH_TIMEOUT_SECONDS`) — a slow provider cannot multiply the budget by the chain length.

`web_map` is a separate capability, not part of this chain: it always uses Tavily whenever `TAVILY_API_KEY` is configured, even when the chain excludes Tavily.

**The chain and the specialist extractors are different things.** A *source provider* (Tavily, Exa, TinyFish, Firecrawl) is an external service gated behind an API key. A *specialist extractor* (GitHub, StackExchange, arXiv, Wikipedia) is a key-free parser for one family of URLs; it is never configured and never part of the chain. So with **no source provider configured at all**, `web_fetch` still handles those four families, and fails on every ordinary URL — there is nothing left that can retrieve one. Inline enrichment in `web_search` behaves the same way and says so by name.

| Variable | Default | Description |
|---|---|---|
| `GROK_SEARCH_SOURCE_PROVIDERS` | unset | Comma-separated explicit chain order, e.g. `tinyfish,tavily,firecrawl` (valid names: `tavily`, `exa`, `tinyfish`, `firecrawl`). Unset = configured providers in canonical order `tavily, exa, tinyfish, firecrawl`. Unknown names fail at startup. |

## Cache

| Variable | Default | Description |
|---|---|---|
| `GROK_SEARCH_CACHE_SIZE` | `256` | Maximum cached search sessions for `get_sources`. |
| `GROK_SEARCH_TIMEOUT_SECONDS` | `60` | HTTP timeout for Grok, Tavily, and Firecrawl requests. |
| `GROK_SEARCH_FETCH_MAX_CHARS` | unset | Default character cap on `web_fetch` content. Overridden per call by `max_chars`. Unset means no truncation. |

## Source extraction

Specialist `web_fetch` extractors (GitHub, StackExchange, arXiv, Wikipedia) and
`web_search` inline enrichment. The specialists call public APIs directly — no
Tavily/Firecrawl key required.

| Variable | Default | Description |
|---|---|---|
| `GITHUB_TOKEN` | unset | GitHub token for issue/PR/release fetches. Anonymous works but is capped at ~60 req/hr; a token raises the limit and allows private repos. |
| `GROK_SEARCH_SOURCE_MAX_ANSWERS` | `5` | StackExchange answers rendered before the "more answers" fold. |
| `GROK_SEARCH_SOURCE_MAX_COMMENTS` | `30` | GitHub / StackExchange comments rendered before folding. |
| `GROK_SEARCH_ENRICH_CONCURRENCY` | `3` | Parallel source enrichments when `web_search` is called with `include_content: true`. Clamped to `1..=5`. |
| `GROK_SEARCH_ENRICH_MAX_CHARS` | `15000` | Character cap per enriched source body. |

## Response budget

Caps the size of a single `web_search` response so large source sets cannot
blow past MCP client context limits. The session cache always keeps full
content; truncated sources carry a note pointing at `web_fetch(url)` /
`get_sources(session_id)` for recovery.

| Variable | Default | Description |
|---|---|---|
| `GROK_SEARCH_MAX_INLINE_SOURCES` | `5` | Maximum sources that carry inline `content` per `web_search` response; the rest return metadata only. |
| `GROK_SEARCH_RESPONSE_MAX_CHARS` | `60000` | Whole-response character budget (answer + per-source metadata and inline content). Over-budget responses truncate inline content tail-first, then drop trailing sources (always keeping at least one) and set `truncated: true`. |
| `GROK_SEARCH_USED_SOURCES_ONLY` | `false` | `web_search` lists only the sources the answer cites (`evidence: "cited"`) or Grok opened (`evidence: "opened"`), plus supplemental sources. The remaining search hits stay in the session cache: `sources_count` still counts them and `get_sources` returns them. Citations are recognized from `url_citation` annotations whose span covers answer text (on the OpenAI-compatible transport also annotations without indices) and from inline `[[n]](url)` links; Perplexity-style `citations` lists are not labelled, so on such relays only supplemental sources are returned. |

Reasoning-effort support is model-dependent; unsupported values may be rejected by the upstream. No effort is sent by default. Invalid local values warn and use the provider default; invalid HTTP overrides preserve the operator default.

## Config file

Drop a TOML file at `<home>/.config/grok-search-rs/config.toml` (or any path pointed to by `GROK_SEARCH_CONFIG`) to set defaults once and skip the per-client `env` block. Process env still wins, so individual clients can override any field at runtime.

Resolved per platform:

- **macOS / Linux**: `$HOME/.config/grok-search-rs/config.toml` — e.g. `/Users/alice/.config/grok-search-rs/config.toml`.
- **Windows (PowerShell / cmd)**: `%USERPROFILE%\.config\grok-search-rs\config.toml` — e.g. `C:\Users\chen\.config\grok-search-rs\config.toml`.
- **Windows (Git Bash / MSYS)**: same as Unix — `$HOME/.config/grok-search-rs/config.toml`.

`grok-search-rs --init` picks the right path automatically; no platform-specific shell setup required.

**Parsing is strict: one unknown key voids the whole file**, so a typo surfaces as an error rather than silently applying half your settings. Because MCP clients swallow stderr, the `doctor` tool reports what became of the file — its resolved path plus `absent`, `loaded`, or `rejected` with the reason attached. If your settings all look like defaults, check that field first.

### Scaffolding the file — `--init`

```bash
grok-search-rs --init
```

This writes an annotated template at the resolved config path with **every key commented out**. The scaffold is identical in behavior to "no config file" until you uncomment lines, so it never silently changes runtime behavior. Re-running `--init` is a no-op when the file already exists; delete the file first to regenerate.

### Why two casings?

Env vars use `UPPER_CASE` because that is the Unix shell tradition (`PATH`, `HOME`, `LANG`, `AWS_REGION` …). TOML files use lowercase `snake_case` because that is the Rust ecosystem convention (`Cargo.toml`, `pyproject.toml`, Codex `~/.codex/config.toml`). `grok-search-rs` follows each convention in its native context. Mapping rule for the table below: drop the `GROK_SEARCH_` prefix where present, then lowercase the rest.

Unknown keys are rejected by the loader — typos surface as parse errors instead of silently dropping.

| TOML key | Env equivalent |
|---|---|
| `grok_api_url` | `GROK_SEARCH_URL` |
| `grok_api_key` | `GROK_SEARCH_API_KEY` |
| `grok_auth_mode` | `GROK_SEARCH_AUTH_MODE` |
| `grok_auth_file` | `GROK_SEARCH_AUTH_FILE` |
| `grok_model` | `GROK_SEARCH_MODEL` |
| `reasoning_effort` | `GROK_SEARCH_REASONING_EFFORT` |
| `web_search_enabled` | `GROK_SEARCH_WEB_SEARCH` |
| `x_search_enabled` | `GROK_SEARCH_X_SEARCH` |
| `tavily_api_url` | `TAVILY_API_URL` |
| `tavily_api_key` | `TAVILY_API_KEY` |
| `tavily_enabled` | `TAVILY_ENABLED` |
| `firecrawl_api_url` | `FIRECRAWL_API_URL` |
| `firecrawl_api_key` | `FIRECRAWL_API_KEY` |
| `firecrawl_enabled` | `FIRECRAWL_ENABLED` |
| `tinyfish_search_api_url` | `TINYFISH_SEARCH_API_URL` |
| `tinyfish_fetch_api_url` | `TINYFISH_FETCH_API_URL` |
| `tinyfish_api_key` | `TINYFISH_API_KEY` |
| `tinyfish_enabled` | `TINYFISH_ENABLED` |
| `exa_api_url` | `EXA_API_URL` |
| `exa_api_key` | `EXA_API_KEY` |
| `exa_enabled` | `EXA_ENABLED` |
| `source_providers` | `GROK_SEARCH_SOURCE_PROVIDERS` |
| `default_extra_sources` | `GROK_SEARCH_EXTRA_SOURCES` |
| `fallback_sources` | `GROK_SEARCH_FALLBACK_SOURCES` |
| `fetch_max_chars` | `GROK_SEARCH_FETCH_MAX_CHARS` |
| `cache_size` | `GROK_SEARCH_CACHE_SIZE` |
| `timeout_seconds` | `GROK_SEARCH_TIMEOUT_SECONDS` |
| `github_token` | `GITHUB_TOKEN` |
| `source_max_answers` | `GROK_SEARCH_SOURCE_MAX_ANSWERS` |
| `source_max_comments` | `GROK_SEARCH_SOURCE_MAX_COMMENTS` |
| `enrich_concurrency` | `GROK_SEARCH_ENRICH_CONCURRENCY` |
| `enrich_max_chars` | `GROK_SEARCH_ENRICH_MAX_CHARS` |
| `max_inline_sources` | `GROK_SEARCH_MAX_INLINE_SOURCES` |
| `response_max_chars` | `GROK_SEARCH_RESPONSE_MAX_CHARS` |
| `used_sources_only` | `GROK_SEARCH_USED_SOURCES_ONLY` |

Example — minimum useful file:

```toml
grok_api_key   = "xai-..."
tavily_api_key = "tvly-..."
grok_model     = "grok-4-1-fast-reasoning"
```

Example — OAuth mode:

```toml
grok_auth_mode = "oauth"
grok_model     = "grok-4.3"
```

Example — full reference:

```toml
grok_api_url          = "https://api.x.ai"
grok_api_key          = "xai-..."
grok_auth_mode        = "api_key"
# grok_auth_file      = "C:\\Users\\chen\\.config\\grok-search-rs\\auth.json"
grok_model            = "grok-4-1-fast-reasoning"
web_search_enabled    = true
x_search_enabled      = false
tavily_api_url        = "https://api.tavily.com"
tavily_api_key        = "tvly-..."
tavily_enabled        = true
firecrawl_api_url     = "https://api.firecrawl.dev"
firecrawl_api_key     = "fc-..."
firecrawl_enabled     = true
default_extra_sources = 3
fallback_sources      = 5
fetch_max_chars       = 200000
cache_size            = 256
timeout_seconds       = 60
```
