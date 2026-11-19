# DECISIONS.md: jobs-api-gateway-rust

Owns the **why** behind material decisions. The current resulting state lives in `SPEC.md`.

Last updated: 2026-11-19

## Status legend

| Tag | Meaning |
| --- | --- |
| `DECIDED` | You (the project owner) selected it. Build exactly this. |
| `PROPOSED` | Recommended, not yet approved. |
| `ASSUMPTION` | Relied on but not verified. |
| `UNKNOWN` | Unresolved. |
| `CONFLICT` | Evidence or documents disagree. |
| `OBSERVED` | Seen directly in the repositories. |

## Sources of truth

| Source | Role |
| --- | --- |
| `jobs-api-gateway` (ElysiaJS, Bun, TypeScript) | Behavior to replicate. A decision below that deviates from it wins. |
| `jobs-api-gateway-rust` | Target repo. Legacy TypeScript already removed. No Rust code exists yet. |
| `recordlog-api` and `recordlog-api-rust` | Reference pair. Same architecture: API on Vercel, subscriber on-prem in Docker. |
| `kafka-api-gateway` and `kafka-api-gateway-rust` | Reference pair for the Kafka gateway the jobs API publishes to. |
| `jobs_data_db` (PostgreSQL) and `02sjobsData` (Azure SQL) | Database scripts. The Azure scripts define the write-model contract. |

Nothing in this file has been compiled or run. Everything marked as read was read from source files, not executed.

## Decision index

| ID | Title | Status |
| --- | --- | --- |
| D1 | Hosting: API on Vercel, subscriber on-prem Docker | `DECIDED` |
| D2 | `extractMails` stays synchronous | `DECIDED` |
| D3 | `extractMails` publishes in chunks of 100 records | `DECIDED` |
| D4 | Gmail access through direct REST calls with `reqwest` | `DECIDED` |
| D5 | `generate-token` ported as an `xtask` command | `DECIDED` |
| D6 | Seven old dev scripts are dropped | `DECIDED` |
| D7 | Shared Azure database and user tables, bcrypt-only passwords | `DECIDED` |
| D8 | `sqlx` 0.9 for the subscriber | `DECIDED` (against recommendation) |
| D9 | Logging with `tracing` | `DECIDED` (details open) |
| D10 | Chunks are published oldest first | `DECIDED` |
| D11 | A failed chunk stops the request | `DECIDED` |
| D12 | `extractMails` returns a `correlationIds` list | `DECIDED` |
| D13 | The environment variable is `APP_ENV` | `DECIDED` |
| D14 | `generate-token` requests the `gmail.readonly` and `drive` scopes | `DECIDED` (against recommendation) |
| D15 | Code phases try to install the Rust toolchain and run `cargo check` and `cargo test` | `DECIDED` |
| D16 | Each phase is delivered as one full-repo tarball with exclusion `.git`, `target`, `Cargo.lock`, `public/global.css` and `structure.txt` from tarballs.  | `DECIDED` |
| D17 | Phases are cut by feature and pattern, with no cap on changes | `DECIDED` |
| D18 | Database scripts stay unchanged unless an error shows a change is needed | `DECIDED` |
| D19 | Only error catalog entries the Rust code uses are ported | `DECIDED` |
| D20 | The `PROPOSED` items in `SPEC.md` are approved, except the `statusCode` topic | `DECIDED` |
| D21 | The jobs gateway client reads `statusCode` | `DECIDED` |
| D22 | The jobs API's own responses use `statusCode` | `DECIDED` |
| D23 | Phase 1 is a thin slice: a health endpoint deployed on Vercel | `DECIDED` |
| D24 | Verify is your own command sequence | `DECIDED` |
| D25 | `release.yml` follows the one in `kafka-api-gateway-rust` | `DECIDED` |
| D26 | Development environment: Linux on an Oracle Cloud ARM server, zsh | `DECIDED` |
| D27 | The subscriber image is built natively for `linux/arm64` | `ASSUMPTION` (from your command output) |
| D28 | The 14 coding rules in `PROJECT-CONVENTIONS.md` section 15 are approved | `DECIDED` |
| D29 | `statusCode` rename is done in all five related repos | `DECIDED` (done by you, untested) |
| D30 | Allowed `APP_ENV` values are `development`, `preview` and `production` | `DECIDED` (preview added by you) |
| D31 | Log format and filter follow `kafka-api-gateway-rust` | `DECIDED` |
| D32 | P1 crate set follows the references; `tower-http` stays on 0.6 | `DECIDED` |
| D33 | P1 scope trims: layout, validation 400, `db` health part and `Cargo.lock` | `DECIDED` |
| D34 | `cargo preview` loads `.env.preview` | `DECIDED` |
| D35 | Client secrets and tokens are compared in constant time | `DECIDED` |
| D36 | P2 includes JWT verification; token signing stays in P3 | `DECIDED` |
| D37 | `wants_html` is added in P2 in a helper file outside `pages/` | `DECIDED` |
| D38 | Expired tokens return `UNAUTHORIZED` / `EXPIRED_TOKEN` (401) | `DECIDED` |
| D39 | Constant-time comparison uses the `subtle` crate | `DECIDED` |
| D40 | P2 crates: `jsonwebtoken`, `utoipa`, `utoipa-scalar`; `serde_json` and the `tower-http` `cors` feature | `DECIDED` |
| D41 | Login rejects users with `isActive = 0` | `DECIDED` |
| D42 | Portal and API login give one 401 for unknown, inactive and wrong password, and always run one bcrypt check | `DECIDED` |
| D43 | `GET /api/v1/health` includes `db` and returns 503 while the database is down; `SERVICE_UNAVAILABLE` is the eighth error code | `DECIDED` |
| D44 | Pages show the product name "Gmail data gateway API" | `DECIDED` |
| D45 | P3 crates: `tiberius`, `bb8`, `bb8-tiberius`, `bcrypt`, `dioxus`, `dioxus-ssr` | `DECIDED` |
| D46 | P4: `reqwest` crate, a gateway client that takes its target as an argument, and the gateway reply `data` shape | `DECIDED` |
| D47 | P5: extract request rules, IST dates, service database login, Gmail session, new error entries | `DECIDED` |

---

## D1: Hosting: API on Vercel, subscriber on-prem Docker

- **Status:** `DECIDED` (2026-11-06)
- **Context:** The new API needs a runtime target. The Kafka gateway runs on-prem only; recordlog splits API and subscriber.
- **Evidence (`OBSERVED`):**
  - `vercel.json` in `jobs-api-gateway-rust` is set to `framework: rust`.
  - `docker/docker-compose.yml` has the API service commented out and only `jobs-subscriber` active.
  - `recordlog-api-rust` uses the same split.
- **Alternatives:** API on-prem Docker like `kafka-api-gateway` (not chosen).
- **Decision:** The API runs on Vercel. The subscriber runs on-prem in Docker. Same as recordlog.
- **Rationale:** Matches the reference pair and the files you kept.
- **Consequences:**
  - The API crate needs the Vercel runtime entry like recordlog (`vercel_runtime` with `VercelLayer`).
  - The subscriber cannot run on Vercel because it keeps a long-lived WebSocket.
  - `public/global.css` must be committed because Vercel does not compile Tailwind.
- **Affects:** SPEC, PLAN, BUILD.

## D2: `extractMails` stays synchronous

- **Status:** `DECIDED` (2026-11-06)
- **Context:** `POST /api/v1/admin/extractMails` runs the whole Gmail extraction inside the HTTP request. The `Bulk` and `Sync` modes page through every matching mail (100 per page, 300 ms pause between pages, chunks of 20 messages with a 200 ms pause) with no upper limit. A large mailbox may run into the Vercel function time limit (`ASSUMPTION`, limit value not verified).
- **Alternatives:**
  - A: keep it synchronous and unlimited like the old code (chosen).
  - B: synchronous with a hard cap on mails per request (not chosen).
  - C: return 202 at once and extract in the on-prem subscriber (not chosen).
- **Decision:** Option A. Behavior stays as in the old code.
- **Rationale:** Your choice. It keeps the request and response flow identical to the old gateway.
- **Consequences:**
  - The Vercel time limit remains a known risk for very large `Bulk` runs. This is accepted.
  - Open risk to verify in the build phase: the real Vercel limit for the Rust runtime on your plan.
- **Affects:** SPEC, FEATURES, PLAN.

## D3: `extractMails` publishes in chunks of 100 records

- **Status:** `DECIDED` (2026-11-06). Publish order is decided in D10 and failure handling in D11.
- **Context:** The old code sends all records as one Kafka event with one `correlationId`. You asked for an improvement: send the records to the Kafka gateway in chunks over HTTP.
- **Alternatives:**
  - A: fetch all mails first, split into chunks, publish each chunk as its own event (chosen).
  - B: publish each Gmail page as soon as it is fetched (not chosen). Risk: `Sync` resumes from the last date stored in Azure, so a request cut off midway could leave older mails permanently skipped.
- **Decision:** Option A. Chunk size is 100 records. Each chunk is its own event with its own UUIDv7 `correlationId`. The response returns the list of `correlationId`s.
- **Rationale:** Keeps the old fetch-then-publish behavior and avoids the skip risk of option B. 100 matches the Gmail page size and stays far below the 10 MB gateway message limit.
- **Consequences:**
  - This is a deviation from the old response, which returned one `correlationId` and one `recordCount`. The new response shape is not designed yet (open item).
  - One request creates several pipeline runs. Status tracking in PostgreSQL stays per `correlationId`.
  - The Azure write procedure is idempotent per `correlationId` and skips `emailId`s that already exist, so re-running is safe.
- **Affects:** SPEC, FEATURES, PLAN.

## D4: Gmail access through direct REST calls with `reqwest`

- **Status:** `DECIDED` (2026-11-06)
- **Context:** The old code uses the `googleapis` npm package for `messages.list`, `messages.get` (metadata format) and the refresh-token exchange. Rust has no official equivalent.
- **Evidence (`FACT`, docs.rs):** `google-gmail1` exists at version 7.0.0+20251215, and its examples build on `hyper_rustls`, `hyper_util` and `yup_oauth2`. That would add a second HTTP and TLS stack next to the `reqwest` recordlog already uses.
- **Alternatives:**
  - A: the `google-gmail1` crate (not chosen).
  - B: direct REST calls with `reqwest` and our own refresh-token call (chosen).
