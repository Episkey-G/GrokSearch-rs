# Changelog

All notable changes to GrokSearch-rs are documented here.

## 0.1.30 - 2026-12-31

### Changed

- **npm 发布改用 trusted publishing,不再依赖 `NPM_TOKEN`(#66)。** 发版 workflow 的
  两个 npm 任务改为通过 GitHub Actions OIDC 向 npm 认证,provenance 由 npm 自动附带。
  起因是 0.1.29:原来的发布 token 已在 2026-12-08 过期,而 npm 对失效 token 的上传
  请求返回 `E404` 而不是 401,5 个平台包全部发布失败,主包随之被跳过。
  **0.1.29 因此只有 GitHub Release 和 GHCR 镜像,没有发布到 npm**;它的全部内容
  (Context.dev 来源提供方)随本版本在 npm 上可用。除发布方式外,本版本没有代码改动。

## 0.1.29 - 2026-12-31

### Added

- Optional Context.dev source-chain search with Highlights and Markdown fetch, including TOML/environment configuration, per-caller HTTP credentials and doctor diagnostics. Existing providers and defaults are preserved when no Context key is configured.

## 0.1.28 - 2026-12-02

### Changed

- **默认模型从 `grok-4-1-fast-reasoning` 改为 `grok-4.3`——前者已被官方退役。**
  xAI 於 2026-05-15 把 `grok-4-1-fast-reasoning` 从 API 退役,此后用这个名字发起
  的请求被**重定向到 `grok-4.3` 且强制 low reasoning effort**。重定向让故障完全
  不可见:接口照旧 200,`doctor` 报 `grok responded`,`model` 字段还显示你以为在
  用的那个名字——实际跑的是另一个模型、另一个推理档位。0.1.27 刚加的
  `reasoning_effort` 在这个名字下也因此是空转:上游强制 low,传什么都不作数。
  改成现役名字后**实际行为不变**(本来跑的就是 4.3),变的是三件事:`model` 字段
  开始说真话、`reasoning_effort` 开始真正生效、将来退役映射被撤掉时不会突然 404。
  显式设过 `GROK_SEARCH_MODEL` / `grok_model` / `X-Grok-Model` 的用户不受影响。
  同步更新 README、`docs/CONFIGURATION.md`、`.env.example` 与内置 TOML 模板里的
  默认值说明。

### Fixed

- **OAuth 刷新失败的诊断不再丢掉上游响应体。** `refresh_token` 把 body 读出来
  了,却只报 `oauth_refresh_failed: upstream returned HTTP 400 Bad Request` ——
  而 RFC 6749 把能据以行动的信息全放在 body 的 `error` / `error_description`
  里:`invalid_grant` 意味着 refresh token 用尽、重跑 `login` 就能修;
  `invalid_client` 意味着重跑多少次都没用。只报状态码,这两种情况长得一模一样。
  实际代价是真的:一台机器的 refresh token 在 2026-09-23 失效后连续 69 天刷新
  失败,每次 `web_search` 静默退到 Tavily,而诊断信息里没有任何线索能区分「重登
  可解」还是「客户端授权废了」,只能靠对比 `last_refresh` 时间戳去猜。现在错误
  里带上 OAuth 的错误码与描述,`invalid_grant` 额外附上重跑 `login` 的指引。
  三条安全边界:响应体先按 store 里的 access/refresh/id token 逐一脱敏(合规的
  服务端不会回显 token,但这段文本会进 `doctor` 输出和客户端可见的错误),再折成
  单行并截断到 200 字符(token 端点前面挂个配置错的代理时,回来的可能是整页
  HTML),非 JSON 的响应体按原文引用、同样受上述两条约束。

## 0.1.27 - 2026-12-02

本次发布整合了五个外部贡献 PR(#38、#52、#53、#55、#56),并修掉它们相互重叠
处的缺陷;原作者记在整合提交的 commit trailer 里。

### Changed

- **默认请求超时 `GROK_SEARCH_TIMEOUT_SECONDS` 从 60 秒降到 45 秒。**
  这个值的语义同时收紧为**整个请求的 deadline**:AI 上游的 key 轮换与重试、
  信源检索、enrichment 共享同一份预算,没有哪一环能靠重试另拿一份完整超时。
  两点后果值得升级前就知道:一是走第三方中转(普遍比官方 `api.x.ai` 慢数倍)
  的用户,可能从「慢但能出结果」变成超时——显式把
  `GROK_SEARCH_TIMEOUT_SECONDS` 设回 60 或更高即可恢复;二是下面那条有界重试
  在默认值下只对**快速返回**的 429/5xx 生效,因为 HTTP client 的 timeout 等于
  整个 deadline,首次尝试真超时就等于预算耗尽,不会再有重试余量。
- **多 key 的分隔符容错(#13)。** 原先只按半角逗号切分,全角逗号、分号或空白
  分隔的 key 列表会被当成**一把含非法字符的 key**,于是「配一把正常、配两把
  报错」。现在半角/全角逗号、半角/全角分号与空白都算分隔符,每段两端空白被
  trim、空段丢弃;切完一段不剩时保留原值作单 key,维持「错 key 就让上游回
  401」的既有行为。单 key 且含非 ASCII 字符时打一条 stderr 提示(不回显 key
  本身)。规则对 `TAVILY_API_KEY`、`GROK_SEARCH_API_KEY` 与
  `OPENAI_COMPATIBLE_API_KEY` 一致。#13 的现场环境尚未复测确认。
- **MCP 工具描述整体精简(#53)。** `web_search` / `get_sources` / `web_fetch`
  的工具与参数描述压掉了大量只有运维才用得上的细节(provider 链默认顺序、
  各 provider 如何原生支持过滤等),保留工具路由、evidence 语义与缓存分页指引。
  这些描述每轮对话都要进客户端的 tool schema,精简直接省 context。
- **所有上游请求带 `User-Agent: grok-search-rs/<version>`。** 此前共享 client
  与受限 client 都不发 User-Agent。GitHub / StackExchange / arXiv / Wikipedia
  四个专项抽取器各自的 per-request UA 不受影响。

### Added

- **AI 上游多 key 轮询与有界重试(closes #14)。** `GROK_SEARCH_API_KEY` 与
  `OPENAI_COMPATIBLE_API_KEY` 现在接受多 key(分隔符同上),按 round-robin 起点
  取用,遇到 key 域错误(401/403/429)换下一把——复用 0.1.25 从 Tavily 提取出来
  的共享轮换环。两个 AI transport 都会重试 429、5xx 以及 transport/body 超时,
  每个逻辑调用最多 2 次,退避 250ms、再 1s。几条边界是刻意定死的:上游级
  (非 key 域)故障留在当前 key 上重试,不浪费另一把 key 的额度;换 key **不**
  重置重试计数,所以 key 数再多也不会把单次调用放大成无限尝试;`Retry-After`
  (秒数或 HTTP 日期)只在等待时间装得进剩余 deadline 时才遵守,**任何重试都
  不新增超时预算**;deadline 耗尽时已取到的信源结果仍可走兜底。OAuth 仍是
  单凭据、单次尝试路径。
- **上游会话 ID,供需要会话头的网关使用(closes #50)。**
  `GROK_SEARCH_SESSION_ID` / TOML `grok_session_id` / 远端头
  `X-Grok-Session-Id`,转发为 `x-opencode-session` 到 AI 上游(Responses 与本地
  chat-completions 都发,含 `doctor` 探针)。默认不生成 ID;未设或纯空白则整个
  头都不发;取值必须是可打印 ASCII 且无控制字符。同一会话请用同一个稳定 ID,
  `get_sources` 续页也要用同一个——缓存命名空间现在把网关 URL、key 与会话 ID
  一起做 SHA-256 前缀,会话之间的缓存页互不可见。多租户侧两条约束:HTTP server
  把自己环境里的 `GROK_SEARCH_SESSION_ID` 剥掉,operator 的会话 ID 永远不会变成
  远程调用方的默认值;诊断只暴露「是否已配置」(`session_id_configured`),不回显
  取值。不转发任意客户端头,也不改网关 URL 的既有校验。
- **按「答案是否用到」标注并排序信源,附可选的只列已用(#52)。** 信源新增
  `evidence` 字段:`"cited"`(答案引用了)/`"opened"`(Grok 打开过的页);原始
  搜索命中与补充源不带该字段(JSON 里直接不出现)。默认输出顺序改为
  引用(按引用顺序)→ Grok 打开过的页 → 补充源 → 其余搜索命中。
  `GROK_SEARCH_USED_SOURCES_ONLY=true`(TOML `used_sources_only`)则让
  `web_search` 只列前者加补充源,其余命中**仍留在会话缓存里**:`sources_count`
  照旧把它们算进去,`get_sources` 照旧能取。引用的识别口径:span 覆盖到答案
  文本的 `url_citation` annotation(OpenAI-compatible transport 上也接受无 index
  的 annotation),以及内联 `[[n]](url)` 链接;Perplexity 风格的扁平 `citations`
  列表无法判断是否真被引用,因此不做标注——在这类中转上开启该开关只会拿到
  补充源。
- **Exa `category` 过滤(#56)。** `web_search` 新增 `category` 参数,映射到 Exa
  的同名字段,取官方文档的六个值:`company`、`publication`、`news`、
  `personal site`、`people`、`financial report`。按 Exa 的接口限制,`company`
  与 `people` 不能与 `recency_days` 同用,`people` 还拒绝 `exclude_domains`,
  非法组合在调用任何 provider **之前**就失败。只有 Exa 支持该过滤,所以带
  `category` 的请求会跳过链上其余所有 provider——要么由 Exa 服务,要么没有补充
  源,绝不静默退回别家的未过滤结果。没配 `EXA_API_KEY` 时,原因(Exa 缺失/失败/
  空结果,以及每个被跳过的 provider)会写进零结果错误;Grok 仍答得出来时则落在
  一条 `no supplemental sources for category=…` 的 stderr 里。`publication` 除了
  限定 Exa 类别,还额外提示 Grok 偏好同行评审论文与 arXiv 预印本。
- **可配置的推理强度 `reasoning_effort`(#38)。** 三个入口:工具参数
  `web_search.reasoning_effort`(stdio + 远端 HTTP)、服务端默认
  (`GROK_SEARCH_REASONING_EFFORT` / TOML `reasoning_effort` / 远端头
  `X-Grok-Reasoning-Effort`),优先级为工具参数 > 头/环境变量/配置文件 > 省略
  (走 provider 默认)。取值 `low` / `medium` / `high` / `xhigh`,上游映射分别是
  Responses 的嵌套 `reasoning.effort` 与 chat-completions 的顶层
  `reasoning_effort`。非法的工具参数或头**保留**已配置的默认值而不是把它一起
  作废;非法的本地设置告警并省掉该字段。模型支持程度不一,上游可能直接拒绝某
  个取值。`doctor` 在 `grok.reasoning_effort` 下报告生效的服务端默认值。

### Fixed

- **output item 上的 `search_sources` 被整个忽略(closes #54)。** Grok Responses
  的 `web_search_call` output item 里带的 `search_sources` 此前不在采集路径上,
  于是经过代理网关时,明明上游给了来源,结果却是 `grok_parse_error` 或一条来源
  都没有。现在这些来源会被采集(包括只有来源、没有正文的响应),并且在 fallback
  路径上一路保留下来。
- **key 与会话 ID 不再漏进错误信息。** 上游错误文本里出现的任一已配置 key 和
  会话 ID(含其 JSON 转义形态)会被替换为 `<REDACTED>`——注意是**所有**已配置
  的 key,不只是当次用的那把,因为网关的报错可能回显任意一个。畸形 TOML 的解析
  诊断同样不再回显取值,只保留安全的类型与位置信息。
- **要求客户端自己跑搜索的网关,现在给出专项诊断(#37)。**
  OpenAI-compatible 网关返回空答案、同时要求客户端去调 `web_search` /
  `plugin_web_search` / `search_web` 时,错误从泛化的 parse 失败改为
  `grok_client_tool_call_required (<函数名>)`。这是**纯诊断**:服务端不执行
  客户端侧工具调用,也不发第二轮 chat-completions。要用这类网关,请换一个
  服务端执行搜索的网关,或改走信源兜底。

## 0.1.26 - 2026-09-09

### Fixed

- **Firecrawl 自建网关的路径被拼坏,且 v2 搜索成功也拿不到来源(#49)。**
  两个独立缺陷叠在一起:`FIRECRAWL_API_URL` 以 `/v2` 结尾时,归一化会再追加
  一个 `/v1`,变成 `/v2/v1`,自建网关收到的 search/scrape 路径根本不合法;
  即便路径对了,解析器只认 v1 的 `data` 数组,而 Firecrawl v2 把搜索结果按来源
  类型分组放在 `data.web` 下,于是 HTTP 200 的成功响应解析出零条来源。现在改用
  Firecrawl 专用的 URL 归一化:没有版本后缀的 base 默认补 `/v2`,显式写了
  `/v1` 或 `/v2` 的原样保留,网关自己的路径前缀也保留;解析端读 `data.web`,
  同时继续支持 v1 的 `data` 数组与扁平 `results`。请求体、Bearer 认证与 Grok
  侧的 URL 归一化均不变。
  **默认 API 版本随之从 v1 变为 v2**——仍部署在 v1 上的用户需要把
  `FIRECRAWL_API_URL` 显式设成以 `/v1` 结尾的值。

## 0.1.25 - 2026-08-27

### Fixed

- **stdio 传输改为并发处理请求,上限 8(#39)。** 此前请求循环严格串行:一条请求
  处理完才读下一行。上游一次 16–36 秒时,并行发起的第二个 `web_search` 要等
  32–72 秒才开始出结果,稳过 MCP 客户端自身的工具超时——客户端早已放弃,于是
  表现为**无输出、无错误的静默失败**。报告者直连网关压测 16/16 全过(含 3 并发),
  正好把故障定位在这里而非上游。现在请求随到随处理,按完成顺序应答(JSON-RPC
  允许,每条响应都带自己的 `id`)。

  两个取舍值得说明:响应由主循环写出,**处理器永远不碰 writer**,所以串行化是
  结构性的,不需要互斥锁,也不可能出现两条响应交错半行;上限用**暂停读取**实现
  而非拒绝请求,突发流量堆在管道里排队——无上限会让失控的客户端把上游打到
  限流,而那正是本次并发要缓解的问题。远程 HTTP 传输不受影响(它本就并发,
  有自己的 32 上限)。

- **信源链为空时,失败说明改为点明缺什么(#39)。** 一个 source provider 都没配时,
  每条普通搜索结果都被标注 `_Failed to retrieve: no_specialist_match_`——指错了
  子系统。specialist extractor(GitHub / StackExchange / arXiv / Wikipedia)**不需要
  任何 key**,只是没匹配上这个 URL;真正缺的是能抓取它的 source provider。
  #39 的报告者正是据此写出了整篇「specialist key」的分析。空链现在明说缺什么并
  列出可配置的 key;链非空时措辞逐字不变。此外,原先泛化抓取那一支会把自己的
  错误整个丢弃、只回显 specialist 的结果,informative 的那一半在任何人读到之前
  就没了。

### Added

- **`doctor` 报告配置文件的下落(#35)。** 用户设了 Exa key 和自定义 endpoint,
  `doctor` 却显示 `EXA_API_KEY not configured` 且 endpoint 是默认值,而报告里没有
  任何线索能区分:文件根本没找到 / 找到了但被整体拒绝 / 读到了而 key 确实没配。
  严格解析本身是有意为之(一个未知键作废整个文件,而不是半应用),这一点不变;
  错的是拒绝的唯一说明写在 **stderr**,而 MCP 客户端会把 stderr 吞掉——一个拼错
  的键就让所有设置静默回落到默认值。现在 `doctor` 输出 `config_file`
  三态(`absent` / `loaded` / `rejected`,拒绝时附原因),被拒文件里的值不会外泄。

### Changed

- **多 key 轮换环提取为共享模块。** 原先私有于 Tavily provider,AI 上游要用就得
  复制一份或跨 provider 取用。行为零变化:`tavily.rs` 只多了一行 import,解析规则、
  随机起点、共享游标与 key 范围状态码集合逐字节不变,既有轮换集成测试断言未改动
  且全绿。为 #13(分隔符健壮性)与 #14(AI 上游轮换)铺路。

## 0.1.24 - 2026-08-05

### Added

- **可插拔的补充源链(source chain),新增 TinyFish 与 Exa 两个 provider。**
  借鉴 smart-search 的 capability-chain 设计,把原先硬编码的 Tavily(primary)+
  Firecrawl(fallback) 两槽位泛化为有序 provider 链:补充源与 generic fetch 按
  链序尝试,第一个返回可用结果的 provider 胜出。默认链序为
  `tavily → exa → tinyfish → firecrawl`(仅遍历已配置的 provider),
  `GROK_SEARCH_SOURCE_PROVIDERS` 可显式重排/裁剪(非法名启动即报错)。
  - **TinyFish**(closes #12):免费 Search & Fetch(不耗 credits,免费档限速
    30 req/min),`TINYFISH_API_KEY` 一把 key 同时驱动
    `api.search.tinyfish.ai`(GET)与 `api.fetch.tinyfish.ai`(POST,JS 渲染 +
    PDF 抽取)。domain 过滤走官方专用参数 `include_domains`/`exclude_domains`
    (`site:`/`-site:` 操作符上游已标记为 domain filtering 的 deprecated 路径,
    会与用户 query 自带语法冲突),`recency_days` 映射为 `recency_minutes`。
  - **Exa**:语义(embeddings-first)检索,原生支持
    `includeDomains`/`excludeDomains`/`startPublishedDate`,fetch 走
    `/contents`。按量计费,适合描述式查询、论文与官方域名发现。
  - 远端 HTTP 传输新增 `X-Tinyfish-Api-Key` / `X-Exa-Api-Key` 两个
    per-request 头;server 端环境变量同名 key 照旧被剥离,不会泄入租户请求。
  - 来源标签泛化为 `{provider}_enrichment` / `{provider}_fallback`
    (如 `exa_enrichment`、`tinyfish_fallback`);tavily/firecrawl 的既有标签、
    filters 门控(带 domain/recency 过滤的请求跳过 Firecrawl)与 #31 的
    零结果诊断语义全部保持不变。
  - `doctor` 新增 `exa`/`tinyfish` 探针节点与 `source_chain` 字段,报告
    生效的链序。
  - 链遍历受请求全局 deadline(`GROK_SEARCH_TIMEOUT_SECONDS`)约束:某个
    provider 挂起不会让后续每一位各拿一份完整超时,把总预算按链长翻倍。
    `web_fetch` 直连路径同样按 D-02 收口——入口算一个 deadline,专项抽取器
    与 generic 链共享(此前该路径完全无 deadline,专项与每个 provider 各吃
    一份完整 client timeout)。
  - `web_map` 是独立能力而非链上一环:即使 `GROK_SEARCH_SOURCE_PROVIDERS`
    把 Tavily 排除出补充源链,只要配了 `TAVILY_API_KEY`,map 依旧可用。
  - HTTP 模式在 bind 监听端口**之前**校验 `GROK_SEARCH_SOURCE_PROVIDERS`,
    非法名不会变成"进程起来了但每个请求都失败"。

## 0.1.23 - 2026-08-01

### Added

- **`web_fetch` 新增 GitHub Release 专项抽取器(`source_type: github_release`)。**
  此前 release 页只能走 generic 抓取,而 GitHub 前端是 JS 渲染的,抓到的多为
  "{{ message }}"、fork/star 按钮等模板噪音(实测 original_length 仅 ~1.4k,
  release notes 基本丢失)。现在 `/releases/tag/<tag>` 与 `/releases/latest`
  两类 URL 改走 GitHub REST API(`GET /repos/{owner}/{repo}/releases/tags/{tag}`
  / `…/releases/latest`),输出 tag、发布日期、作者、prerelease 标记与完整
  release notes Markdown。复用 `GITHUB_TOKEN` 认证(未配置时走匿名限流路径);
  API 失败时按既有语义回退 generic 并携带 `fallback_reason`。release 列表页
  (`/releases`)与资产下载链接(`/releases/download/…`)保持 generic 路径不变。

### Fixed

- **`tavily_enrichment` 补充来源不再混入与查询无关的低质页面。** `web_search`
  把用户的自然语言 query 原样透传给 Tavily,长句易被单个通用词带偏——实测
  "latest rmcp Rust MCP SDK release version and what changed" 返回的 5 条补充
  结果全是 "latest" 的词典释义页与新闻门户首页(Tavily 自身相关性 score 仅
  0.030–0.040,正常在题结果 ≥ 0.49),此前解析层丢弃 score 字段照单全收,
  垃圾页面以 `tavily_enrichment`/`tavily_fallback` 身份进入输出并浪费
  enrichment 抓取与响应预算。现在 `normalize_tavily_results` 丢弃 score <
  0.1 的搜索结果:全部被过滤时 speculative 预取自然落到 Firecrawl 兜底,
  无 score 的条目(map 端点、API 演进)照旧保留,`web_map` 行为不变。
  同时收紧兜底语义(Codex 评审):Firecrawl 完全无视
  include/exclude_domains 与 recency_days,带这些约束的请求不再落入
  Firecrawl——约束请求 Tavily-or-nothing,不会静默拿到未过滤的补充来源。
- **fallback 路径的 Firecrawl 来源 `provider` 标签从 `firecrawl_enrichment` 修正为
  `firecrawl_fallback`。** Grok 失败或不可验证、且 Tavily 无结果时,Firecrawl 兜底
  来源此前被标为 `firecrawl_enrichment`,与同一响应的 `search_provider=source_fallback`
  / `fallback_used=true` 自相矛盾——标签语义是「provider 名 + 路径后缀」,
  `_enrichment` 仅指 Grok 成功后的补充来源,按后缀区分补充/兜底的客户端会把兜底
  来源误判为补充来源。该错位源自最初 firecrawl 分支硬编码标签、忽略路径参数,
  后续重构机械保留。现修正标签并补 fallback 路径 provenance 测试,
  docs/ARCHITECTURE.md 的 provenance 枚举同步新增 `firecrawl_fallback`。
- **兜底一条来源都没拿到时,`web_search` 不再返回「成功但空」的结果——改为报错。**
  Grok 上游挂掉后走 `finalize_fallback`,若 Tavily/Firecrawl 也没产出任何来源,
  此前仍返回 `Ok`:`sources_count: 0`、无 `isError`,正文写着「Source fallback
  returned 0 source(s); evaluate them directly」——而一条来源都没有,原始 Grok
  文本在这条路径上也是被丢弃的。客户端模型把它读成「工具是好的,只是这次没搜到」,
  于是换个措辞重试,每次都走同一条死路径拿到同样的空壳成功,形成无限重试循环
  (用户实测复现)。现在这种情况返回 `GrokSearchError::Provider`,消息里带上
  进入兜底的原因(如 `grok_provider_error`)、每个来源 provider 各自发生了什么,
  以及「怎样才能改变结果」的明确指引。`GROK_SEARCH_FALLBACK_SOURCES=0` 导致截断
  为空的情况单独给出自己的原因。兜底拿到来源时行为完全不变。十一处 Codex 评审
  采纳:(1) metadata-only 的 Grok 响应(有引用无正文,`grok_content_empty`)
  其引用是真实证据,现合并进兜底结果而非连同报错一起丢弃——此前该路径本就
  静默丢弃 `response.sources`,现按成功路径同样的 `grok_responses` 标签保留;
  (2) provider 错误会原样引用上游响应体(可为任意大的 HTML 错误页),而这些
  诊断现在走的是不受响应预算约束的错误通道,故每条 note 截断至 300 字符;
  (3) 补救建议按 note 三态给出而非一刀切——provider 正常返回空结果(或因
  filters 被有意跳过 Firecrawl)说「换 query 或放宽 filters」;fan-out 被配置
  关掉(两个 budget 都为 0,或 `*_ENABLED` 关闭)说「开启 provider 或调大
  `GROK_SEARCH_FALLBACK_SOURCES`」;只有缺 key 或上游报错才说「修凭据/上游」。
  此前把「配置主动关掉」和「上游坏了」混为一类,会让运维去查根本没问题的凭据。
  (4) 混合情形改为**组合**而非单选优先级:Tavily 正常返回空、Firecrawl 缺 key
  时,换个 query 仍可能从 Tavily 拿到结果而无需动 Firecrawl 的凭据,故两条建议
  同时给出;只有在**没有任何 provider 正常作答**时才附上「原样重试无用」这句
  ——那正是打断死循环所需的信号。(5) `url` 为空串的结果不再算作 provider 成功:
  两个 normalizer 都只拒绝缺失/非字符串的 `url`(空串照收),而 `merge_sources`
  下游会把空 URL 全部丢弃,此前会导致 notes 连同"成功"一起被丢、最终错误消息
  谎称「no source provider was consulted」。现在要求至少一条可用 URL,否则记为
  「results carried no usable URLs」。(6) `FALLBACK_SOURCES=0` 的判定改为直接读
  配置,不再附加「provider 曾返回过结果」这个条件:`extra_sources` 非 0 时 fan-out
  照跑,provider 返回空则原本会掩盖掉真正的原因、转而建议「换 query」——可
  `truncate(0)` 会把任何结果清空,那条建议在该配置下**永远**不可能奏效。现在
  budget 为 0 时一律优先报告它,同时保留 provider 的诊断。(7) 承 (6) 之后,能走到
  `fallback_remediation` 的 `Config` note 只剩「provider 被 `*_ENABLED` 关掉」
  一种(fan-out disabled 必然伴随 budget=0,已被前置分支拦截),而调大 budget
  并不能把关掉的 provider 变出来,故该建议里去掉这半句。(8)「原样重试无用」
  改为「原样重试会以同样方式失败,直到上述状况解除」:Grok 超时/5xx 会自行恢复,
  绝对化的断言不成立;但对正在死循环的客户端模型,「此刻重试不会有变化」这个
  信号必须保留——这正是本次修复的目的。(9) filters 跳过 Firecrawl 那条 note 不再
  无条件记为「正常空结果」:只有 Firecrawl 确实配好时,「放宽 filters」才是真能
  奏效的补救;若 Firecrawl 本就没配或被关掉,放宽 filters 也够不到任何 provider,
  此时改记为对应的不可用 note(两条事实都保留:被 filters 跳过 + 本来也不可用)。
  (10) 空 URL 改为**过滤**而非仅**判定**:此前 `[空, 有效]` 这样的结果会整体
  通过判定,随后 `truncate(budget)` 先执行、`merge_sources` 丢空 URL 后执行——
  budget=1 时那条有效来源会被空条目挤掉,整个请求以硬错误告终(enrichment 主
  路径同理,该问题早于本 PR 存在)。现在在构造 `RawSources::found` 前就滤掉空
  URL,截断只作用于确定能存活的来源。(11) 空白的 `TAVILY_API_KEY` /
  `FIRECRAWL_API_KEY` 归一化为「未配置」:此前 `Some("")` 会照常构造出 provider,
  那个 provider 只能对每次调用 401,而所有可用性判断(含本次新增的 filters 闸门、
  以及 `doctor`)都会把它报成「已配置」。相邻字段(`grok_auth_file`、
  `openai_compatible_*`)本就有这层过滤,两个 source key 是漏了;现补齐并按
  `trim()` 判断——全空白的 key 不比空串更可用。
- **兜底为什么没产出来源,现在能看见了。** `fetch_raw_extra_sources` 此前用
  `if let Ok(...)` 把 provider 错误整个吞掉,运维无从区分「key 没配」「provider
  被开关关掉」「429/432 限流」「本来就没结果」「带了 filters 所以跳过 Firecrawl」。
  现在每条失败路径都记录成一句 note(如 `tavily: provider error: Tavily returned
  HTTP 432 …`、`firecrawl: no API key (FIRECRAWL_API_KEY for stdio,
  x-firecrawl-api-key header for the HTTP transport)`、`firecrawl: skipped
  (request carries domain/recency filters …)`),汇总进上面那条错误消息。
  note 只含 endpoint 与上游响应体,不含任何凭据。
- **HTTP 传输启动时,会对被忽略的服务端凭据环境变量告警。** 远程传输按设计
  剥离服务端的 `TAVILY_API_KEY` / `FIRECRAWL_API_KEY` 等(凭据只来自请求头),
  但此前是静默剥离:自托管者在 docker-compose 里配好 key,服务端看起来一切正常,
  实际每个请求都在没有任何兜底 provider 的状态下跑,且没有任何线索指向原因。
  现在 `run_http` 启动时对每个存在的被剥离变量打一行 warning,并指明应改用哪个
  请求头(如 `x-tavily-api-key`)。只打变量名与请求头名,绝不打值。

## 0.1.22 - 2026-07-22

### Added

- **发版产物新增 HTTP 服务端形态(免本机编译)。** 此前 GitHub Release / npm 的
  全部二进制均为 stdio-only(HTTP 传输在编译期 feature 门控),想自托管远程
  MCP 只能源码编译——低内存/小硬盘的 ARM 板(如 RK3399)上极易 OOM、爆盘。
  现在 tag 发版额外产出:(1) `grok-search-rs-http_Linux_{x86_64,aarch64}.tar.gz`
  静态 musl 服务端二进制(`--features http` + `release-http` profile),下载
  即可 `--http` 起服;(2) 多架构(amd64/arm64)运行时镜像推送到
  `ghcr.io/episkey-g/grok-search-rs`(`X.Y.Z` + `latest` 标签,基于
  `Dockerfile.deploy`),`docker pull` 即得对应架构。macOS/Windows 资产保持
  stdio-only 不变。

## 0.1.21 - 2026-07-21

### Fixed

- **`grok_responses` 来源的 `title`/`published_date` 不再几乎恒为 null(#21)。**
  多数 Grok 引文以裸 URL 或内联 `[[n]](url)` 形式到达,结构上不携带元数据;
  少数结构化 annotation 甚至把引文序号("1"、"2")当作 title。现在解析层拒收
  纯数字/单字符的垃圾 title,enrichment 阶段在抓取正文的同时回填缺失元数据:
  title 优先取源提供商的结构化字段(Tavily extract 的 `title`、Firecrawl 的
  `metadata.title`),否则回退到正文首个 Markdown 标题;published_date 仅在
  提供商返回时回填(Firecrawl `publishedTime` / `article:published_time`)。
  只回填 None 字段,上游真实元数据永不覆盖;抓取失败与未 enrich 的尾部来源
  保持诚实的 null。`SourceProvider::fetch` 相应改为返回结构化 `FetchedPage`
  (content + title + published_date),`web_fetch` 行为不变。

### Added

- **`Dockerfile.deploy` 多平台镜像(amd64/arm64)。** 运行时镜像按 BuildKit 的
  `TARGETPLATFORM` 从 `dist/<os>/<arch>/` 选取预编译 musl 二进制;新增
  `scripts/build-deploy-dist.sh` 用 cargo-zigbuild 一键交叉编译并装配 `dist/`
  布局,`docker buildx build --platform linux/amd64,linux/arm64` 即可产出多架构
  镜像,单平台 `docker build` 仍跟随宿主架构(构建上下文由
  `Dockerfile.deploy.dockerignore` 收敛为仅 `dist/`)。

### Changed

- **MCP `web_search` 不再暴露 `model` / `platform` 入参(#15)。** 此前工具 schema
  把这两个字段作为无约束的自由字符串开放给调用方 LLM,客户端模型会自行填写——
  例如把 `model` 填成并不存在的 `grok-4`——从而覆盖运营方在 `GROK_SEARCH_MODEL`
  配置的默认模型,并把无效模型名透传给上游。现在 schema 不再声明这两个参数、
  服务端也忽略任何传入值:Grok 模型只由运营方配置(`GROK_SEARCH_MODEL`)或按
  请求的 `X-Grok-Model` 头决定,不再受调用方 AI 影响;focus platform 同理不再
  由 AI 指定。

## 0.1.20 - 2026-07-21

### Added

- **`X-Grok-Model` 请求头(远程 HTTP)。** 调用方可按请求指定 Grok 模型名,与
  `X-Grok-Base-Url` 配套(模型 id 因网关而异);缺省沿用运营方默认模型。

### Fixed

- **`web_fetch` 失败原因不再误报为配置缺失。** 通用 URL 抓取在"主源
  (Tavily)已配置但抓取失败、且无 Firecrawl 兜底"时,此前会误报
  `missing required config: TAVILY_API_KEY or FIRECRAWL_API_KEY`;现在透传
  真实的 provider 错误(或明确的空内容提示),仅在两个供应商都未配置时才报
  配置缺失。

## 0.1.19 - 2026-07-21

### Changed

- **移除网关白名单,任意公网网关直连。** 远程 HTTP 调用方的 `X-Grok-Base-Url`
  不再受 `GROK_SEARCH_ALLOWED_GROK_URLS` 白名单限制(该环境变量现为空操作),
  任意 **https、公网** 的 Grok 兼容网关配上自己的 key 即可使用,与本地 stdio
  的"任选网关 + 对应 key"自由一致。文档示例同步改为通用网关占位符。

### Security

- **调用方网关的 SSRF / 滥用防线**(替代白名单;仅作用于远程 HTTP 路径):网关
  host 必须解析为公网地址,且出站连接**钉在校验过的 IP** 上(封 DNS 重绑定
  TOCTOU);网关请求不跟随重定向;强制 https(防 bearer key 明文外泄);凭证
  检查先于任何网关 DNS(未鉴权请求不触达解析器);所有 SSRF 校验的 DNS 解析受
  有界信号量与 5s 超时保护(挂起的 getaddrinfo 线程有硬上限,超限 503)。钉
  IP 的无重定向 client 仅用于 Grok 网关请求,Tavily/Firecrawl/网页抓取仍走共享
  受限 client(重定向逐跳复检)。
- **租户缓存命名空间纳入网关。** `get_sources` 的租户标签由"key 哈希"改为
  "网关 URL + key 哈希"——任意网关下,两个网关可能签发相同的 key 字符串,不再
  会因此共享缓存命名空间(stdio 行为不变)。

## 0.1.18 - 2026-07-20

### Added

- **远程 Streamable HTTP 传输(可选,多租户 BYO-key)。** 通过 `http` Cargo
  feature 开启(`--features http`,以 `--http` / `GROK_MCP_BIND` 启动),把同一套
  工具暴露为远程 MCP 服务:单端点 `POST /mcp`,按客户端 `Accept` 返回
  `application/json` 或单事件 SSE 流(Streamable HTTP 内容协商)。每个请求用
  `X-Grok-Api-Key` / `X-Tavily-Api-Key` / `X-Firecrawl-Api-Key`(可选
  `X-GitHub-Token`)携带各自的 key——服务端不存任何凭据、缺必需 key 直接 401、
  OAuth 仅限 stdio。**默认 stdio 构建逐字节不变**(不链接 axum、运行时不变)。
- **多网关白名单。** 远程调用方可用 `X-Grok-Base-Url` 头在运营方
  `GROK_SEARCH_ALLOWED_GROK_URLS` 白名单内切换 Grok 兼容网关,获得与本地一致的
  "任选网关 + 对应 key"自由,又不会沦为开放 SSRF 代理。
- **Docker 部署。** 随附 `Dockerfile`、`Dockerfile.deploy`(仅拷贝预编译静态
  musl 二进制,适合低内存主机)、`docker-compose.yml` + `Caddyfile`(Caddy 自动
  HTTPS + 按路径路由 `/<service>/mcp`)。

### Security

- 远程 HTTP 路径加固(均不影响本地 stdio):`web_fetch`/`web_map` 的 SSRF 守卫
  (scheme 白名单 + IP 字面量/DNS 解析后的公网校验),重定向对 IP 与 hostname
  都校验(防 DNS-rebinding);每租户缓存命名空间;`doctor` 脱敏降为 set/unset;
  数字入参钳制(`web_fetch` 缺省也强制 `max_chars` 上限);64 KB 请求体上限;
  并发上限(超限 429);Streamable HTTP 协议版本头校验(不支持返回 400)。

### Changed

- `web_search` 整包响应预算 `response_max_chars` 默认从 60000 降到 45000,贴合
  MCP 客户端 token 上限(序列化后)。
- Tavily 多 key 环的起始游标改为随机,让"每请求重建 provider"的远程租户也能
  跨请求把负载均摊到各 key(本地 stdio 的持久轮询不变)。

## 0.1.17 - 2026-06-12

### Added

- **Grok Responses transport 兜底抽取内联 `[[n]](url)` 引用。** 经代理 /
  OpenAI 兼容网关转发的 Responses 端点常把真实搜索引用以内联 Markdown 写进
  回答正文而非结构化 citation 字段,此前这些 source 在 Responses transport
  下整体丢失。手写扫描器从 chat-completions 适配器的私有函数提升为
  `adapters::sources::extract_inline_bracket_citations` 共享函数(带
  provider 标签参数),两条 transport 复用;在结构化路径之后运行,
  `dedupe_sources` 将重复项折叠进更丰富的结构化条目。
- **Tavily 多 key 轮询。** `TAVILY_API_KEY` / `tavily_api_key` 接受逗号分隔的
  key 列表(`tvly-a,tvly-b`),单 key 配置零变化。多 key 时每个请求按共享
  原子游标 round-robin 选起始 key,把 credit 消耗均摊到所有 key;遇到
  key 维度错误(HTTP 401/403 无效鉴权、429 速率限制、432 套餐配额耗尽、
  433 PAYG 限额,均出自 Tavily 官方错误码表)自动换下一个 key 重试,每
  key 至多一次;超时/5xx 等上游故障不轮转,避免无谓加倍延迟。轮转时仅向
  stderr 打印 key 序号与状态码,绝不打印 key 本身。
- `http.rs` 新增 status-aware 变体 `post_json_with_status`(返回
  `HttpFailure { status, error }`),`post_json` 改为其丢弃 status 的薄
  包装,其余 provider 行为零变化。

### Docs

- README 补录 0.1.16 响应预算特性(Features 新增 bullet;配置表补
  `GROK_SEARCH_MAX_INLINE_SOURCES` / `GROK_SEARCH_RESPONSE_MAX_CHARS`;
  Tools 表补 `web_search` `response_format` 与 `get_sources`
  `offset`/`limit` 分页)。docs/CONFIGURATION.md 新增 Response budget
  小节与 TOML 键映射(`max_inline_sources` / `response_max_chars`)。

## 0.1.16 - 2026-06-11

### Added

- **`web_search` 响应预算,杜绝超大返回打爆 MCP 客户端 25k token 上限。**
  对齐 Tavily/Exa/官方 fetch server 的"默认小响应 + 显式截断提示 + drill-down
  通道"模式:
  - 内联正文只填充前 `max_inline_sources` 个 source(默认 5,env
    `GROK_SEARCH_MAX_INLINE_SOURCES`);其余 source 仅返回元数据,需要原文时用
    `web_fetch(url)` 跟进。此前 Grok 返回 20+ 引用时会全部内联(每条最多
    15k 字符),单次响应可超 300k 字符。
  - 整响应字符预算 `response_max_chars`(默认 60000,env
    `GROK_SEARCH_RESPONSE_MAX_CHARS`),按真实载荷计权(答案 + 各 source 的
    元数据与内联正文):超预算时先从尾部 source 截断/省略正文,被截断的
    source 携带指引注记(`web_fetch(...)` / `get_sources(...)`);元数据本身
    溢出时(宽调研 query 下 Grok 可返回 50+ 引用)继续从尾部丢弃整条
    source(至少保留 1 条),输出新增 `truncated` 字段。会话缓存始终保留
    全量内容,按需取回不丢失。实测原 317k 字符的响应降至 ~62k。
  - `get_sources` 支持 `offset`/`limit` 分页(借鉴官方 fetch server 的
    `start_index` 续读模式),输出新增 `total_sources`、`offset`、
    `next_offset`、`truncated` 字段。
  - `web_search` 新增 `response_format`(`"concise"` | `"detailed"`,
    Anthropic 工具设计指南推荐的枚举):`concise` 只返回综合答案 + source
    元数据;显式传入时优先于遗留的 `include_content`。非法取值报
    `invalid_params`。

## 0.1.15 - 2026-06-08

### Changed

- **`web_search` 降级原因细分。** Grok 调用失败时 `fallback_reason` 不再一律
  归为 `grok_provider_error`,而是按错误类型区分:`grok_timeout`(超时)、
  `grok_auth_error`(鉴权)、`grok_parse_error`(响应解析失败),其余仍为
  `grok_provider_error`,便于排查降级到底是限流/超时还是上游故障。

## 0.1.14 - 2026-06-05

### Added

- **Source extraction pipeline for `web_fetch`.** GitHub issues/PRs,
  StackExchange/MathOverflow questions, arXiv abstracts, and Wikipedia articles
  now route through specialist extractors that return clean, structured Markdown
  (titles, state/labels, accepted-answer ordering, abstracts, vote-sorted
  answers) instead of a generic page scrape. Non-matching URLs fall back to the
  existing Tavily → Firecrawl chain. `web_fetch` output gains two fields:
  `source_type` (`github_issue` | `github_pull` | `stackexchange` | `arxiv` |
  `wikipedia` | `generic`) and `fallback_reason` (set only when a matched
  specialist failed and the generic path was used).
- **`web_search` 内联富化(opt-in `include_content`)。** 开启后,对返回的 top
  sources 复用同一套提取管道补全正文,受 `enrich_concurrency` 与全局 deadline
  约束,保持"每次 web_search 仅一次源 provider 调用"契约不变。`Source` 新增
  `content` 字段(`skip_serializing_if` 缺省不输出)。
- **新配置项:** `GROK_SEARCH_SOURCE_MAX_ANSWERS` / `GROK_SEARCH_SOURCE_MAX_COMMENTS`
  (StackExchange/GitHub 折叠上限)、`GITHUB_TOKEN`(鉴权抓取,提升 GitHub API
  限额)、`GROK_SEARCH_ENRICH_CONCURRENCY`(并发富化,clamp 1..5)、
  `GROK_SEARCH_ENRICH_MAX_CHARS`。
- `doctor` 与 `redacted_diagnostics` 报告 `github_token` 的 `set | unset` 状态。

### Fixed

- **StackExchange / MathOverflow `web_fetch` 返回原始 HTML 而非 Markdown。** 提取器
  优先读 `body_markdown`,但 API 用 `filter=withbody` 调用,只会返回渲染后的 HTML
  `body`,markdown 分支从未触发。改用确定性自定义 filter(`base=withbody` +
  `question/answer.body_markdown`),`<p>` / `<pre><code>` 结构性 HTML 消除。
- **StackExchange `body_markdown` 携带 HTML 实体**(`&lt;` `&gt;` `&quot;`
  `&#39;` `&#233;`),污染代码块(`c &lt; arraySize`)与正文(`Poincar&#233;`)。
  新增纯函数 `decode_entities`(named `lt/gt/amp/quot/apos` + 十进制/十六进制
  数值引用),在 body / title / 作者名处解码;未知实体与裸 `&` 原样保留。
- hand-written `Config` `Debug` 实现对密钥脱敏。

### Performance

- **StackExchange 的 question 与 answers 两个端点并发抓取(`tokio::join!`)。**
  二者无数据依赖(answers URL 仅由 `id`/`site` 构造),改并发后实测
  StackExchange 614ms → 369ms(−40%)、MathOverflow 578ms → 294ms(−49%);
  question 仍强制、answers 仍 best-effort,行为不变。

### Internal

- 新增 `sources` 模块:`SourceExtractor` trait、`SourceRouter`(有序首匹配)、
  统一入口 `resolve_content`。
- 新增依赖:`quick-xml`(arXiv Atom 解析,不解析 DTD/外部实体,无 XXE 风险)、
  `percent-encoding`(Wikipedia 标题安全编码);`tokio` 启用 `time` feature
  支撑富化 deadline。
- 五个提取器均带离线 fixture 单测;SE 端点 URL 构造抽为纯函数并钉死
  `body_markdown` filter,防止 HTML 回归。

### Notes

- 部分 StackExchange 答案的 `body_markdown` 含作者手写的内联 HTML(`<a>`、
  `<br>`、`<blockquote>` 等)——SE markdown 语法本就允许,按忠实原文保留。
- 0.1.12 / 0.1.13(Grok OAuth 登录模式、SSE 帧解析加固)此前已发布 tag 但未在本
  文档登记;此条目不追溯补录。

## 0.1.11 - 2026-05-16

### Added

- OpenAI-compatible chat/completions transport (`OPENAI_COMPATIBLE_API_URL` / `_KEY` / `_MODEL`). When `GROK_SEARCH_API_KEY` is unset and the new triple is set, the client talks to `/v1/chat/completions` instead of `/v1/responses`. Source extraction covers OpenAI annotations, Perplexity-style citations, top-level `search_sources`, and inline `[[n]](url)` markers.
- `Config::transport` enum (`Responses` | `ChatCompletions`) decided at startup from the configured env-var groups.
- 跨平台配置路径解析：Windows（PowerShell / cmd）下自动回退到 `%USERPROFILE%\.config\grok-search-rs\config.toml`，无需再手动设置 `$env:HOME`。Unix / macOS / Git Bash 沿用 `$HOME/.config/...`，行为零变化。`grok-search-rs --init` 在三平台均一键直跑。
- `config::config_path_for(env_map)` 公共测试入口，便于注入式断言跨平台路径解析。

### Fixed

- `SearchService::build_search_request` 过去把 `config.grok_model` 硬塞进每个 `SearchRequest`，导致 ChatCompletions transport 下 `OPENAI_COMPATIBLE_MODEL` 被悄悄屏蔽——网关收到的是 Grok 专属模型 ID。`doctor()` 也同病，硬编 `"grok_responses"` 与 `grok_model`。现改为构造期由 `config.transport` 一次性解析 `default_model`（Responses → `grok_model`；ChatCompletions → `openai_compatible_model`，缺省回落 `grok_model`），`build_search_request` / `probe_grok` / `doctor()` 统一复用；`WebSearchInput.model` 显式覆盖仍优先。`doctor()` 同步按 transport 返回真实 `api_url` 与强制 `x_search_enabled=false`（该 flag 在 chat 路径本就被忽略）。
- Windows 下 `grok-search-rs --init` 报错 `cannot resolve config path: HOME is unset...` —— 根因是 PowerShell/cmd 默认无 `HOME` 变量，现已改为优先 `HOME`、回退 `USERPROFILE`，错误信息同步更新。

### Notes

- `x_search_enabled` is silently ignored on the Chat-Completions transport (warned once at startup).
- No new crates added.

## 0.1.10 - 2026-05-16

### Fixed

- `web_search` 在指向 OpenAI-Responses 兼容网关（LiteLLM / OneAPI / vLLM 等）时，因上游默认返回 SSE 流（`Content-Type: text/event-stream`，首字节 `e`），`post_json` 的 `serde_json::from_slice` 抛出 `invalid Grok Responses JSON: expected value at line 1 column 1`，导致 Grok 通道整体失败、回退到 Tavily-only 结果。修复：`to_grok_responses_payload` 在请求体显式声明 `"stream": false`，迫使兼容网关返回同步 JSON。xAI 官方 `/v1/responses` 不识别该字段会静默忽略，对官方端点零影响。感谢 @bigsuperangel（#1）。

## 0.1.9 - 2026-05-16

### Added

- 全局配置文件支持：`~/.config/grok-search-rs/config.toml` 一次设定，所有 MCP 客户端共享，免去逐个 client 重复填 `env`。路径可由 `GROK_SEARCH_CONFIG=/abs/path` 覆盖。
- 优先级链：**进程 env > 配置文件 > 内置默认**，per-client `env` 仍可临时覆写文件设置。
- 配置文件支持全部 16 个键（`grok_api_key` / `grok_model` / `tavily_api_key` / `firecrawl_api_key` / `default_extra_sources` / `timeout_seconds` / …），键名为对应 env 变量的 snake_case 形式；未知键会被拒绝，杜绝拼写错误静默丢失。
- 新增 `grok-search-rs --init` 子命令：幂等地写入带注释的模板到解析后的配置路径，所有键默认注释掉——空模板与"无配置文件"等价，绝不静默覆盖默认值。
- 交互式 onboarding（直接执行二进制时）：检测到配置文件缺失时，自动追加 `--init` 提示。
- 新增 `Config::load_from(env_map)`、`config::config_path()`、`config::write_template(path)` 公共 API。

### Internal

- 新增 `toml = "0.8"` 依赖（仅 `parse` feature，约 4 个传递 crate）。
- 配置加载新增 6 条集成测试：文件供值、env 覆盖、文件缺失、全键映射、`--init` 幂等性、空模板不改默认行为。

### Performance

- `web_search` 改为投机并发：`tokio::join!` 同时发起 Grok 与 Tavily 检索，总延迟由 `sum(Grok, Tavily)` 降为 `≈ max(Grok, Tavily)`；通过 `count = max(extra_sources, fallback_sources)` 一次取够、按路径裁剪复用，**保持"每次 web_search 仅一次源 provider 调用"契约**。
- 三家 provider（Grok / Tavily / Firecrawl）共享单个 `reqwest::Client`，启用 `gzip`、`pool_idle_timeout=90s`、`tcp_keepalive=60s`、`tcp_nodelay`；TLS 会话与连接池跨 host 复用。
- HTTP 响应解析切 `bytes()` + `serde_json::from_slice`，省去一次完整 UTF-8 校验扫描。
- `apply_fetch_limit` 改单次 `char_indices` 截断，UTF-8 文本由三遍扫描压到一遍。
- `Source.provider` 字段由 `String` 切 `Cow<'static, str>`：所有内部标签都是 `'static`，逐源省去一次堆分配。
- `SourceCache` 内部存 `Arc<Vec<Source>>`：cache get/set 在 mutex 内仅做引用计数，临界区由 O(N) 深拷降为 O(1)。
- Tavily search 请求体改 serde 派生结构体：消除 `json! + as_object_mut + insert` 多次临时 String 分配。
- `session_id` 编码改栈缓冲（`uuid::fmt::Simple::encode_lower` 写 `[u8; 32]`），省两次 String 分配。

### Changed

- tokio runtime flavor 由 `multi_thread` 切 `current_thread`：MCP stdio 服务本就单流，去掉 N 个 worker 线程降低稳态 RSS（预期 0.3~0.8 MB）。
- `[profile.release]` 启用 `panic = "abort"`：移除 unwind 表，release 二进制由 3.0 MB 降至 **2.5 MB（−16.6%）**。
- `reqwest` 启用 `gzip` feature。

### Internal

- 新增 `GrokResponsesProvider::with_client` / `TavilyProvider::with_client` / `FirecrawlProvider::with_client` 构造路径，旧 `new(.., timeout)` 签名保留以兼容下游集成。
- 新增 `RawSourceOrigin` 枚举与 `enrichment_label` / `fallback_label` 自由函数，把"取源"与"打路径标签"解耦。
- 测试新增 3 条契约：`get_sources_returns_same_payload_repeatedly`、`web_search_speculation_serves_enrichment_with_one_source_call`、`source_provider_field_accepts_static_str_via_cow`。

### Verified

- `cargo test --all`：34 passed / 0 failed
- `cargo clippy --all-targets -- -D warnings`：零警告
- MCP stdio 烟测：`initialize` + `tools/list` 协议握手通过，五工具齐全
- 所有公共 MCP tool 输入 / 输出 schema **零变更**

## 0.1.7 - 2026-05-15

### Added

- `web_search` 新增 `recency_days` / `include_domains` / `exclude_domains` 输入参数：Tavily 端真过滤（`days` + `topic=news` 及 include/exclude 域名），Grok 端以软提示形式注入 prompt。
- `web_fetch` 新增 `max_chars` 输入参数与 `GROK_SEARCH_FETCH_MAX_CHARS` 环境兜底；返回结构扩展为 `{url, content, original_length, truncated}`，便于 LLM 感知截断。

### Changed

- `web_search` 输出回炉：撤掉懒加载契约与 `sources_preview` 字段，改为常驻 `sources: [...]`——成功路径返回 Grok 原生 + Tavily 补强 merge 后的完整列表；fallback 路径返回 Tavily 兜底的完整列表。每条含 `{url, provider, title?, description?, published_date?}`。`session_id` 与 `get_sources` 保留作缓存回查入口，但不再是获取首次响应来源的必经路径。
- `GROK_SEARCH_EXTRA_SOURCES` 默认值由 `0` 调整为 `3`，使开放检索默认即享 Tavily 补强；如需关闭显式设 `0`。
- `SourceProvider::search_sources` trait 签名扩展接收 `&SearchFilters`，Tavily 透传，Firecrawl 忽略（无对应能力）。

## 0.1.6 - 2026-05-15

### Fixed

- `doctor` 的 Grok 探针现在携带 `web_search` tool intent，避免上游误判为 parse error 导致 `reachable=false` 与实际可用状态不符。

### Changed

- 默认 `GROK_SEARCH_MODEL` 由 `grok-4.3` 调整为 `grok-4-1-fast-reasoning`（同步 README、`.env.example`、docs/CONFIGURATION.md、tests/config.rs）。
- `web_map` 输出裁剪为仅 `{url, provider}`，剥离对地图发现场景无用的 `title` / `description` / `published_date`，减小响应体。
- 抽出 `src/providers/http.rs` 公共 `build_client` 与 `post_json`，三个 provider（Grok / Tavily / Firecrawl）共享同一份 reqwest client 构造与 HTTP 错误归类逻辑。
- 合并测试用 4 个 `fake_with_*` 工厂方法为 `fake_with_sources` + `fake_custom`，净减约 70 行测试样板。
- README Tools 表与 docs/TESTING.md 清理 0.1.5 已下线的工具与测试条目，与当前 5 件 MCP 工具表面对齐。

### Removed

- 本地 `GrokSearch-rs-rebuild-plan.md` 历史规划稿（原本即在 `.gitignore` 内）。

## 0.1.5 - 2026-05-15

### Removed

- Planning compatibility tools (`plan_intent`, `plan_search`, `plan_search_term`, `plan_sub_query`, `plan_tool_mapping`, `plan_execution`, `plan_complexity`) and their tests.
- Built-in tool toggle support (`toggle_builtin_tools`) and its test.
- Auxiliary tools `health`, `get_config_info`, `switch_model` from the MCP surface.

### Changed

- Reduced MCP surface to 5 tools: `web_search`, `get_sources`, `web_fetch`, `web_map`, `doctor`.
- Replaced ad-hoc health/config probes with a single `doctor` diagnostic that performs live connectivity checks against Grok, Tavily, and Firecrawl and returns masked configuration.
- Tightened provider modules (`grok`, `tavily`, `firecrawl`) and simplified `SearchService` source caching.

### Added

- Tag-driven release pipeline: pushing `vX.Y.Z` builds binaries, publishes 6 npm packages, and syncs `Cargo.toml` / `Cargo.lock` / all `package.json` files back to `main` automatically.
- Manual fallback `scripts/bump-version.sh` and `Bump Version` GitHub Actions workflow.

## 0.1.4 - 2026-05-15

### Fixed

- Ignored JSON-RPC notifications such as `notifications/initialized` instead of emitting `id: null` error responses during MCP startup.
- Added MCP `ping` request support.

## 0.1.3 - 2026-05-15

### Fixed

- Aligned the npm launcher with `ace-tool-rs` by resolving the installed platform package directly and removing runtime GitHub release download fallback from MCP startup.

## 0.1.0 - 2026-05-14

### Added

- Rust MCP stdio server for Grok Responses-backed web search, Tavily source retrieval, and Firecrawl fallback.
- Single Grok Responses provider using `/v1/responses` with `web_search` enabled by default and optional `x_search`.
- `GROK_SEARCH_URL` normalization from root URL, `/v1` base URL, or endpoint-like URL to a `/v1` base.
- Tavily search fallback when Grok returns empty content, no verifiable sources, or provider errors.
- Tavily Extract-backed `web_fetch` and Tavily Map-backed `web_map`.
- Firecrawl-backed `web_fetch` fallback and supplemental source fallback.
- Source cache keyed by `session_id` and `get_sources` retrieval.
- Planning compatibility tools and built-in tool toggle support for Claude, Codex, and Gemini contexts.
- Regression coverage for provider payload shape, fallback behavior, Tavily parsing, source merging, planning, logging, and toggle aliases.

### Changed

- Public AI configuration now uses `GROK_SEARCH_API_KEY`, `GROK_SEARCH_URL`, and `GROK_SEARCH_MODEL`.
- `GROK_SEARCH_WEB_SEARCH` defaults to enabled.
- `GROK_SEARCH_X_SEARCH` defaults to disabled and must be explicitly enabled.

### Fixed

- Prevented the original GrokSearch issue #41 class of failure by ensuring Responses payloads include the intended web search tool.
- Treated empty or source-less Grok responses as unverifiable and routed them to source fallback.
