# Search upstream and source contracts

## 1. Scope / Trigger

Apply these contracts when changing AI providers, HTTP request configuration,
response adapters, source ranking, or filtering. They prevent dropped evidence,
credential leaks, tenant cross-talk and retries that outlive a tool request.

## 2. Signatures

- `AiProvider::search_with_deadline(request, deadline)`: the service supplies the
  shared deadline; default implementations remain compatible with existing providers.
- `post_ai_json(client, endpoint, credential, body, label, deadline, session_id)`:
  one shared request/retry path for both built-in AI transports.
- `web_search`: optional `reasoning_effort` and `category`; source entries may
  contain `evidence: "cited" | "opened"`.
- `get_sources`: returns the complete cached list, including sources hidden by
  the opt-in used-sources filter.

## 3. Contracts

- A tool call has one request deadline. Rotation, backoff, retries, retrieval and
  enrichment consume it; no attempt starts with a fresh full timeout.
- Static API keys use the shared key ring. ASCII/full-width comma and semicolon,
  and whitespace, are separators. Authentication/rate-limit failure can rotate
  to the next key; upstream failures retry the same key. Retry allowance is at
  most two per logical request and does not reset on rotation. OAuth and custom
  credential implementations keep single-attempt defaults.
- `GROK_SEARCH_TIMEOUT_SECONDS` defaults to 45; explicit settings remain effective,
  including doctor probes. Retry-After seconds and HTTP dates must fit the budget.
- `GROK_SEARCH_SESSION_ID` / `grok_session_id` and remote
  `X-Grok-Session-Id` map only to `x-opencode-session`. No generated default or
  generic arbitrary-header forwarding. HTTP strips operator session IDs.
  Cached-source continuations must retain the same caller session setting.
- Source provenance and evidence of use are distinct. Deduplication may preserve
  Grok provenance for a URL also returned by a supplemental provider. Record
  supplemental URL membership before merging; do not infer it only from provenance.
- Category affects Exa supplemental retrieval; the Grok publication hint is soft.
  Category-blind providers must not silently satisfy a categorized request.
- Reasoning effort resolves per call over configured defaults. Invalid HTTP
  effort overrides are ignored before overlay, preserving a valid default.

## 4. Validation & Error Matrix

| Input / condition | Behavior |
| --- | --- |
| Unknown or non-string category | InvalidParams before upstream work |
| company or people plus recency_days | InvalidParams; do not discard the filter |
| people plus exclude_domains | InvalidParams |
| No category-capable configured provider | Explicit skip/missing-provider diagnostic |
| Invalid session header characters | Configuration error without echoing the value |
| Unset/blank session ID | Omit the upstream header |
| Retry-After exceeds remaining time | Return current failure without sleeping |
| Deadline expires with ready supplemental results | Return source fallback within the deadline |
| Empty final content with supported client search tool call | Dedicated client-tool-required diagnostic; execute no second round |
| Sources present only in output[].search_sources | Retain them, including through empty-prose fallback |

Supported hard Exa categories are company, publication, news, personal site,
people and financial report. Recheck the official API before changing this list.

## 5. Good / Base / Bad Cases

- Good: a 401 on key A followed by success on B keeps the same session header and
  original request deadline; diagnostics expose neither credential nor session.
- Base: a single key, no optional controls and a normal one-round answer preserve
  the established search behavior.
- Bad: dedupe retains an uncited Grok hit for URL U, then used-only filtering drops
  U even though the supplemental search returned it.

## 6. Tests Required

Use offline existing public seams: parser fixtures, mock HTTP provider tests,
SearchService contracts, config parsing and HTTP caller overrides.

- Assert observed Authorization/session headers, attempt caps, same-key retries,
  Retry-After budget refusal, OAuth defaults and ready fallback at deadline.
- Assert raw and JSON-escaped upstream echoes cannot reveal keys/session IDs.
- Assert distinct HTTP callers and sessions cannot retrieve each other's caches.
- Assert cited/opened/supplemental ordering, overlapping URL retention, complete
  cache and pagination offsets with used-only on and off.
- Assert optional fields absent preserve old payloads; malformed filters fail
  explicitly; both transports receive the requested reasoning effort.
- Gate both stdio and HTTP: fmt, clippy with warnings denied and locked tests.
  Keep paid live-provider checks explicitly opt-in.

## 7. Wrong vs Correct

Wrong: identify supplemental sources only by `source.provider.ends_with("_enrichment")`
after deduplication. A duplicate URL may retain Grok provenance.

Correct: retain the supplemental URL set before merging, group by that membership
plus citation/opened evidence, and preserve original provenance.

Wrong: give every retry a new configured timeout or reuse an operator's conversation
ID for every remote tenant.

Correct: carry one deadline and only the current caller's explicitly supplied
conversation setting through all attempts.