- **Decision:** Option B.
- **Rationale:** Fewer dependencies and a smaller Vercel build. The code needed is small (list, get, token refresh).
- **Consequences:**
  - We own the OAuth refresh code and the response parsing.
  - `UNKNOWN` until the build phase: the exact endpoints, parameters and error codes must be checked against Google's official documentation before any code is written. Nothing here is verified yet.
- **Affects:** SPEC, FEATURES, BUILD, PROJECT-CONVENTIONS.

## D5: `generate-token` ported as an `xtask` command

- **Status:** `DECIDED` (2026-11-06)
- **Context:** `generate-token.ts` prints a Google consent URL, asks for the pasted code and saves the new refresh token to Azure through `[02sjobsData].[04spupsertGoogleOAuthToken]`. Scopes in the old script: `gmail.readonly` and `drive`.
- **Decision:** Port it as an `xtask` command (for example `cargo gen-token`).
- **Rationale:** Without it nothing renews the stored Gmail refresh token.
- **Consequences:**
  - `xtask` needs an HTTP client and Azure access for this command.
  - The requested scopes are decided in D14.
- **Affects:** SPEC, FEATURES, BUILD.

## D6: Seven old dev scripts are dropped

- **Status:** `DECIDED` (2026-11-06)
- **Context:** The old repo has dev scripts that are not part of the product.
- **Decision:** Drop `count-bulk`, `count-sync`, `db-select-test`, `http-publish-test`, `run-ingest`, `get-token-expiry` and `getAccessToken`.
- **Rationale:** `getAccessToken` is unused. `get-token-expiry` has a real JWT hardcoded in the file and must not be copied. The others are covered by Rust tests and the health endpoints.
- **Consequences:** No Rust equivalents are built.
- **Affects:** SPEC, PLAN.

## D7: Shared Azure database and user tables, bcrypt-only passwords

- **Status:** `DECIDED` (2026-11-06)
- **Context:** Jobs portal login and API login query `01tportalUsers` and `02tapiUsers` by unqualified name, exactly like recordlog. The old TS code verified passwords with `Bun.password.verify`, which also accepts argon2id. Recordlog Rust verifies with `bcrypt` only.
- **Evidence:** You confirmed jobs uses the same Azure database and the same user rows as recordlog, and that the recordlog Rust login already works against them (`DECIDED` by your statement). The user table scripts are not in the `02sjobsData` tarball.
- **Decision:** Reuse the recordlog approach: same tables, `bcrypt` verification only.
- **Consequences:** An argon2id hash would fail to log in. If hashes are ever created through the old TypeScript code again, re-check them.
- **Affects:** SPEC, FEATURES.

## D8: `sqlx` 0.9 for the subscriber

- **Status:** `DECIDED` (2026-11-06), against the recommendation of 0.8.
- **Context:** The jobs subscriber is a near copy of the recordlog subscriber, which uses `sqlx` 0.8. The kafka gateway uses `sqlx` 0.9.
- **Alternatives:** 0.8 (recommended, not chosen).
- **Decision:** `sqlx` 0.9.
- **Rationale:** Your choice, consistent with the kafka gateway.
- **Consequences:**
  - Risk: the recordlog subscriber code was written for 0.8. Any API difference only shows up when you run `cargo check`, because the toolchain cannot be run here.
  - Build phases that touch the subscriber's PostgreSQL code must compare against the kafka gateway's 0.9 usage first.
- **Affects:** BUILD, PLAN, PROJECT-CONVENTIONS.

## D9: Logging with `tracing`

- **Status:** `DECIDED` (2026-11-06). Format details are open (see Open items).
- **Context:** Recordlog prints plain `println!` lines in the old IST format. The kafka gateway uses `tracing` and `tracing-subscriber`.
- **Alternatives:** Plain `println!` like recordlog (recommended, not chosen).
- **Decision:** Use `tracing`.
- **Consequences:**
  - Adds `tracing` and `tracing-subscriber` (env-filter) to the crates that log.
  - The recordlog subscriber's `println!` lines must be converted when copied.
- **Affects:** SPEC, BUILD, PROJECT-CONVENTIONS.

## D10: Chunks are published oldest first

- **Status:** `DECIDED` (2026-11-06)
- **Context:** `Sync` mode resumes from the last date stored in Azure. As far as I know Gmail lists mails newest first (`ASSUMPTION`, to verify against Google's documentation in the build phase). If the newest chunk were published first and a later chunk failed, the next `Sync` would start after the newest stored date and skip the older, unpublished mails for good.
- **Alternatives:** Newest chunk first, in Gmail order (recommendation was oldest first; newest first not chosen).
- **Decision:** Publish chunks oldest first. The fetched list is reversed before it is split into chunks of 100 (see D3).
- **Rationale:** After a partial failure the stored data is a contiguous older part, so the next `Sync` fetches only the remainder.
- **Consequences:**
  - Residual risk (`ASSUMPTION`): if the Kafka topic has several partitions, a newer chunk could be processed before an older one. If the older chunk then fails, the newer date is stored and the older mails could still be skipped. Whether the topic has one or several partitions is `UNKNOWN`.
  - The order inside one chunk does not matter, because a chunk is written to Azure as one unit.
- **Affects:** SPEC, FEATURES, PLAN.

## D11: A failed chunk stops the request

- **Status:** `DECIDED` (2026-11-06)
- **Context:** With oldest-first publishing (D10), chunk 3 of 5 may fail after chunks 1 and 2 were already published. Re-running is safe because the Azure write procedure skips `emailId`s that already exist.
- **Alternatives:** B: try the remaining chunks anyway and report which failed (recommendation was A; B not chosen).
- **Decision:** Stop at the first failed chunk. Return the standard error response (`success: false`, `statusCode`, `code`, `message`). The message states how many chunks were already published.
- **Rationale:** Continuing after a failure could store newer mails while an older chunk is missing, which is the skip risk D10 avoids.
- **Consequences:**
  - Already published chunks are not rolled back. They continue through the pipeline.
  - The exact error `code` and `statusCode` for this case are not chosen yet (`UNKNOWN`, to define in SPEC following the recordlog error code pattern).
- **Affects:** SPEC, FEATURES, PLAN.

## D12: `extractMails` returns a `correlationIds` list

- **Status:** `DECIDED` (2026-11-06)
- **Context:** The old success response carries one `correlationId` and one `recordCount`. With chunking (D3) there are several `correlationId`s.
- **Alternatives:** B: keep `correlationId` as the oldest chunk's id and add `correlationIds` and `chunkCount` beside it (recommendation was A; B not chosen).
- **Decision:** Replace `correlationId` with a `correlationIds` list in publish order (oldest chunk first). Keep `recordCount` as the total across all chunks. Add `chunkCount`.
- **Rationale:** Clean contract with no half-meaningful legacy field.
- **Consequences:**
  - This is a breaking change to the response of `extractMails`. Any client that reads `correlationId` must change. Whether such a client exists is `UNKNOWN`.
  - Exact field types and the `NO_NEW_RECORDS` response shape are defined in SPEC.
- **Affects:** SPEC, FEATURES.

## D13: The environment variable is `APP_ENV`

- **Status:** `DECIDED` (2026-11-06)
- **Context:** In `jobs-api-gateway-rust`, `.env.example` uses `APP_ENV`, while `.env.production` and `.env.development` use `NODE_ENV`. `kafka-api-gateway-rust` reads `APP_ENV` in code. `recordlog-api-rust` does not read either name in Rust.
- **Alternatives:** `NODE_ENV` (not chosen; a leftover from the Node setup).
- **Decision:** The Rust code reads `APP_ENV`. `.env.production` and `.env.development` are renamed from `NODE_ENV` to `APP_ENV` (values unchanged).
- **Consequences:** The env files are changed in the first build phase that touches configuration. Allowed values for `APP_ENV` are defined in SPEC.
- **Affects:** SPEC, BUILD.

## D14: `generate-token` requests the `gmail.readonly` and `drive` scopes

- **Status:** `DECIDED` (2026-11-06), against the recommendation of `gmail.readonly` only.
- **Context:** The old `generate-token.ts` requests `gmail.readonly` and `drive`. The only mention of Drive in the whole old source is that scope line; the ingest code never calls Drive (`OBSERVED`).
- **Alternatives:** `gmail.readonly` only (recommended, not chosen).
- **Decision:** The ported `xtask` command requests both scopes, as the old script did.
- **Rationale:** Your choice. It keeps the token compatible with the old setup.
- **Consequences:**
  - The stored refresh token grants access to Google Drive as well as Gmail. It must be handled as a high-sensitivity secret.
  - No Rust code uses Drive. The scope is only requested, not used.
- **Affects:** SPEC, BUILD.

## D15: Code phases try to install the Rust toolchain and run `cargo check` and `cargo test`

- **Status:** `DECIDED` (2026-11-06)
- **Context:** Your earlier saved preference said not to install the Rust toolchain and that you run `cargo fmt`, `check`, `test` and `build`. This project's first message said to install it if possible.
- **Alternatives:** B: never install; you run all cargo commands and send errors (not chosen).
- **Decision:** In code-writing chats, Claude tries to install the Rust toolchain and runs `cargo check` and `cargo test` before delivering each phase. You still run the final verify before committing.
- **Rationale:** Catches compile errors before delivery, which matters because D8 (`sqlx` 0.9) and D4 (hand-written Gmail client) carry compile risk.
- **Consequences:**
  - `UNKNOWN` until tried: whether the toolchain can be installed in Claude's environment. Its network allowlist includes `crates.io`, `index.crates.io`, `static.crates.io`, `conda.anaconda.org` and `archive.ubuntu.com`, but not the official Rust installer hosts (`OBSERVED` from the environment configuration).
  - If the install fails, the phase says so explicitly and nothing is described as compiled or tested. Claude then sends the tarball unverified, you run the cargo commands, and errors come back to Claude.
  - This replaces the old saved preference for this project only.
- **Affects:** BUILD, PLAN, PROJECT-CONVENTIONS.

## D16: Each phase is delivered as one full-repo tarball

- **Status:** `DECIDED` (2026-11-06)
- **Context:** Your first message asked for a tarball excluding `target` and `.git` but including env files. An older saved preference said to send a zip of new files plus `changes.md` when four or more files are new, and to include `.git`.
- **Alternatives:** B: a zip of only the new and changed files plus `changes.md` listing every modified existing file (recommendation was A; B not chosen).
- **Decision:** After each successful phase Claude delivers one full-repo tarball. It excludes `target` and `.git` and includes all `.env*` files.
- **Rationale:** The whole repo drops in at once, so nothing depends on remembering which files changed.
- **Consequences:**
  - The tarball contains real env files (`.env*`). Treat it as sensitive and do not share it.
  - Because `.git` is excluded, extract it over your working copy so your own `.git` stays untouched.
  - This replaces the older saved preferences about zip delivery and about including `.git`, for this project only.
- **Affects:** BUILD, PLAN.

## D17: Phases are cut by feature and pattern, with no cap on changes

- **Status:** `DECIDED` (2026-11-06)
- **Context:** Phase size was asked as a number of changes (under 20, 20 to 30, over 30). You said the change counts in your commit rule are descriptions of commit size, not limits, and asked not to hard-code them.
- **Alternatives:** Capping each phase at under 20 changes (recommended, not chosen).
- **Decision:** Each phase contains whatever its feature or functionality needs, following the project patterns and `PROJECT-CONVENTIONS.md`. No fixed limit on the number of files or changes per phase.
- **Consequences:**
  - `PLAN.md` cuts phases by feature and dependency order, not by size.
  - The commit message heading tiers (4, 8 or 12 headings by actual change count) still apply to the commit text. This is my reading of your rule (`ASSUMPTION`). Tell me if the tiers should go away too.
  - A large phase carries more uncompiled risk if D15's toolchain install does not work. `PLAN.md` flags such phases.
- **Affects:** PLAN, BUILD.

## D18: Database scripts stay unchanged unless an error shows a change is needed

- **Status:** `DECIDED` (2026-11-06)
- **Context:** With chunking (D3), each chunk gets its own `correlationId`. From reading the scripts, the Azure write procedure and the PostgreSQL status and read-model procedures already work per `correlationId` and skip `emailId`s that already exist. Nothing was run (`UNKNOWN` whether any hidden problem exists).
- **Alternatives:** Changing scripts up front (not chosen; you cannot judge what to change before something fails).
- **Decision:** Keep `jobs_data_db` and `02sjobsData` unchanged in this rewrite. If a real error appears during a phase, the cause is reported and a change is decided then.
- **Consequences:**
  - No database migration work is planned in `PLAN.md`.
  - Any database change that comes later is added to this file as its own decision before it is made.
- **Affects:** SPEC, PLAN.

## D19: Only error catalog entries the Rust code uses are ported

- **Status:** `DECIDED` (2026-11-06)
- **Context:** The old error catalog has about 70 entries across many HTTP codes, and most are never used by the jobs code.
- **Alternatives:** B: port the whole old catalog (not chosen).
- **Decision:** The Rust catalog contains only entries the code actually uses (listed in `SPEC.md` section 11). New entries are added when a feature needs them.
- **Consequences:** Less code to maintain and test. A later feature that needs a new code must add its entry in the same phase.
- **Affects:** SPEC, FEATURES, PROJECT-CONVENTIONS.

## D20: The `PROPOSED` items in `SPEC.md` are approved, except the `statusCode` topic

- **Status:** `DECIDED` (2026-11-06)
- **Context:** `SPEC.md` marks several items `PROPOSED` (workspace layout, access gate, `KAFKA_GATEWAY_FAILED`, environment variable usage, startup validation and others). You answered "rest all i agree" while asking for `statusCode` to be used.
- **Decision:** All `PROPOSED` items in `SPEC.md` are approved as written. The one exception was the field name `statusCode` versus `httpCode`, settled in D21.
- **Consequences:** `SPEC.md` keeps the `PROPOSED` tag, and its legend now says those items are approved by D20.
- **Affects:** SPEC.

## D21: The jobs gateway client reads `statusCode`

- **Status:** `DECIDED` (2026-11-06)
- **Context:** `recordlog-api-rust` reads `statusCode` from the Kafka gateway reply. The current `kafka-api-gateway-rust` sends `httpCode`. You asked for `statusCode` in the jobs Rust code.
- **Alternatives:** A: rename the jobs API's own response field to `statusCode` and keep reading `httpCode` from the gateway (recommended, not chosen). C: both A and B (not chosen).
- **Decision:** Option B. The jobs gateway client reads `statusCode` from the gateway reply and requires it to equal 202. You will change `recordlog-api-rust` and `kafka-api-gateway-rust` to use `statusCode` only (your TODO).
- **Rationale:** Your choice. One field name across the gateway and its clients.
- **Consequences:**
  - Your rename in the gateway is done (see D29). A live publish check still waits for P11 because nothing has been tested yet. Tests with a fake gateway are not affected.
  - The jobs API's own response field is settled separately in D22.
- **Affects:** SPEC, PLAN, BUILD.

## D22: The jobs API's own responses use `statusCode`

- **Status:** `DECIDED` (2026-11-06)
- **Context:** The old jobs API and `recordlog-api-rust` use `httpCode` in their success and error responses. You want `statusCode` as the field name and said you will align any other project, Rust or TypeScript, that needs it.
- **Alternatives:** Keep `httpCode` in the jobs API's own responses (not chosen).
- **Decision:** The success and error envelopes of the jobs Rust API use `statusCode`. Together with D21, `statusCode` is the only name used in the jobs Rust code, for its own responses and for the gateway reply.
- **Rationale:** Your choice. One field name across all your services.
- **Consequences:**
  - This changes the public jobs response for any client that reads `httpCode`. You aligned the other repos yourself (D29).
  - Docs, tests and the OpenAPI schema in the jobs repo use `statusCode`.
- **Affects:** SPEC, FEATURES, PLAN.

## D23: Phase 1 is a thin slice: a health endpoint deployed on Vercel

- **Status:** `DECIDED` (2026-11-06)
- **Context:** The Vercel Rust runtime is the least-proven part of the plan, and D2 already carries a time-limit risk.
- **Alternatives:** A: build all foundation features first, then API, subscriber and deployment (recommendation was B; A not chosen).
- **Decision:** Phase 1 builds only enough to deploy a working health endpoint on Vercel: workspace, configuration, response envelope, error handling, static assets and health. The foundation, API and subscriber phases follow in the order set in `PLAN.md`.
- **Rationale:** Proves that the build and the Vercel deployment work before larger features depend on them.
- **Consequences:**
  - Phase 1 includes F52 (Vercel deployment) in a minimal form.
  - Some foundation features (middleware, Azure access) are built after the first deployment, so phase 1 uses only the parts it needs.
- **Affects:** PLAN, BUILD.

## D24: Verify is your own command sequence

- **Status:** `DECIDED` (2026-11-06)
- **Context:** No verify command exists in the repos or in `.agents`. I proposed the standard Rust set; you answered A and gave your own notes, which are the real sequence.
- **Alternatives:** The plain set `cargo fmt --all -- --check`, clippy, test, build (not used as written).
- **Decision:** Verify is this sequence, in order (your notes):

'''+verify_block+'''

  Meaning: format (this rewrites files), check, clippy with warnings as errors and the lockfile enforced, test with the filtered output, a production build, then a start of the app for a manual look.
- **Consequences:**
  - `cargo build-prod` and `cargo start` (and `cargo dev`, `cargo fmt`) are cargo aliases defined in `.cargo/config.toml` and backed by `xtask` (`FACT`: recordlog defines `css`, `dev`, `start`, `build-prod`). The core aliases must exist in phase 1, so `PLAN.md` moves them from P9 to P1.
  - `clippy --locked` requires `Cargo.lock` to be committed.
  - `cargo fmt` changes files, so a verify run can leave edits that belong in the same commit.
  - The output filters use `grep -P` and `grep -Ev`. Which shell you run them in is not stated and not assumed here.
  - When Claude runs checks itself (D15) it runs the commands without the filters, in its own environment.
  - The `SIGTERM` exclusion in the test filter suggests a test that starts and stops a server; the cause is `UNKNOWN`.
- **Affects:** PLAN, BUILD.

## D25: `release.yml` follows the one in `kafka-api-gateway-rust`

- **Status:** `DECIDED` (2026-11-06)
- **Context:** The kept `release.yml` in the jobs repo still sets up Bun, runs `bun install --frozen-lockfile` and ends with `bunx semantic-release`, but the Rust repo has no `package.json` or `bun.lock`. The version in `kafka-api-gateway-rust` instead uses `cycjimmy/semantic-release-action@v6.0.0` with `extra_plugins` (changelog, git, cargo) and no Bun (`FACT`: file comparison). The `.releaserc.json` files of the two repos are identical.
- **Alternatives:** Keep the recordlog-style file (also Bun; not chosen).
- **Decision:** Use the kafka-api-gateway-rust `release.yml` as the reference for jobs. Update 2026-11-06: you have already applied it to `recordlog-api-rust` (your commit replaced the Bun `release.yml` with the cycjimmy action and added `.releaserc.json`). Testing it in GitHub Actions containers is still pending.
- **Consequences:**
  - My earlier note that `release.yml` needed no change was wrong; it does need replacing.
  - Until your test passes, the file is untested (`UNVERIFIED`).
  - Phase P10 copies the file and keeps it in sync with whatever you settle on.
- **Affects:** PLAN, BUILD.

## D26: Development environment: Linux on an Oracle Cloud ARM server, zsh

- **Status:** `DECIDED` (2026-11-06)
- **Context:** `BUILD.md` needs to know where the `cargo` commands run.
- **Decision:** You run the commands on Linux, on an Oracle Cloud ARM server (aarch64), in `zsh` (bash underneath).
- **Consequences:**
  - The verify filters in D24 use GNU `grep -P`, which exists on Linux, so they run as written. I have not run them.
  - Builds on this server produce `aarch64` binaries. Vercel builds for its own platform (`UNKNOWN`, not checked).
  - The Docker image platform for the subscriber depends on where the subscriber container runs (open question).
  - Commands in `BUILD.md` are written for `zsh` and `bash` syntax.
- **Affects:** BUILD, PLAN.

## D27: The subscriber image is built natively for `linux/arm64`

- **Status:** `ASSUMPTION`, discerned from evidence at your request (2026-11-06). Tell me if it is wrong.
- **Context:** The subscriber runs on-prem in Docker (D1). The image platform must match the machine that runs the container.
- **Evidence (`OBSERVED`):**
  - Your `uname -m` printed `aarch64`.
  - `docker ps` on that host shows an `apache/kafka:4.1.0` container publishing port 9092, so the Kafka broker runs there.
  - `docker/docker-compose.yml` has no `platform` setting, uses `network_mode: bridge` and `extra_hosts: host.docker.internal:host-gateway`, which means the container talks to services on its own Docker host.
  - `docker images` shows no jobs or recordlog subscriber image on that host (nothing built there yet).
- **Decision:** Build the subscriber image on the aarch64 host with no platform override, so it is `linux/arm64`.
- **Consequences:**
  - If the subscriber ever runs on an x86_64 machine, the image must be rebuilt there or built with an explicit platform. This is not planned.
  - `docker/Dockerfile.subscriber` must use base images that exist for arm64 (checked in P10).
- **Affects:** BUILD, PLAN (P10).

## D28: The 14 coding rules in `PROJECT-CONVENTIONS.md` section 15 are approved

- **Status:** `DECIDED` (2026-11-06)
- **Context:** `PROJECT-CONVENTIONS.md` ended with 14 proposed rules.
- **Decision:** All 14 rules are approved as written.
- **Consequences:**
  - They apply from phase P1 on.
  - Other `PROPOSED` items in the body of `PROJECT-CONVENTIONS.md` that are not in the list, such as constant-time secret comparison, were not covered by D28 (the constant-time rule was approved later in D35).
- **Affects:** PROJECT-CONVENTIONS, PLAN.

## D29: The `statusCode` rename is done in all five related repos

- **Status:** `DECIDED` (2026-11-06). Done by you; reported, not tested and not re-read by me.
- **Context:** D21 and D22 chose `statusCode` and left the rename of the other repos to you.
- **Evidence (your report):** In each repo you ran `grep -rnE "httpCode|http_code"` over the source, docs and config files (excluding `target`, `.git` and `CHANGELOG.md`) and it returned nothing. You committed in each:
  - `recordlog-api-rust`: `refactor(api): rename httpCode to statusCode and add Rust release workflow`
  - `kafka-api-gateway-rust`: `refactor(api): rename httpCode to statusCode in all gateway responses` (includes the websocket auth error frame and the `xtask` ws test)
  - `recordlog-api` (TypeScript), `jobs-api-gateway` (TypeScript) and `kafka-api-gateway` (TypeScript): `refactor: rename httpCode to statusCode ...`
- **Decision:** `statusCode` is the single response field name across the jobs Rust API, the gateway and the sibling repos.
- **Consequences:**
  - The "old code" facts about `httpCode` in `SPEC.md` describe the code before this rename. The old TypeScript jobs gateway now uses `statusCode` as well.
  - A live publish from the jobs API to the gateway is first checked in P11. Until then only fake-gateway tests cover the reply check.
  - One name in your commit log shows `getstatusCode()` in `kafka-api-gateway` (TypeScript) as the renamed method; that is your repo, outside this project.
  - The `recordlog-api-rust` commit also replaced its Bun `release.yml` (see D25).
- **Affects:** SPEC, PLAN, FEATURES.

## D30: Allowed `APP_ENV` values are `development`, `preview` and `production`

- **Status:** `DECIDED` (2026-11-07). Closes `SPEC.md` section 14 item 5, first half. The first proposal had two values; you kept `APP_ENV=preview` in `.env.preview`, so `preview` is added.
- **Evidence (`OBSERVED`):** `kafka-api-gateway-rust/src/schemas/env.rs` accepts only these two lowercase values; `.env.development` and `.env.production` here already use them.
- **Decision:** `AppEnv` is an enum with these three values; any other value stops start-up with "APP_ENV must be development, preview or production".
- **Affects:** SPEC, `src/schemas/env.rs`.

## D31: Log format and filter follow `kafka-api-gateway-rust`

- **Status:** `DECIDED` (2026-11-07). Closes `SPEC.md` section 14 item 5, second half.
- **Evidence (`OBSERVED`):** `kafka-api-gateway-rust/src/logging.rs`.
- **Decision:** Each line is `<IST time>\t[Target:LEVEL]\t<message>`. The filter is `RUST_LOG` when set, otherwise `info`. The kafka-specific `kafkit_client=error` part is not copied. The `expect` on the IST offset is replaced by a fallback, because of the no-`expect` rule.
- **Affects:** `src/logging.rs`.

## D32: P1 crate set follows the references; `tower-http` stays on 0.6

- **Status:** `DECIDED` (2026-11-07).
- **Evidence:** The crates.io index on 2026-11-07 lists `tower-http` 0.7.1, `axum` 0.8.9, `tokio` 1.54.1, `vercel_runtime` 2.4.1, `validator` 0.21.0, `envy` 0.4.2, `tracing` 0.1.44, `tracing-subscriber` 0.3.23. Only `tower-http` is ahead of the version in both references.
- **Decision:** Same version lines as the references. `tower-http` stays on 0.6 because both references use it with `axum` 0.8 and 0.7 is not proven with them. `Cargo.lock` pins the exact versions. No crate outside the references is added.
- **Affects:** `Cargo.toml`.

## D33: P1 scope trims

- **Status:** `DECIDED` (2026-11-07).
- **Decision:**
  - F10: assets are served; the `Layout` component moves to P3 with the first page that uses it (no `dioxus` in P1).
  - F05: 404, 405 and panic 500 are done; the validation 400 moves to P2, where the validated-input extractor lives with the middleware.
  - F21: `GET /api/v1/health` returns `data.app` only; `data.db` is added in P3 (additive).
  - `Cargo.lock` is not in this tarball because it cannot be generated here; your first `cargo check` creates it and it is committed with P1.
- **Affects:** FEATURES, PLAN.

## D34: `cargo preview` loads `.env.preview`

- **Status:** `DECIDED` (2026-11-07), on your request.
- **Context:** Vercel builds non-main branches as preview deployments that use the Preview environment. `.env.preview` holds those values locally.
- **Decision:** `cargo preview` is an alias for `xtask preview`: it loads `.env.preview`, validates it, builds Tailwind CSS and runs the API in release mode. `xtask` prints the file it loaded for `dev`, `start` and `preview`, and `build-prod` prints that it validated `.env.production`. `APP_ENV` in `.env.preview` is `preview` (D30).
- **Affects:** BUILD, `.cargo/config.toml`, `xtask`.

## D35: Client secrets and tokens are compared in constant time

- **Status:** `DECIDED` (2026-11-07). Closes O12.
- **Context:** A normal comparison stops at the first wrong character, so response time can leak how much of a guess was right.
- **Decision:** Every comparison of a client secret or token uses a constant-time comparison helper, introduced in P2 with the gate and the API authentication code. Errors still do not leak length or content.
- **Affects:** `PROJECT-CONVENTIONS.md` section 13, SPEC section 4.2, PLAN (P2), `src/middleware/*`.

## D36: P2 includes JWT verification; token signing stays in P3

- **Status:** `DECIDED` (2026-11-07).
- **Context:** The `Auth` extractor (F06) calls `verify_token`, which does not exist in jobs yet. In `recordlog-api-rust` it lives in `src/features/v1/auth/jwt.rs` next to `sign_token`.
- **Decision:** P2 adds `verify_token` and the token claims type so the `Auth` extractor works. `sign_token` and the login handler come in P3 (API login). Issuer and claims follow `SPEC.md` section 4.3.
- **Affects:** PLAN (P2, P3), `src/features/v1/auth/jwt.rs`, `src/middleware/auth.rs`.

## D37: `wants_html` is added in P2 in a helper file outside `pages/`

- **Status:** `DECIDED` (2026-11-07).
- **Context:** The gate (SPEC section 4.2, step 2) needs `wants_html`, which checks whether the `Accept` header contains `text/html`. In `recordlog-api-rust` it lives in `src/pages/render.rs`; jobs has no `pages/` until P3.
- **Decision:** P2 adds `wants_html` in a small helper file outside `pages/`, so the gate and the P3 pages both use it.
- **Affects:** PLAN (P2, P3), `src/middleware/server_gate.rs`.

## D38: Expired tokens return `UNAUTHORIZED` / `EXPIRED_TOKEN` (401)

- **Status:** `DECIDED` (2026-11-07).
- **Context:** The old jobs code returned `INVALID_TOKEN` for every token that failed verification. `recordlog-api-rust` returns a separate `EXPIRED_TOKEN` for expired tokens (`OBSERVED`: `src/errors/catalog.rs`, `src/features/v1/auth/jwt.rs`).
- **Decision:** An expired token returns `EXPIRED_TOKEN` (401). Any other verification failure returns `INVALID_TOKEN` (401). `EXPIRED_TOKEN` is added to the jobs error catalog in P2.
- **Affects:** SPEC sections 4.3 and 13, `src/errors/catalog.rs`, `src/features/v1/auth/jwt.rs`.

## D39: Constant-time comparison uses the `subtle` crate

- **Status:** `DECIDED` (2026-11-07). Implements D35.
- **Context:** Neither `recordlog-api-rust` nor `kafka-api-gateway-rust` has constant-time comparison code or the `subtle` crate (`OBSERVED`). D32 says a crate outside the references needs your approval.
- **Decision:** P2 adds the `subtle` crate and compares secrets and tokens with it.
- **Affects:** `Cargo.toml`, `src/middleware/*`, `PROJECT-CONVENTIONS.md` section 13.

## D40: P2 crates and features

- **Status:** `DECIDED` (2026-11-07), under D32 (same version lines as the references). This is the `DECISIONS.md` line that `PROJECT-CONVENTIONS.md` section 15, rule 13 asks for.
- **Evidence (`OBSERVED`, `recordlog-api-rust/Cargo.toml`):** `jsonwebtoken` 11 with `rust_crypto`, `utoipa` 6, `utoipa-scalar` 0.4 with `axum`, `serde_json` 1 as a normal dependency, `tower-http` 0.6 with `catch-panic` and `cors`.
- **Decision:** P2 adds exactly these. `serde_json` moves from dev-dependencies to dependencies because the `utoipa` path examples use it. `subtle` 2 comes from D39.
- **Affects:** `Cargo.toml`.

## D41: Login rejects users with `isActive = 0`

- **Status:** `DECIDED` (2026-11-07).
- **Context:** `01tportalUsers` and `02tapiUsers` both have an `isActive` bit column (`FACT`, your query result). The recordlog queries ignore it.
- **Decision:** The portal and API user lookups add `AND isActive = 1`, so an inactive user is treated like an unknown user.
- **Affects:** `src/db/api_users.rs`, `src/db/portal_users.rs`.

## D42: One 401 for every failed login, and one bcrypt check every time

- **Status:** `DECIDED` (2026-11-07).
- **Context:** `recordlog-api-rust` returns `USER_NOT_FOUND` for an unknown API user and `INVALID_CREDENTIALS` for a wrong password, and skips bcrypt for an unknown user. `FEATURES.md` F22 says wrong user and wrong password return the same response. An unknown user answered faster than a wrong password, so the response time showed which users exist.
- **Decision:** Portal login and API login return `UNAUTHORIZED` / `INVALID_CREDENTIALS` (401) for an unknown user, an inactive user and a wrong password. Every attempt runs one bcrypt check; a missing user is checked against a fixed cost-12 dummy hash and never matches. `USER_NOT_FOUND` is not ported. The cost 12 matches the existing hashes (`OBSERVED`: `kafka-api-gateway-rust/src/auth/password.rs`).
- **Affects:** `src/security.rs`, `src/features/v1/auth/service.rs`, `src/pages/login.rs`, SPEC section 11.

## D43: Health includes the database and returns 503 while it is down

- **Status:** `DECIDED` (2026-11-07). Amends D19.
- **Context:** The P1 response had only `data.app` and said the database part comes in P3. `recordlog-api-rust` returns `data.app` and `data.db` and answers 503 when the probe fails.
- **Decision:** `GET /api/v1/health` returns `data.app` and `data.db` and returns 503 `SERVICE_UNAVAILABLE` / `DB_PROBE_FAILED` while `SELECT 1` fails within 5 seconds. The pages `/healthz`, `/healthz/app` and `/healthz/db` answer 200 and show the database as DOWN. `SERVICE_UNAVAILABLE` (503) is added as the eighth error code.
- **Affects:** `src/features/v1/health/*`, `src/pages/healthz.rs`, `src/errors/code.rs`, `src/errors/catalog.rs`, SPEC sections 4.1 and 11.

## D44: Product name on the pages

- **Status:** `DECIDED` (2026-11-07).
- **Decision:** The login, home, about and health pages show "Gmail data gateway API", the same name as the OpenAPI title. The login heading reads "Gateway Login". The home and about texts are written for jobs.
- **Affects:** `src/components/*`, `src/pages/*`.

## D45: P3 crates

- **Status:** `DECIDED` (2026-11-07), under D32 (same version lines as the references). This is the `DECISIONS.md` line that `PROJECT-CONVENTIONS.md` section 15, rule 13 asks for.
- **Evidence (`OBSERVED`, `recordlog-api-rust/Cargo.toml`):** `tiberius` 0.12 (`tds73`, `rustls`), `bb8` 0.9, `bb8-tiberius` 0.16 (`with-tokio`, `tds73`, `tls`), `bcrypt` 0.19, `dioxus` 0.7 (`macro`, `html`, `hooks`, `signals`), `dioxus-ssr` 0.7.
- **Affects:** `Cargo.toml`.

## D46: P4 gateway client

- **Status:** `DECIDED` (2026-11-07), under D32 for the crate.
- **Evidence (`OBSERVED`):** `recordlog-api-rust/Cargo.toml` has `reqwest` 0.12 with `json` and `rustls-tls`. `kafka-api-gateway-rust` returns `statusCode` 202 and `data` of `{ topic, correlationId }` (`SuccessResponse::accepted`, `HttpPublishData`), so the D29 rename is in that code and the `data` shape is settled.
- **Decision:** P4 adds `reqwest` as in the reference. `post_to_gateway` reads the env and calls `post_to_gateway_at`, which takes the gateway url and the four credentials as a `GatewayTarget`. Tests start a fake gateway on a free local port and call `post_to_gateway_at`, so they need no env variables and no change to the shared test env. `KAFKA_GATEWAY_FAILED` (500) is added to the error catalog.
- **Affects:** `Cargo.toml`, `src/clients/kafka_gateway.rs`, `src/errors/catalog.rs`, `tests/gateway.rs`, SPEC section 7.

## D47: P5 extract request, credentials and Gmail session

- **Status:** `DECIDED` (2026-11-07). Parts marked `PROPOSED` are my choices, open to change.
- **Evidence (`OBSERVED`):** your run of `[03spgetLastDateAppliedJobs]` returned `2026-08-19 11:25:07.0000000 +05:30`; `[05spgetActiveGoogleOAuthCreds]` returns the credentials as json in `notes` and raises 50002 (no app row) and 50003 (no active token); your example dates are `YYYY/M/D`; Google's documentation confirms the list, get and token calls.
- **Decisions:**
  - Request: modes, fields and rules as in SPEC section 5.1, plus `inputMailsCount` of at least 1 when given (`PROPOSED`) and unparsable dates are 400.
  - Dates: `YYYY/M/D` (zero padding optional) means midnight India time (+05:30). You delegated this choice. Gmail gets exact unix seconds. Revisit if dates look wrong in production.
  - The procedures run on the service database login (SPEC section 9.1); the pool is added in P5.
  - Credentials: 50002 is `CLIENT_ID_NOT_FOUND` (404), 50003 is `NO_ACTIVE_CREDENTIALS` (401), 50001 on the last-date procedure is `NO_EMAIL_DATA` (404), anything else is `EXTRACT_FAILED` (500). `APPS_TABLE_MISSING` and `TOKENS_TABLE_MISSING` are not ported (your answer).
  - Gmail session: credentials are read once per process; the access token is cached until 60 seconds before it expires; a 401 from Gmail refreshes the token once and retries once; status mapping follows SPEC section 5.5; concurrent calls share one refresh.
  - New catalog entries: `GMAIL_SESSION_EXPIRED`, `NO_ACTIVE_CREDENTIALS`, `GMAIL_ACCESS_DENIED`, `GMAIL_RATE_LIMIT`, `NO_EMAIL_DATA`, `CLIENT_ID_NOT_FOUND`, `EXTRACT_FAILED`. Their message texts are new (`PROPOSED`).
  - Layout: `src/features/v1/extract_mails/` (model, query, service), `src/clients/gmail.rs`, `src/db/applied_jobs.rs`, `src/db/google_oauth.rs`. No route yet; the route comes in the phase that publishes.
- **Affects:** SPEC sections 5.1 to 5.5, `src/errors/catalog.rs`, `src/db/*`, `src/clients/gmail.rs`, `src/features/v1/extract_mails/*`, `tests/gmail.rs`.

## D48: P6 reading, chunked publish and the `extractMails` route

- **Status:** `DECIDED` (2026-11-08, you approved the design). Details marked `PROPOSED` are my choices.
- **Evidence (`OBSERVED`):** the old reading code in `jobs-api-gateway` (git history before the TypeScript removal): `\p{C}` removal then whitespace collapse, groups of 20, pauses of 300 ms and 200 ms, drop rules. Gateway reply rules are D21.
- **Decisions:**
  - Layout: `reader.rs` (paging, grouped reads, cleaning, IST dates), `publisher.rs` (chunks, events, UUIDv7), `handler.rs` (route), and `service.rs` ties them together. `publish_extract` takes the config and the gateway target as parameters so tests use a fake gateway.
  - Route: `POST /api/v1/admin/extractMails`, protected by the `Auth` extractor (client headers and bearer token, any role like the old `Auth: true`).
  - Concurrency: groups of 20 run on a `tokio::task::JoinSet`; results are put back in id order. No extra crate.
  - Limit (`PROPOSED`): checked after each group, not each page. Same result list, fewer reads.
  - Cleaning: same as the old code, so a removed control character leaves no space. The regex builds once; if it ever failed to build, cleaning falls back to removing `char::is_control` characters (no `expect`, `PROJECT-CONVENTIONS.md` section 15 rule 5). A unit test checks that it builds.
  - Dates (`PROPOSED`): comment and weekday are dropped before parsing, to match the leniency of JavaScript `Date`. Anything still unreadable drops the mail.
  - Publish: `records.reverse()` then chunks of 100; each chunk gets `Uuid::now_v7()`; the first failure stops the run. The error keeps `KAFKA_GATEWAY_FAILED` and its message gets ` Chunks already published: N of M.` added through the new `ApiError::with_message`.
  - Gateway target: `gateway_target_from_env()` is split out of `post_to_gateway` so the service can pass it to the publisher.
  - Response: as in SPEC section 5.6; message text is `PROPOSED`.
- **Affects:** SPEC sections 5.3 and 5.6, `src/features/v1/extract_mails/*`, `src/clients/kafka_gateway.rs`, `src/errors/api_error.rs`, `src/openapi/*`, `tests/extract_*.rs`, `tests/openapi.rs`.

## D49: New crates `uuid` and `regex` (P6)

- **Status:** `DECIDED` (2026-11-08, you approved both).
- **Decisions:**
  - `uuid` 1 with feature `v7`: correlation ids are UUIDv7 (D3). Latest on crates.io when checked: 1.29.1.
  - `regex` 1 with default features: the `\p{C}` character class of the cleaning rule needs Unicode category tables. Latest on crates.io when checked: 1.13.1.
  - `futures` was not added; `tokio::task::JoinSet` covers the concurrent reads.
- **Affects:** `Cargo.toml`, `Cargo.lock` (you regenerate it on your first cargo run).

## D50: P7 subscriber design

- **Status:** `DECIDED` (2026-11-08, you approved the design and then the xtask aliases for P7).
- **Evidence (`OBSERVED`):** the recordlog Rust subscriber (`transport.rs`, `gateway.rs`, `main.rs`, `event.rs`, `status.rs`, `retry.rs`, `failure.rs`, `time.rs`), read in full on 2026-11-08. SPEC section 8.1 now records the frames.
- **Decisions:**
  - A workspace member `subscriber` (library plus the `subscriber` binary), depending on the root crate for `env` and `logging`. The library lets integration tests use a fake gateway.
  - Logging goes through `tracing` with the root crate's formatter, not `println!` as in recordlog.
  - No `expect` on the pending-publish lock; a poisoned lock is still used.
  - `GatewayConfig` (URL plus the five header values) and `Backoff` are parameters, so tests run against a fake WebSocket gateway built with `axum` (`ws` feature, dev-dependency) with a 10 ms backoff.
  - `publish_status` and the failure helpers take the topic names as parameters; `Topics::from_env` reads them from the env.
  - The retry header is `x-jobs-retry-count`. The recordlog header is not read.
  - Error text from event validation never echoes values, so mail content cannot reach a log (rule 4); unknown frames are logged by type only.
  - No handlers in P7: `main` classifies the topic and logs, and nothing is acknowledged until P8.
  - The three subscriber aliases (`dev-subscriber`, `start-subscriber`, `build-subscriber`) are added now, as BUILD.md section 2 lists them under P7.
- **Corrected during the build:** the status stage and status names were first written from memory and were wrong; they now match SPEC section 6 (`RECEIVED` to `COMPLETED`, `FAILED`; `STARTED`, `SUCCEEDED`, `FAILED`).
- **Affects:** `subscriber/*`, `Cargo.toml` (workspace members), `xtask/src/main.rs`, `.cargo/config.toml`, SPEC section 8.1.

## D51: New crates for the subscriber (P7)

- **Status:** `DECIDED` (2026-11-08, you approved them with the design).
- **Decisions:**
  - `tokio-tungstenite` 0.28 with `connect` and `rustls-tls-webpki-roots`, the version recordlog's code was written against (latest on crates.io when checked: 0.30.0, not adopted to keep the same API and TLS setup).
  - `futures-util` 0.3 for the websocket stream and sink.
  - `axum` 0.8 with the `ws` feature as a dev-dependency of `subscriber` only (fake gateway in tests).
  - `tracing`, `serde`, `serde_json`, `uuid`, `chrono` and `tokio` are already used by the root crate.
  - `sqlx` is not added; it belongs to P8.
- **Affects:** `subscriber/Cargo.toml`, `Cargo.lock`.

## D52: P9 `gen-token` design and xtask crates

- **Status:** `DECIDED` (2026-11-09, you chose the production env file; the rest follows SPEC section 12 and F40).
- **Evidence (`OBSERVED`):** the old `src/lib/generate-token.ts`, `getGoogleOAuthApp.ts` and `spupsertGoogleOAuthToken.ts` from the TS tarball, and the Azure script of `[04spupsertGoogleOAuthToken]`, read on 2026-11-09.
- **Decisions:**
  - `cargo gen-token` loads `.env.production`. The old `token:gen` script loaded `.env.development`.
  - The flow is the old one: read the client id and secret of `Google_APPID` from `[05tgoogleOAuthApps]`, print the consent URL (offline access, forced consent, redirect `http://localhost:3000`, scopes `gmail.readonly` and `drive`), read the pasted code, exchange it at Google's token endpoint with `reqwest`, store the token through `[04spupsertGoogleOAuthToken]`.
  - Behavior change: the old script printed the whole refresh token. The Rust command prints the first four and last four characters with the length (F40: tokens are never printed in full).
  - The pasted code may be the bare code, a percent-encoded code, or the whole redirect address; the code is taken from each (my addition, so a copy from the address bar works).
  - The database functions (`get_app`, `upsert_refresh_token`) live in `src/db/google_oauth.rs`; `iso_now_ist` in `logging.rs` is now public for the log line.
  - New crates for `xtask`, all already used by the root crate: `reqwest` (0.12, `json`, `rustls-tls`), `serde` (`derive`) and `tokio` (`rt`, a current-thread runtime for the command).
  - The `docker-*` aliases stay in P10.
- **Affects:** `xtask/*`, `.cargo/config.toml`, `src/db/google_oauth.rs`, `src/logging.rs`, `Cargo.lock`.

## D53: P10 Docker, CI and repository docs

- **Status:** `DECIDED` (2026-11-09, you chose to rewrite the API Dockerfile for Rust; the rest follows D20, D25 and the recordlog files).
- **Evidence (`OBSERVED`):** the jobs and `recordlog-api-rust` Docker files, `release.yml` of both Rust repos (identical to each other), the jobs `.gitignore`, `src/app.rs` and `xtask`, read on 2026-11-09. The `recordlog-api-rust` API `docker/Dockerfile` still builds with Bun, so there is no Rust API image to copy.
- **Decisions:**
  - `docker/Dockerfile.subscriber` builds `--package subscriber` in a `rust:1-bookworm` stage and runs it in `debian:bookworm-slim` with CA certificates, like recordlog.
  - `docker/Dockerfile` builds `--package jobs-api-gateway` (binary `main`) the same way and sets `VERCEL_DEV_PORT=8091` (the `.env.production` `APP_PORT`), because `xtask` normally passes it. It needs no Tailwind CLI because `public/global.css` is committed; run `cargo css` and commit the file after a style change. The API service in compose stays commented out because the API runs on Vercel.
  - `docker/docker-compose.yml` is named `jobs-api-gateway`, runs only `jobs-subscriber` with `../.env.production`, and drops `NODE_ENV` (`APP_ENV` comes from the env file).
  - `.dockerignore` matches recordlog's (`target`, `.git`, `.github`, `.env*`, `docs`, `tests`, `node_modules`). Env files reach the container only through `env_file`.
  - `release.yml` is the `kafka-api-gateway-rust` file (D25, untested until you run it in GitHub Actions).
  - `xtask` gets the `docker` task and the ten `docker-*` aliases from recordlog (D20).
  - `README.md` and `proj-flowchart.txt` are rewritten for the Rust workspace. `CHANGELOG.md` is written by semantic-release, so it is not edited by hand. `structure.txt` is not regenerated here because the command that builds it is `UNKNOWN`.
- **Affects:** `docker/*`, `.dockerignore`, `.github/workflows/release.yml`, `xtask/src/main.rs`, `.cargo/config.toml`, `README.md`, `proj-flowchart.txt`.

## D55: `cargo extract-mails` for live checks

- **Status:** `DECIDED` (2026-11-09, you asked for a command that skips the token auth so a few mails can be tested in P11).
- **Decisions:**
  - `cargo extract-mails <Bulk|Increment|Sync> "<gmail query>" [--count N] [--after YYYY/M/D] [--before YYYY/M/D]` calls the same `extract_mails` service as the route, without the HTTP route, client headers or JWT.
  - It always loads `.env.development`, so test data goes to the development schemas.
  - It prints the status, record count, chunk count and the correlation ids. The arguments follow the request body of SPEC section 5.1 and the same validation applies.
- **Affects:** `xtask/src/extract_mails.rs`, `xtask/src/main.rs`, `.cargo/config.toml`, `README.md`.

## D56: One-line build progress and `cargo verify`

- **Status:** `DECIDED` (2026-11-09, you asked for the compile output to show on one overwritten line for every alias).
- **Decisions:**
  - The `xtask` alias runs `cargo run --quiet`, so building `xtask` itself prints nothing unless it fails. This hides the first compile of the tool, which can take a while; a warning or error still shows.
  - `dev`, `start`, `preview`, `build-prod`, `dev-subscriber`, `start-subscriber` and `build-subscriber` first build with `quiet::run`, then start the program with `cargo run --quiet`. `quiet::run` shows `Compiling <crate>` on one overwritten line and keeps every other line, so warnings, errors and `Finished` print.
  - `cargo verify` runs fmt, check, clippy and test in order and stops at the first failure. The test step shows only the summary lines of your old grep filter (Finished, Running, test result, FAILED, panicked, Doc-tests, errors, no SIGTERM lines).
  - The `docker-*` aliases are unchanged because Docker draws its own progress.
  - The old long commands in `docs/BUILD.md` stay valid.
- **Affects:** `xtask/src/quiet.rs`, `xtask/src/main.rs`, `.cargo/config.toml`, `docs/BUILD.md`, `README.md`.

## D57: Azure id range from the write stage to the read model

- **Status:** `DECIDED` (2026-11-09, you asked to fix the NULL `azure_id` in PostgreSQL before a production `Bulk` run, the way your `recordlog-api-rust` commit `b44d904` does it).
- **Evidence (`OBSERVED`):** the recordlog commit, the Azure write procedure (it already collects the new ids in `@insertedIds`), and the PostgreSQL function and procedure of the jobs database, read on 2026-11-09. Before this change the Kafka path always inserted `azure_id = NULL` and waited for the Azure sync.
- **Decisions:**
  - The Azure write procedure returns `fromId` and `toId` in its notes, and inserts oldest date first with ties by `emailId`.
  - The write-model handler copies them into the event as `azureWrite` for the read-model topic. The read-model handler passes them to `sp_kafka_apply_committed_records` as two new `IN` parameters, `NULL` when absent.
  - `fn_kafka_insert_raw_applied_jobs` inserts oldest date first with ties by `emailId`, and gives the k-th inserted row `fromId + k`, but only when `toId - fromId + 1` equals the number of rows it is about to insert. When the sizes differ, `azure_id` stays `NULL` and the Azure sync fills it later; nothing fails.
  - A replay of the write stage returns no range, so a read model that runs after a replay leaves `azure_id` `NULL`. The notes of a replay come from `07twriteOperation`, which does not store the range.
  - The new signatures are `fn_kafka_insert_raw_applied_jobs(uuid, jsonb, int, int)` and `sp_kafka_apply_committed_records(uuid, jsonb, int, int)`. The `GRANT EXECUTE` lines for `gdg_proj_service` must be run again for them.
- **Open item:** the development Azure schema has its own write procedure that I have not seen; it needs the same change before a development run.
- **Affects:** `subscriber/src/{event,azure,postgres}.rs`, `subscriber/src/handlers/{write_model,read_model}.rs`, `docs/SPEC.md`, the Azure write procedure, `fn_kafka_insert_raw_applied_jobs`, `sp_kafka_apply_committed_records`, the grant script.

## D58: P11 live verification results

- **Status:** `DECIDED` (2026-11-10, results of your own runs; they are `OBSERVED` from the terminals, the Vercel logs and the three databases you pasted).
- **Checks done:**
  - A real publish through the gateway: the subscriber connected with `SOURCE_CLIENT_ID=jobs-api-gateway`, the gateway accepted the chunks, and the subscriber received them. No old subscriber was running (you checked `docker ps`).
  - A full development run (`Increment`, 6 mails) and then a full production run: `Bulk` with `label:jobs-mails-applied-jobs-mails` through the Vercel preview URL (preview variables from Infisical, preview pointing at the production Azure schema and `jobs_data_db`), published 26 chunks of at most 100 records, 2519 records in total. Azure, PostgreSQL `raw_applied_jobs` and `bronze_applied_jobs` each hold 2519 rows, the Azure write operation table and `kafka_write_operation` each hold 26 operations with 2519 rows in total, and `azure_id` equals the Azure `ID` for the newest rows shown (D57 works).
  - The ids follow the date: the newest mail (2026-11-04) has id 2519 on both sides (the Azure insert and the PostgreSQL function sort by date, ties by `emailId`).
  - Status events were saved as sequences 1 to 6 per correlation id, Kafka lag was 0, each jobs topic has partition 0 only (so chunk order is kept and the D10 residual risk does not apply while topics have one partition).
  - Vercel (Hobby plan) function limit: the `Bulk` request for 2519 mails returned 200 `ACCEPTED`. The 26 `correlationId` timestamps span about 16 seconds of publishing, plus the Gmail read time before the first chunk (D2 stays: the route is synchronous).
  - The subscriber runs in Docker (`cargo docker-build`, `cargo docker-up`) with `.env.production` and holds one WebSocket to the gateway.
- **Found and fixed during P11:** PostgreSQL ids were in the wrong order and `azure_id` stayed NULL (D57 and the `fn_kafka_insert_raw_applied_jobs` change), the gateway `ack-received` message was logged as a warning, a `Bulk` run with the label typed without `-mails` found 0 mails (a client typo, not a bug).
- **Still open:** one real `Sync` read (it needs a stored date, now available), and one real `cargo gen-token` consent run, which you chose to skip because the stored token still works.
- **Affects:** `docs/PLAN.md` P11, no code.

## D59: The env schema moves into the `jobs-env` crate

- **Status:** `DECIDED` (2026-11-13, you asked for the same small env crate that `recordlog-api-rust` has).
- **Context:** The env schema and its loader lived in the root crate, so `xtask` had to depend on the whole server only to read the env.
- **Evidence (`OBSERVED`):** `recordlog-api-rust` has `crates/recordlog-env` for this (`rust-improvements.md`, I7).
- **Decision:** The new library crate `crates/jobs-env` holds `EnvSchema`, `AppEnv`, the global `env()` and `init()`, `load()`, `from_pairs()` and the error text mapping. The root crate keeps `config::env::{Env, env, init}` as a re-export, so no other code changed. `envy` moved from the root `Cargo.toml` into the new crate.
- **Consequences:**
  - `xtask` reads the env through `jobs-env` only. The subscriber still imports it through the root crate.
  - Both Dockerfiles copy the folder (`COPY crates ./crates`). The Docker images were not built after this change.
- **Affects:** `Cargo.toml`, `crates/jobs-env`, `src/config/env.rs`, `src/schemas/mod.rs`, `xtask/Cargo.toml`, `docker/Dockerfile`, `docker/Dockerfile.subscriber`.

## D60: `gen-token` and `extract-mails` run from the `jobs-tools` crate

- **Status:** `DECIDED` (2026-11-13, you did not want `xtask` to compile the whole server on every build).
- **Context:** After D59, `xtask` still depended on the root crate, because `gen-token` (D52) and `extract-mails` (D55) call server code.
- **Decision:** The new binary crate `crates/jobs-tools` holds `gen_token.rs` and `extract_mails.rs`, moved unchanged, and a small `main.rs` that picks the task from the first argument. The aliases do not change. `xtask` loads and validates the env file as before (production for `gen-token`, development for `extract-mails`), then runs `cargo run --package jobs-tools -- <task> <arguments>`. The tool inherits the env and reads no file.
- **Consequences:**
  - `cargo tree -p xtask --prefix none | sort -u | wc -l` prints 75. The count before this change was not measured.
  - `cargo verify` passes. `cargo extract-mails Full "label:jobs"` printed the usage error from the tool, which shows the hand-over works. A real Gmail read and a real consent run were not repeated.
- **Affects:** `crates/jobs-tools`, `xtask/src/main.rs`, `xtask/Cargo.toml`, `Cargo.toml`. D52 and D55 now point to `crates/jobs-tools/src/` instead of `xtask/src/`.

## D61: Shared Rust docs, and the old standards file is renamed

- **Status:** `DECIDED` (2026-11-13, you want one name for the same standards in every Rust project).
- **Decision:** `docs/CODING-STANDARDS.md` and `docs/rust-improvements.md` are the shared files from `recordlog-api-rust`, with rule S7.1 and improvements I15.1 and I15.2 added. The jobs-only file that was called `CODING-STANDARDS.md` is now `docs/PROJECT-CONVENTIONS.md`, and its references in `README.md`, `structure.txt`, `DECISIONS.md` and `PLAN.md` are updated. The `.agent/` skills were not changed.
- **Affects:** `docs/CODING-STANDARDS.md`, `docs/rust-improvements.md`, `docs/PROJECT-CONVENTIONS.md`, `README.md`, `structure.txt`.

## D62: `start` and `preview` build in release mode, then run

- **Status:** `DECIDED` (2026-11-14, you do not want `cargo start` to stop when no build exists, or to run an old build after a code change).
- **Context:** The first xtask commit took the prebuilt `start` and `preview` from `recordlog-api-rust` (I13, I14). They only run an existing release binary and stop when there is none.
- **Decision:** `cargo start` (`.env.production`) and `cargo preview` (`.env.preview`) compile the CSS, build in release mode, then run, as they did before. `cargo build-prod` (`.env.production`) and `cargo build-preview` (`.env.preview`) stay as stand-alone build commands. I13 and I14 are not kept: `run_server` takes the release flag again, and `run_built` and `release_binary` are removed. D56 is true again.
- **Consequences (`OBSERVED`, your run):** after `cargo clean`, `cargo start` built in 4m 04s and then ran, and the second `cargo start` took 0.22s. `cargo preview` and `cargo build-preview` were not run by hand.
- **Affects:** `xtask/src/main.rs`, `docs/rust-improvements.md`.

## D63: The logger lives in the `jobs-logging` crate

- **Status:** `DECIDED` (2026-11-14, you want the subscriber to stop depending on the whole API crate, and it needs the logger).
- **Context:** The logger (`src/logging.rs`) was in the root crate, so the subscriber and the tools could only use it through the API crate. It is not in `jobs-env`, because `xtask` depends on `jobs-env` and would pull in `chrono` and `tracing-subscriber` again.
- **Decision:** The new crate `crates/jobs-logging` holds `init()` and `iso_now_ist()`, moved unchanged. `src/logging.rs` is one `pub use` line, so `jobs_api_gateway::logging` still works. The root `Cargo.toml` lists `jobs-logging` and no longer lists `tracing-subscriber`.
- **Consequences:** `cargo verify` passes. No import path changed.
- **Affects:** `Cargo.toml`, `crates/jobs-logging`, `src/logging.rs`, `docs/rust-improvements.md` (I15.2).

## D64: The subscriber no longer depends on the API crate

- **Status:** `DECIDED` (2026-11-14, you want the subscriber to stop pulling in the whole API stack).
- **Context:** `subscriber` used only the env, the logger and the Azure service pool from the root crate, but depended on all of it. The env (D59) and the logger (D63) were already in their own crates.
- **Decision:** The new crate `crates/jobs-azure` holds `AzurePool`, `public_pool` and `service_pool`, moved unchanged except the `env` import. `src/db/azure.rs` is one `pub use` line, so the API files did not change. `subscriber` depends on `jobs-env`, `jobs-logging` and `jobs-azure`. `bb8` and `bb8-tiberius` left the root `Cargo.toml`, and `tiberius` stays for its error type.
- **Consequences:**
  - `cargo tree -p subscriber --prefix none | sort -u | wc -l` prints 280. The count before this change was not measured.
  - `cargo verify` passes. The Docker images were not built after this change.
- **Affects:** `Cargo.toml`, `crates/jobs-azure`, `src/db/azure.rs`, `subscriber/Cargo.toml`, `subscriber/src`, `docs/rust-improvements.md` (I16), `docs/CODING-STANDARDS.md` (S8).

## D65: The remaining improvements from the shared checklist are applied

- **Status:** `DECIDED` (2026-11-14, you want the same improvements as the other Rust project, one by one, only where they fit).
- **Decision:** The subscriber lends the topics to the gateway (I17), moves the event frame (I18) and the payload into the failure context (I19), and reads event and status payloads in place (I20, I21). `EnvSchema` no longer derives `Clone` and has a hand-written `Debug` that shows only safe fields (I24). I22 is skipped: the original payload must survive for the retry path. I23 is D62.
- **Consequences:**
  - `cargo verify` passed after each change. No behavior changed. The allocation savings are reasoned, not measured.
  - The standards S9, S10 and S11 are in `docs/CODING-STANDARDS.md` with the same numbers as the other project.
- **Affects:** `subscriber/src/topics.rs`, `subscriber/src/gateway.rs`, `subscriber/src/main.rs`, `subscriber/src/handlers`, `subscriber/src/event.rs`, `subscriber/src/status.rs`, `crates/jobs-env/src/schema.rs`, `docs/rust-improvements.md`, `docs/CODING-STANDARDS.md`.

## D66: The shared improvements I25 to I34 are applied where they fit

- **Status:** `DECIDED` (2026-11-15, you want the same improvement and standard numbers across your Rust projects, one by one, only where they fit).
- **Decision:** I26 (borrowed client headers, `NoAuth` is an empty marker), I27 (`Cow` claims, with the new S12), I29, I33 and I34 are applied as in the other project. Three are different here. I28 only drops `Clone` from `ApiUser`, because `login` already lends the hash and needs it for the dummy-hash check (D42). I31 only makes the gateway envelope borrow, because the event was already borrowed. I32 uses `Cow<'static, str>` instead of `&'static str`, because `extract_mails` builds its message at run time. I25 and I30 are skipped (no root `dotenvy`, no log-line validator). Two jobs-only entries are added: I29.1 (the refresh token in `google_oauth.rs`) and I30.1 (`clean_text` without a `Vec`).
- **Consequences:**
  - No behavior changed. The allocation savings are reasoned, not measured.
  - `NoAuth` no longer carries the headers, `JwtClaims`, `GatewayPublishRequest`, `AppHealthData`, `SuccessResponse`, `ErrorResponse` and `ApiError` change shape, and `tests/auth.rs`, `tests/auth_extractor.rs` and `tests/gateway.rs` were adjusted.
  - The standard S12 is in `docs/CODING-STANDARDS.md` with the same number as the other project.
- **Affects:** `src/schemas/auth.rs`, `src/schemas/response.rs`, `src/middleware/no_auth.rs`, `src/middleware/auth.rs`, `src/features/v1/auth`, `src/features/v1/health`, `src/features/v1/extract_mails`, `src/clients/kafka_gateway.rs`, `src/errors/api_error.rs`, `src/db`, `tests`, `docs/rust-improvements.md`, `docs/CODING-STANDARDS.md`.

## D67: The shared improvements I35 to I49 are applied where they fit

- **Status:** `DECIDED` (2026-11-15, you want the same improvement numbers across your Rust projects, one by one, only where they fit).
- **Decision:** I35 (one buffer for the rendered page), I36 (`&'static str` page texts), I38, I39 (one client header check), I40, I42, I45, I46, I48 and I49 are applied as in the other project. I37 builds the OpenAPI JSON once, which keeps its text in memory for the whole run, and you chose to cache it. I44 is applied to `with_authorization` only, because the other two header lists in jobs add a slice of unknown length. I41, I43 and I47 are skipped: the tokio feature union rule, no header copy in the login test, and one send helper already exists.
- **Consequences:**
  - No behavior changed. The allocation savings are reasoned, not measured.
  - `credentials_match` is private to `no_auth.rs`, and the gate calls `check_client_headers`.
  - Dioxus props for titles, labels and the icon class are `&'static str`, so a page title built at run time would need a `Cow` or a `String` again.
  - No new standard was added, S12 is still the last one.
- **Affects:** `src/pages/render.rs`, `src/pages`, `src/components`, `src/openapi/mod.rs`, `src/middleware/no_auth.rs`, `src/middleware/server_gate.rs`, `tests/common/mod.rs`, `tests/auth_extractor.rs`, `tests/cors.rs`, `tests/gate.rs`, `docs/rust-improvements.md`.

## D68: The subscriber picks the `ring` TLS provider itself

- **Status:** `DECIDED` (2026-11-15, you accepted `ring`, after the subscriber container crashed with a missing rustls provider).
- **Decision:** `subscriber/Cargo.toml` depends on `rustls` 0.23 with `default-features = false` and the features `ring`, `std`, `tls12` and `logging`. `aws-lc-rs` was not chosen, because `ring` is already in `Cargo.lock` and `aws-lc-rs` adds a C build step to the Docker build.
- **Consequences:**
  - The subscriber no longer relies on another package to enable a provider. Adding or removing a dependency such as `reqwest` cannot break it again.
  - A second provider feature turned on anywhere in the subscriber tree would bring the same panic back, with the message "exactly one of aws-lc-rs and ring".
  - `Cargo.lock` changes and goes in the same commit.
- **Affects:** `subscriber/Cargo.toml`, `Cargo.lock`, `docs/rust-improvements.md` (I50, first written as I16.1).

## D69: The shared improvements I50 to I53 and standards S13, S14 are applied where they fit

- **Status:** `DECIDED` (2026-11-16, you want the same improvement and standard numbers across your Rust projects, one by one, only where they fit).
- **Decision:** the TLS provider fix, written first as the jobs-only I16.1 (D68), is renumbered I50. I52 is applied: the subscriber moves to `crates/subscriber`, and `xtask` stays in the root. I51 and I53 are skipped, because jobs already has the shared logging crate (I15.2) and chunked publishing (D10, D12). The jobs-only I51.1 adds the timestamp test to `jobs-logging`. S13 and S14 are added with the same numbers as the other project, and S14 lists the places in jobs that do not follow it yet.
- **Consequences:**
  - The package name stays `subscriber`, so the `cargo` aliases, `xtask` and `Cargo.lock` need no change. Both Dockerfiles lose their `COPY subscriber` line.
  - The images must be rebuilt by hand once after the move.
  - Older entries keep the path `subscriber/`, because they record what was true then.
- **Affects:** `Cargo.toml` (workspace members), `crates/subscriber`, `crates/jobs-logging`, `docker/Dockerfile`, `docker/Dockerfile.subscriber`, `README.md`, `docs/SPEC.md`, `docs/rust-improvements.md`, `docs/CODING-STANDARDS.md`.

## D70: The shared improvements I54 to I65 are applied where they fit, with three jobs-only additions

- **Status:** `DECIDED` (2026-11-17, you asked for a full audit of the whole project for clean, fast, low-memory code, and for the same improvement and standard numbers across your Rust projects).
- **Decision:** I55 to I57, I59 to I61 and I63 to I65 are applied. I54, I58 and I62 are skipped, because jobs already has them (`render_document`, `secrets_match`, one `verify_password`). Three jobs-only entries are added: I65.1 (`clean_text` keeps its `Cow`), I65.2 (the subscriber borrows event texts from the payload) and I65.3 (both Docker builds use cache mounts and `--locked`, and run as a non-root user). S15 to S17 are added with the same numbers as the other project, and the jobs-only S17.1 is added. Considered and skipped: HTTP/2 in `reqwest`, a faster allocator, `MALLOC_ARENA_MAX`, a current-thread runtime, a limit on tasks per event and a workspace `[lints]` table.
- **Consequences:**
  - Two changes are visible to clients: the static files carry `Cache-Control: public, max-age=3600` (I56), and the CORS preflight answer carries `Access-Control-Max-Age: 3600` (I57). A changed stylesheet or logo can take up to one hour to reach a browser that already has it.
  - Release builds are slower (I55). `cargo dev` is not affected.
  - The fixed pages, the Scalar page and the JWT keys are built on first use, so a changed `JWT_SECRET` needs a restart, as before.
  - Parsed subscriber events borrow from their payload, so a test must keep the payload in a variable while it uses the event.
  - Docker builds need BuildKit, and the containers run as uid 10001.
  - `Cargo.lock` does not change. Nothing of this pass was compiled where it was written, so `cargo verify` is the first check.
- **Affects:** `Cargo.toml` and every crate manifest, `src/app.rs`, `src/middleware/cors.rs`, `src/pages`, `src/openapi/mod.rs`, `src/components/health_parts.rs`, `src/features/v1/auth/jwt.rs`, `src/features/v1/extract_mails/reader.rs`, `crates/subscriber`, `docker`, `tests`, `docs/rust-improvements.md`, `docs/CODING-STANDARDS.md`, `docs/BUILD.md`.

## D71: The shared improvements I66 to I82 are applied where they fit, with one jobs-only addition

- **Status:** `DECIDED` (2026-11-19, you asked for a full audit of recordlog-api-rust and for every new improvement that also suits jobs to be applied here afterwards).
- **Decision:** I66 to I72, I76, I77 and I81 are applied. I73, I74, I75, I78, I79 and I82 are skipped, because jobs already has them (the fake gateway tests, `verify_password` with a dummy hash, no `Debug` or `Clone` on the login types, `from_pairs` with `describe_envy_error`, the server gate tests, the Azure range in the read-model call). I80 is skipped, because `tests/gateway.rs` reads the reply fields. One jobs-only entry is added: I68.1 (the next stage gets a borrowed view of the payload with the Azure range written in, instead of a copy of the payload). I65.2 and I65.3 are renumbered to I66 and I67 and S17.1 to S18, because the other project got the same changes, and S19 to S22 are added with the same numbers as the other project.
- **Consequences:**
  - `PublishRequest` borrows its topic, key, headers and value, so a caller keeps the value in a variable while it publishes. The tests in `crates/subscriber/tests` were changed to match.
  - The read-model event is the write-model payload as it came, with `azureWrite` written after the other fields. A field the subscriber does not know is still passed on. The payload is not edited, so a failed publish still retries the original event (I22).
  - The handlers get the topic names from `Topics` and no longer read the env for every event. Log lines and log targets are the same as before.
  - `Cargo.lock` does not change. Nothing of this pass was compiled where it was written, so `cargo verify` is the first check. Both Docker images must be built by hand.
  - D70 keeps the old numbers I65.2, I65.3 and S17.1, because it records what was true then.
- **Affects:** `crates/subscriber` (`transport.rs`, `status.rs`, `failure.rs`, `event.rs`, `text.rs`, `lib.rs`, `main.rs`, `handlers`, `tests`), `src/features/v1/health/service.rs`, `src/components/health_parts.rs`, `src/errors/panic.rs`, `crates/jobs-azure/src/lib.rs`, `docs/rust-improvements.md`, `docs/CODING-STANDARDS.md`, `docs/DECISIONS.md`, `docs/BUILD.md`.

---

## Open items (not decisions)

| ID | Item | Class |
| --- | --- | --- |
| O1 | Chunk publish order. | Resolved by D10 |
| O2 | Failure of one chunk after earlier chunks succeeded. | Resolved by D11 |
| O3 | New `extractMails` response shape for several `correlationId`s. | Resolved by D12 |
| O4 | `CONFLICT`: `recordlog-api-rust` expects `statusCode` in the gateway reply, but `kafka-api-gateway-rust` returned `httpCode`. | Resolved by D21 and D29 (rename done by you) |
| O11 | Field name in the jobs API's own responses. | Resolved by D22 |
| O12 | Whether client secrets and tokens are compared in constant time (`PROJECT-CONVENTIONS.md` section 13, not part of D28). | Resolved by D35 |
| O5 | `OBSERVED`: the kafka gateway `http-publish` request struct has only `topic`, `correlationId` and `value`, with no `deny_unknown_fields`, and uses `correlationId` as the Kafka message key. The old jobs schema allowed optional `key` and `headers`. The Rust jobs client sends only the three fields. | Resolved by evidence, to confirm in SPEC |
| O6 | Environment variable name (`APP_ENV` vs `NODE_ENV`). | Resolved by D13 |
| O7 | `OBSERVED`: `.agents/state/checkpoint.md` holds sample content (an `acme-widgets` project), not real project state. | Acceptable, to replace on first save |
| O8 | Whether the `drive` OAuth scope is still needed. | Resolved by D14 |
| O9 | Rust toolchain use. | Resolved by D15 |
| O10 | Error catalog scope. | Resolved by D19 |
| O13 | One real `Sync` read and one real `cargo gen-token` consent run. | Open, optional (D58) |