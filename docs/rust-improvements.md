# Rust Improvements: reusable checklist

Changes we agreed on in recordlog-api, written so they can be reused on another Rust project. An entry is added only after it is agreed and applied. The same file is kept in every Rust project of ours.

## I1. Borrow arguments instead of copying them (xtask)

**Change**: `package_args` returns `impl Iterator<Item = &str>` instead of `Vec<String>`. `run_step` takes `I: IntoIterator<Item = S>, S: AsRef<OsStr>` instead of `&[String]`. `run_verify` uses `&[&str]` slices instead of `vec!` plus `.to_string()`.

**Why**: `Command::args` only reads the text. Copying every argument into a `String` allocates for nothing.

**Check**: `cargo check -p xtask` passes.

**Rule**: see S1 in the Rust Coding Standards doc.

## I2. Reuse one buffer when reading lines (xtask quiet.rs)

**Before**: `for line in BufReader::new(stdout).split(b'\n')` created a new `Vec<u8>` for every line, then `String::from_utf8_lossy(&line?).into_owned()` copied it into a new `String`. Two heap allocations per line of cargo output.

**After**: `let mut raw = Vec::new();` is created once before a `loop`. Each round calls `raw.clear()` then `reader.read_until(b'\n', &mut raw)?`, and `String::from_utf8_lossy(&raw)` only borrows when the bytes are valid UTF-8. The same memory is reused for every line.

**Detail**: `read_until` keeps the trailing newline, `split` dropped it, so we `raw.pop()` it to keep the output identical. A return of `0` means end of input.

**Why**: allocating inside a loop repeats the cost on every round. Clearing a buffer keeps its memory, so later rounds allocate nothing.

**Check**: `cargo check -p xtask` passes.

**Rule**: see S2 in the Rust Coding Standards doc.

## I3. Return borrowed pieces instead of a new String (xtask quiet.rs)

**Before**: `fn progress_text(plain: &str) -> Option<String>` built `format!("{first} {name}")`, a new `String` for every progress line, only to print it once.

**After**: `fn progress_text(plain: &str) -> Option<(&str, &str)>` returns the two words as borrowed slices of the input line, and the caller prints them with `write!(out, "...{verb} {name}")`. No allocation.

**Detail**: the returned `&str`s live inside `plain`, so the compiler infers they cannot outlive it. No explicit lifetime is needed because there is only one input reference. The unit test now compares with `Some(("Compiling", "ring"))`.

**Check**: `cargo verify` passes, including the 6 xtask tests.

**Rule**: see S1 in the Rust Coding Standards doc.

## I4. Stop `cargo verify` from invalidating the build cache (xtask quiet.rs)

**Problem**: `cargo verify` re-ran `cargo check` in about 8s and `cargo test` in about 54s even when nothing changed, and a plain `cargo check` afterwards recompiled `ring`, `rustls` and `reqwest`.

**Found by**: Dheeraj, who noticed that `cargo verify` stayed slow on a warm cache and refused to accept it as normal.

**Cause**: `cargo xtask` is `cargo run -p xtask`. `cargo run` sets variables such as `CARGO_MANIFEST_DIR` and `CARGO_PKG_NAME` for the xtask process, and every nested `cargo` command inherited them. The build script of `ring` tracks these variables, so a nested cargo and a direct cargo saw different values and kept invalidating each other. Found with `CARGO_LOG=cargo::core::compiler::fingerprint=info cargo verify`, which printed `EnvVarChanged` with the variable name and old and new values.

**Before**: the `sh` command in `quiet::run` inherited the full environment of the xtask process. A first attempt, `cmd.env_remove(...)` in `run_step`, did nothing because `quiet::run` builds a new `Command` and copies only the program and arguments.

**After**: `quiet::run` removes every inherited variable that `cargo run` sets (`CARGO_PKG_*`, `CARGO_MANIFEST_*`, `CARGO_CRATE_NAME`, `CARGO_BIN_NAME`, `CARGO_PRIMARY_PACKAGE`) from the `sh` command before spawning.

**Result**: on a warm cache `cargo verify` went from check 8.6s, clippy 2.3s, test 54s to 0.24s, 0.28s and 0.27s. A plain `cargo check` and `cargo check --workspace --all-targets` after verify stay at about 0.25s.

**Rule**: see S3 and S4 in the Rust Coding Standards doc.

**Still to check**: `run_server` and `run_subscriber` in `main.rs` spawn cargo directly and may inherit the same variables.

## I5. Reuse one String when stripping colour codes (xtask quiet.rs)

**Before**: `fn strip_ansi(line: &str) -> String` created a new `String` for every line of cargo output and the caller threw it away after one use.

**After**: `fn strip_ansi_into(line: &str, plain: &mut String)` clears the caller's `String` and fills it. `quiet::run` creates `let mut plain = String::new();` once before the loop and passes it in each round. After the first few lines the buffer has enough capacity and no further allocation happens.

**Detail**: the `(verb, name)` pair returned by `progress_text` borrows from `plain`. It is used before the next round clears `plain`, so the borrow is valid. The test now checks the buffer after the call.

**Check**: `cargo verify` passes, including the 6 xtask tests.

**Rule**: S2 in the Rust Coding Standards doc (reuse a buffer inside a loop).

## I6. One shared function to clean the cargo environment (xtask main.rs, quiet.rs)

**Before**: the cleanup loop from I4 lived inside `quiet::run`. `run_server` and `run_subscriber` in `main.rs` spawn `cargo run` directly with `Command::new("cargo")` and did not clean the inherited variables, so the dev server could invalidate the build cache the same way `verify` did. This part is not measured yet, it follows from the cause proved in I4.

**After**: the loop moved into `pub fn clean_cargo_env(command: &mut Command)` in `quiet.rs`. `quiet::run`, `run_server` and `run_subscriber` all call it. The dead `cmd.env_remove("CARGO_MANIFEST_DIR")` line in `run_step` was deleted.

**Why**: one rule in one place. If the list of variables ever changes, there is one function to edit.

**Check**: `cargo verify` passes.

**Rule**: S3 and S4 in the Rust Coding Standards doc.

## I7. Move the env schema into a small crate so xtask stops depending on the server (crates/recordlog-env)

**Problem**: `xtask` depended on the whole `recordlog-api` crate only to read `Env` (the validated env schema and its `app_port`). That pulled axum, tokio, reqwest, tiberius, rustls, dioxus and more into every `cargo xtask` build. `cargo tree -p xtask --prefix none | sort -u | wc -l` printed **358** packages.

**Found by**: Dheeraj, who wanted the env schema kept in one place, and the review of the xtask files.

**Before**: `xtask -> recordlog-api (whole server)`, schema in `src/schemas/env.rs`, `load()` in `src/config/env.rs`.

**After**: new library crate `crates/recordlog-env` with `src/schema.rs` (the `EnvSchema` struct), `src/env.rs` (`EnvSchema::load()`) and `src/lib.rs` (module list and `pub use schema::EnvSchema;`). `xtask`, the server and `subscriber` depend on it. The server keeps `config::env::{Env, env, init}`, so no other code changed. `xtask` now depends on `recordlog-env` only, and the same command prints **73** packages.

**Detail**: an `impl EnvSchema` block must live in the crate that defines the struct, so `load()` had to move with the schema. The root workspace lists `crates/recordlog-env` as a member, and both Dockerfiles got `COPY crates ./crates`.

**Check**: `cargo verify` passes. A second `cargo verify` takes about 1s per step. The subscriber Docker image builds (cargo docker-build, 252s). The API docker/Dockerfile has the same COPY crates line but its image was not built.

**Rule**: see S5 in the Rust Coding Standards doc.

## I8. Merge cargo output with std::io::pipe instead of an extra sh process (xtask quiet.rs, main.rs)

**Before**: `quiet::run(command: &Command, ...)` started `sh -c 'exec "$0" "$@" 2>&1'` to merge cargo's stdout and stderr, and rebuilt a new `Command` from `get_program()` and `get_args()`.

**After**: `quiet::run(mut command: Command, ...)` creates `let (pipe_reader, pipe_writer) = io::pipe()?;`, gives `pipe_writer.try_clone()?` to `.stdout(...)` and `pipe_writer` to `.stderr(...)` of the original command, spawns it, and reads from `pipe_reader`. `run_step` passes `cmd` by value.

**Detail**: the `Command` keeps its own copy of the write end of the pipe, so the read loop would never see the end of the output. `drop(command)` right after `spawn()` closes it. Without that line `cargo verify` hangs. `std::io::pipe` is stable since Rust 1.87.

**Why**: one process less, no dependency on `sh`, no shell quoting, and the original `Command` with its settings is the one that runs (rule S4).

**Check**: `cargo verify` passes and finishes, from a clean target and on a warm cache.

**Rule**: see S6 in the Rust Coding Standards doc.

## I9. One helper for the repeated exit with a command's exit code (xtask main.rs)

**Before**: `exit(status.code().unwrap_or(1));` was written five times in `main.rs` (`run_css`, `run_server`, `run_subscriber`, `run_docker`, `clear_docker_logs`).

**After**: `fn exit_with(status: ExitStatus) -> !` holds the line once with a comment that explains why `1` is used (a signal ended the command, so there is no exit code). The five places call `exit_with(status);`.

**Detail**: the return type `!` tells the compiler the function never returns, so code after the call is not needed and the branches of a `match` still agree on their type.

**Why**: a rule written in one place can change in one place.

**Check**: `cargo verify` passes.

## I10. One helper for build then run (xtask main.rs)

**Before**: `run_server` and `run_subscriber` each repeated the same steps: build quietly, create the `cargo run` command, clean the environment, add `--quiet`, run it and exit with its exit code. They differed only in the package name and the `VERCEL_DEV_PORT` variable.

**After**: `fn build_and_run(package: &str, release: bool, port: Option<u16>) -> !` holds those steps once. `run_server` ends with `build_and_run("recordlog-api", release, Some(env.app_port))` and `run_subscriber` with `build_and_run("subscriber", release, None)`.

**Detail**: `Option<u16>` says in the type that the port is optional, and the port is turned into a `String` only when it exists. If cargo cannot start, the program now prints a clear message and exits with code 1, where the old `.expect` panicked with code 101.

**Check**: `cargo verify` passes. `verify` does not run `run_server` or `run_subscriber`, so these two paths need a manual run of `cargo dev` and `cargo dev-subscriber` to be fully confirmed.

## I11. Clear error messages instead of panics for failures the user can cause (xtask main.rs)

**Before**: a missing `tailwindcss`, a missing `docker`, or a missing env file ended in `.expect("...")` or `panic!(...)`. A panic prints a Rust crash report with a source location and exits with code 101, which looks like a bug in the tool.

**After**: `fn status_or_exit(command: &mut Command, failure: &str) -> ExitStatus` runs a command and, if it cannot start, prints `failure: reason` and exits with code 1. `run_css`, `run_docker`, `clear_docker_logs` and `build_and_run` use it. `load_env` prints the file name and the reason and exits with code 1.

**Detail**: the underlying error is now printed too (for example "No such file or directory"), which the old fixed messages left out.

**Check**: `cargo verify` passes. These error paths only run when something is missing, so `verify` does not exercise them.

**Rule**: see S7 in the Rust Coding Standards doc.

## I12. Pass the compose file path to the shell as an argument (xtask main.rs)

**Before**: `clear_docker_logs` built its shell script with `format!` and put the compose file path between single quotes inside it, converted with `.display()`. A path containing a single quote would break the command or run unintended shell code, `.display()` damages paths that are not valid UTF-8, and the Docker log format needed `{{{{` escaping.

**After**: the script is a fixed raw string that reads the path from `"$1"`. The path is added with `.arg(compose_file())` after the `"sh"` placeholder (which becomes `$0`), so it is never parsed as shell code and no lossy conversion happens. The inner command substitution is quoted too.

**Why**: data and code stay separate. Anything that comes from outside the script is passed as an argument, not pasted into the script text.

**Check**: `cargo verify` passes. The `sudo` path is not run by `verify` and was not tested by hand.

## I13. Remove a parameter that never varies (xtask main.rs)

**Before**: `fn run_server(profile: &str, release: bool)` was called only by the `dev` task, always with `false`, because release runs moved to `run_built`.

**After**: `fn run_server(profile: &str)` passes the literal `false` to `build_and_run`. The `dev` task calls `run_server("development")`.

**Why**: a parameter that always has the same value suggests flexibility that does not exist, and makes a reader check every caller. If a second caller appears later, the parameter can come back.

**Check**: `cargo verify` passes.

**Superseded**: I23 brought the `release: bool` parameter back, because `start` and `preview` now call `run_server` with `true`. This is the case the Why above allowed for.

## I14. Let the caller name the build task instead of guessing it from the profile (xtask main.rs)

**Before**: `run_built(profile)` printed "run `cargo build-...` first" and worked out the name with `if profile == "production" { "prod" } else { profile }`. That ties the message to how the aliases happen to be named and gives a wrong hint for any new profile.

**After**: `run_built(profile: &str, build_task: &str)`. The caller passes the task: `run_built("production", "build-prod")` and `run_built("preview", "build-preview")`. The message is ` run  `cargo {build\_task}`  first `.

**Why**: knowledge that belongs to the caller (which task builds this profile) should be passed in, not rebuilt inside the callee with a special case.

**Check**: `cargo verify` passes. The error message path only runs when no release build exists, so `verify` does not run it.

**Superseded**: I23 deleted `run_built`, so the `build_task` argument is gone. `start` and `preview` now build before they run, so no "run the build task first" message is needed.

## I15. Comment every function and keep the comments true (xtask main.rs, quiet.rs)

**Before**: `package_args`, `run_step` and `run_verify` had no comment while every other function did, there was no blank line between `run_step` and the comment of `run_server`, and the comment above `progress_text` still said it returns text such as "Compiling ring" although it had returned two separate words since I3.

**After**: each of the three functions has a one-line comment on its own line above it, the blank line is added, and the `progress_text` comment says it returns the verb and the crate name, such as `("Compiling", "ring")`.

**Why**: a comment that describes old behaviour is worse than none. When a change alters what a function returns, its comment is part of the change.

**Check**: `cargo verify` passes. The `quiet.rs` comment edit changes no code.

## I15.1. Move tasks that need the server into a tools crate (xtask main.rs, crates/jobs-tools)

**Problem**: after I7, `xtask` still depended on the whole `jobs-api-gateway` crate, because `gen-token` and `extract-mails` call server code (the Google OAuth database access and the extract service). Every `xtask` build compiled the server tree.

**Before**: `gen_token.rs` and `extract_mails.rs` lived in `xtask/src` and `xtask/Cargo.toml` depended on `jobs-api-gateway`, `reqwest`, `serde` and `tokio`.

**After**: both files moved unchanged to the new crate `crates/jobs-tools`, with a small `main.rs` that picks the task from the first argument. `xtask` loads and validates the env file, then `run_tool` calls `build_and_run("jobs-tools", ...)`, which passes the task name and the typed arguments after `--`. `xtask` now depends on `jobs-env` and `dotenvy` only.

**Detail**: `build_and_run` got a `program_args` parameter for the arguments after `--`. The tool inherits the env that `xtask` loaded, so it reads no file. The interactive `gen-token` still reads the pasted code from stdin, because the child process inherits it.

**Result**: `cargo tree -p xtask --prefix none | sort -u | wc -l` prints **75**. The count before this change was not measured.

**Check**: `cargo verify` passes: 6 `xtask` tests and 14 `jobs-tools` tests. `gen-token` and `extract-mails` were not run by hand, `verify` does not run them.

**Rule**: see S7.1 in the Rust Coding Standards doc.

## I15.2. Move the logger into its own small crate (crates/jobs-logging)

**Problem**: the logger (`src/logging.rs`) lived in the API crate, so the subscriber and the tools could only use it by depending on the whole API crate. That blocks I16, which moves the subscriber off the API crate.

**Before**: `src/logging.rs` held `init()` and `iso_now_ist()`, and the root `Cargo.toml` listed `tracing-subscriber`.

**After**: the code moved unchanged to the new crate `crates/jobs-logging` (`chrono`, `tracing`, `tracing-subscriber`). `src/logging.rs` is now one `pub use jobs_logging::{init, iso_now_ist};` line, so every old import path (`jobs_api_gateway::logging`) still works. The root `Cargo.toml` lists `jobs-logging` and no longer lists `tracing-subscriber`, because only the logger used it.

**Detail**: the logger is not in `jobs-env`, because `xtask` depends on `jobs-env` and would pull `chrono` and `tracing-subscriber` back in. A separate crate keeps the `xtask` count at 75.

**Check**: `cargo verify` passes.

**Rule**: see S8 in the Rust Coding Standards doc.

## I16. Move the subscriber off the API crate

**Before**: `subscriber` depended on `jobs-api-gateway` by path, but used only three things from it: `env()` and `init()`, the logger, and `service_pool()`. That pulled in the whole API stack (axum, dioxus, jsonwebtoken and the rest).

**After**: `subscriber` depends on `jobs-env`, `jobs-logging` and the new crate `crates/jobs-azure`, which holds the Azure pools (`AzurePool`, `public_pool`, `service_pool`). `src/db/azure.rs` in the API is now one `pub use` line, so the API files that import it did not change. The root `Cargo.toml` lost `bb8` and `bb8-tiberius`, because the API no longer names them. `tiberius` stays, because two API files use its error type. The six `use jobs_api_gateway::config::env::env;` lines in the subscriber became `use jobs_env::env;`.

**Result**: `cargo tree -p subscriber --prefix none | sort -u | wc -l` prints **280**. The count before this change was not measured.

**Detail**: both Dockerfiles use `COPY crates ./crates`, so the new crate needed no Docker change. The old Azure code in the API became a re-export, so the build never broke in between.

**Check**: `cargo verify` passes after each step.

**Rule**: see S8 in the Rust Coding Standards doc.

## I17. Lend the topics to the gateway instead of cloning them

**Before**: `Topics::subscribed()` built a `Vec<String>` by cloning three strings, and `gateway::run` took `topics: Vec<String>`. `run_session` only read the topics to send one subscribe frame each and never kept them.

**After**: `subscribed()` returns `[&str; 3]` that borrows from `Topics`. `run` and `run_session` take `topics: &[&str]`. `main` keeps the array in a variable before the `select!`, so the borrow lives as long as the future that uses it. The test helper `topics()` returns `&'static [&'static str]`, because the tests start `run` with `tokio::spawn`.

**Detail**: the saving is three small allocations, once at boot. The reason to change it is the rule: ownership should follow a real need.

**Why**: a function that only reads its input should borrow it, so the caller decides whether to copy.

**Check**: `cargo verify` passes.

**Rule**: see S1.

## I18. Move the event frame instead of copying it

**Before**: `parse_event` took `message: &Value` and ran `message.as_object().cloned()`. That deep-copied the whole parsed frame, payload included, for every event. It then removed five small control keys from the copy, and the original was dropped right after.

**After**: `parse_event` takes `message: Value`, `handle_text` passes it without a reference, and the map is moved out with `match message { Value::Object(fields) => fields, _ => Map::new() }`. The five control keys are removed from that same map. The `event ...` log line moved above the move, because `correlation_id` borrows from `message`. The three test calls pass the value without `&`.

**Detail**: the saving is reasoned, not measured. The subscriber was not run with real events, and the copy is plainly a duplicate of the whole frame.

**Why**: a function that keeps and edits data should own it, so no second copy is needed.

**Check**: `cargo verify` passes.

**Rule**: see S9.

## I19. Move the payload into the failure context instead of cloning it

**Before**: in `handle_stage_failure`, the failure path built `FailureContext` with `event.payload.clone()` and `event.meta.offset.clone()`. `StageFailure` only borrowed the event (`&'a GatewayEvent`), so the payload had to be copied. Nothing read those two fields afterwards. `FailureContext` needs to own the payload, because it is moved into the publish request.

**After**: `StageFailure` owns the event (`event: GatewayEvent`) and lost its lifetime parameter. The write-model and read-model handlers pass `event` instead of `&event`. `payload: event.payload` and `original_offset: event.meta.offset` move the fields out. Moving two fields while `transport: &event.transport` is borrowed is allowed, because they are different fields and `GatewayEvent` has no `Drop`. A comment above the line says why.

**Detail**: this is the rare path, but when Azure is down every event takes it, and each event runs on its own task, so many large payloads were copied at the same moment.

**Why**: a value that is not used again should be moved, not cloned.

**Check**: `cargo verify` passes.

**Rule**: see S9.

## I20. Read the payload in place instead of cloning it for serde

**Before**: `JobsEvent::parse` took `payload: &Value` and ran `serde_json::from_value(payload.clone())`, because `from_value` takes its `Value` by value. Every event got a temporary copy of the whole tree: array nodes, object keys and any field the struct ignores.

**After**: `Self::deserialize(payload)`. `&Value` is a serde `Deserializer` itself, so the struct is filled straight from the reference. The signature stays `&Value`, so the callers and tests did not change. The error text is the same, so `describe_shape` works as before.

**Detail**: each string is still copied once into the struct, which is needed because the struct owns its strings. Only the temporary tree is gone. The saving is smaller than I18, but this runs on every event.

**Why**: the clone existed only to satisfy an owning API, and a borrowed form of that API exists.

**Check**: `cargo verify` passes.

**Rule**: see S10.

## I21. Read the status payload in place too

**Before**: `StatusEvent::parse` in `subscriber/src/status.rs` ran `serde_json::from_value(payload.clone())`, the same clone as I20, on every status event.

**After**: `Self::deserialize(payload)`. The type already derived `Deserialize` and the file already imported it, so this was a one-line change and the signature stayed `&Value`.

**Why**: see I20. Status events are the most frequent events, because each write and read event publishes several of them.

**Check**: `cargo verify` passes.

**Rule**: see S10.

## I22. Set the Azure range in place instead of cloning the event

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: here `with_azure_write` takes `&event.payload` and returns a copy of the `Value` with the Azure id range set. That is the one copy the success path needs. The original payload must stay unchanged, because the publish to the read-model topic can fail, and then the failure path (I19) publishes `event.payload` to the retry or dead letter topic. Editing the payload in place would send a stale `azureWrite` field with every retried event. `JobsEvent` also only derives `Deserialize`, so there is no typed event to edit and serialize.

**Revisit when**: the failure path no longer needs the original payload after step 6.

## I23. start and preview build in release mode before they run

**Before**: `cargo start` and `cargo preview` called `run_built`, which only ran `target/release/main`. It stopped with "run `cargo build-prod` first" when the binary was missing, and it could run an old build after the code had changed.

**After**: both call `run_server(profile, true)`. It loads the env file, compiles the CSS, builds in release mode and runs the app on the port from the env file. `dev` calls `run_server("development", false)`. `release_binary` and `run_built` were deleted. `cargo build-prod` and `cargo build-preview` are unchanged stand-alone build commands.

**Detail**: the build step runs every time and finishes at once when nothing changed. By hand, after `cargo clean` the first `cargo start` built in 4m 04s and the second took 0.22s.

**Why**: the command never stops for a missing build and never runs a stale one. `build_and_run` from I10 already does build then run, so `start` and `preview` reuse it.

**Check**: `cargo verify` passes. `cargo start` was run twice by hand. `cargo preview` and `cargo build-preview` were not run by hand.

**Reverses**: I13 (the `release` parameter is needed again, because `start` and `preview` pass `true`) and I14 (`run_built` is gone, so its `build_task` argument is gone).

## I24. Stop EnvSchema from printing and copying its secrets

**Before**: `EnvSchema` in `crates/jobs-env/src/schema.rs` had `#[derive(Clone, Deserialize, Validate)]`. There was no `Debug` derive on purpose, but `Clone` was still there. The struct holds 7 secrets: the client secret, the JWT secret, the Kafka key and key secret, and three database passwords. Nothing in the repo cloned it, so the derive was unused. A later `#[derive(Debug)]` would have printed every secret.

**After**: `#[derive(Deserialize, Validate)]` only, plus a hand-written `impl fmt::Debug for EnvSchema` that shows 9 safe fields (`app_name`, `app_env`, `app_port`, the Azure server and database, the on-prem server url, db host, port and database name) and ends with `finish_non_exhaustive()`. `AppEnv` keeps its derived `Debug`, because `xtask` prints it.

**Detail**: this does not change the package count, so nothing was measured. No test was added, because building a full `EnvSchema` needs 27 variables.

**Why**: a new field stays hidden until someone adds it to the list on purpose.

**Check**: `cargo verify` passes.

**Rule**: see S11.

## I25. Remove the unused `dotenvy` dependency from the root package

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: the root `Cargo.toml` here never listed `dotenvy`. Only `xtask/Cargo.toml` lists it, and `xtask` uses it to load the env files.

**Revisit when**: the root package adds `dotenvy` and nothing in `src/` or `tests/` uses it.

## I26. Borrow the client headers and stop the secret from deriving `Clone`

**Before**: `NoAuthHeaders::new` in `src/schemas/auth.rs` called `.trim().to_string()` on the client id and the client secret. The gate (`server_gate.rs`) and the `NoAuth` extractor both built it, so one gated request made up to 4 heap copies, only to validate and compare. `NoAuth(pub NoAuthHeaders)` wrapped the struct, but the only handler that takes it (`login`) uses `_auth: NoAuth` and never reads it. `NoAuthHeaders` and `NoAuth` derived `Clone` while holding `client_secret`. Neither derived `Debug`.

**After**: `NoAuthHeaders<'a>` holds `&'a str` for both fields and `new` only trims. It derives `Validate` only. `NoAuth` is an empty marker, `pub struct NoAuth;`, and the extractor returns `Ok(Self)`. `credentials_match` takes `&NoAuthHeaders<'_>` and passes the borrowed text to `secrets_match`.

**Detail**: the `<'a>` says the two `&str`s live no longer than the request headers they point into. It is needed because the struct really borrows. The saving is reasoned, not measured: up to 4 small allocations and frees per gated request. `cargo tree` cannot show it.

**Why**: a value that is only read for a moment should be looked at, not copied. A type that holds a secret should not be copyable by accident.

**Check**: `cargo verify` passes.

**Rule**: see S1 and S11.

## I27. Sign tokens from borrowed text with one `Cow` claims struct

**Before**: `sign_token` in `src/features/v1/auth/jwt.rs` built `JwtClaims` with `username.to_string()`, `role.to_string()` and `ISSUER.to_string()`, three heap copies per login, only so the library could write them out as JSON.

**After**: `JwtClaims<'a>` holds `Cow<'a, str>` for `sub`, `role` and `iss`. `sign_token` fills them with `Cow::Borrowed`, so signing copies nothing. `verify_token` returns `JwtClaims<'static>`, which holds owned text read from the token. The `Auth` extractor gets its username with `claims.sub.into_owned()`, which moves the text out without a copy because it is already owned. The tests that build or decode claims use `Cow::Borrowed` and `JwtClaims<'static>`.

**Detail**: the saving is reasoned, not measured: three small allocations and frees per login, next to a `bcrypt` check of about 100 ms. A second borrowed struct was the alternative. It was rejected because the same five fields would live in two places.

**Why**: one struct serves both directions, and the copy happens only where owned text is really needed.

**Check**: `cargo verify` passes.

**Rule**: see S12.

## I28. Stop `ApiUser` from deriving `Clone`

**Before**: `ApiUser` in `src/db/api_users.rs` derived `Clone` while holding the password hash. Nothing in `src/` or `tests/` cloned it. It has no `Debug`. Unlike the other project, `login` here has no `password_hash.clone()`: it lends the hash with `.as_str()`, because `verify_password` takes `Option<&str>` so a missing user is checked against a dummy hash (D42).

**After**: `ApiUser` has no derives, with a comment saying why. `login` is unchanged. Moving the hash out, as the other project does, would break the dummy-hash path.

**Detail**: no saving is claimed, because no clone existed. The change only removes a derive that nothing used.

**Why**: a type that holds a secret should not be copyable by accident, and a derive nobody uses is only a risk.

**Check**: `cargo verify` passes.

**Rule**: see S11.

## I29. Pass the username to the database query as a borrowed `&str`

**Before**: `find_api_user` in `src/db/api_users.rs` and `get_password_hash` in `src/db/portal_users.rs` each ran `let username = username.to_string();` and then lent that `String` to the query.

**After**: both functions lend the `&str` they already received. The `.to_string()` line is deleted in both files, and `&[&username]` is unchanged.

**Detail**: the locked `tiberius` 0.12.3 source implements `ToSql` for `&str` as a borrowed `Cow`, so nothing is copied, and the query only reads the value while the call runs. The `.to_string()` calls on the returned columns stay, because `ApiUser` and the portal hash must own their text. The saving is reasoned, not measured: one small heap copy per login, in two functions.

**Why**: a value that is only lent for one call should be lent, not copied first.

**Check**: `cargo verify` passes.

**Rule**: see S1.

## I29.1. Pass the refresh token to the database query as a borrowed `&str`

**Before**: `upsert_refresh_token` in `src/db/google_oauth.rs` ran `let refresh_token = refresh_token.to_string();` and then lent that `String` to the procedure call.

**After**: the function lends the `&str` it already received. The `.to_string()` line is deleted and `&[&app_id, &refresh_token]` is unchanged.

**Detail**: the same `tiberius` 0.12.3 check as I29. This is jobs-only because the other project has no Google token procedure. The saving is reasoned, not measured: one small heap copy per saved token, which is a rare tool call.

**Why**: a value that is only lent for one call should be lent, not copied first.

**Check**: `cargo verify` passes.

**Rule**: see S1.

## I30. Check a log line without building a `Vec`

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: jobs has no log-line validator. No code here splits a line and reads only its first few parts.

**Revisit when**: jobs adds a validator that splits a line and reads only its first few parts.

## I30.1. Clean mail text without building a `Vec`

**Before**: `clean_text` in `src/features/v1/extract_mails/reader.rs` ended with `stripped.split_whitespace().collect::<Vec<_>>().join(" ")`. It runs for the snippet and for each header value of every mail, so it was an allocation inside a loop.

**After**: one `String` is built with `String::with_capacity(stripped.len())`, and each word is pushed with one space between the words. No `Vec` is built. The result is the same, and the existing `clean_text` tests cover it.

**Detail**: this is jobs-only, because the other project has no mail reader. The saving is reasoned, not measured: one `Vec` allocation per cleaned text. The `stripped` string stays, because the control-character pattern returns a new string.

**Why**: a join that only needs to walk the words once should not store all of them first.

**Check**: `cargo verify` passes.

**Rule**: see S2.

## I31. Lend the topic and the correlation id to the gateway envelope instead of cloning

**Before**: `GatewayPublishRequest` in `src/clients/kafka_gateway.rs` held `topic: String` and `correlation_id: String`. `publish_chunk` filled them with `.to_string()`, two copies for every published chunk. The event itself (`JobsEvent`, `JobModels`) already held `&str` and a `&[MailRecord]` slice.

**After**: `GatewayPublishRequest<'a, T>` holds `&'a str` for both fields. `publish_chunk` lends `config.topic` and `correlation_id`. `tests/gateway.rs` builds the request with `GatewayPublishRequest<'static, Value>`.

**Detail**: the request only lives until the gateway call ends, and the text it borrows lives longer, so the borrow is short and safe. The saving is reasoned, not measured: two small heap copies per chunk, and a run publishes one chunk per 100 records.

**Why**: data that already lives long enough should be lent to a short-lived message, not copied into it.

**Check**: `cargo verify` passes.

**Rule**: see S1.

## I32. Keep the success message borrowed with `Cow`

**Before**: `SuccessResponse::ok` and `SuccessResponse::accepted` in `src/schemas/response.rs` took a `&str`, and the struct stored `message: String` made with `.to_string()`. Most callers pass a fixed text, but `extract_mails` passes a text built at run time with `format!`, so `&'static str` would not compile there.

**After**: `message` is `Cow<'static, str>` and both constructors take `impl Into<Cow<'static, str>>`. A fixed text is borrowed and never copied. The `extract_mails` handler moves `outcome.message` in, so its existing copy is gone too.

**Detail**: this differs from the other project, which uses `&'static str` because all its messages are fixed. The locked `utoipa-gen` 6.0.1 treats `Cow` as a transparent wrapper, so the OpenAPI schema keeps string types. `accepted` has no caller today. The saving is reasoned, not measured: one small heap copy per success response.

**Why**: the normal path only needs borrowed text, and owned text is needed only when a caller builds its own, which is what `Cow` is for.

**Check**: `cargo verify` passes.

**Rule**: see S1 and S12.

## I33. Keep the health status and version as `&'static str`

**Before**: `get_app_health` in `src/features/v1/health/service.rs` built `status: "UP".to_string()` and `version: env!("CARGO_PKG_VERSION").to_string()`. Both texts are fixed when the program is compiled, but `AppHealthData` stored them as `String`.

**After**: `AppHealthData.status` and `AppHealthData.version` are `&'static str`, and `get_app_health` assigns the texts directly. `uptime_ms` is a number, and `timestamp_utc` changes on every call, so that `String` stays.

**Detail**: the two health pages (`healthz.rs`, `healthz_app.rs`) only print these fields, their props need `Clone` and `PartialEq`, which `&'static str` has, and no test builds `AppHealthData`. The saving is reasoned, not measured: two small heap copies per app health request.

**Why**: fixed text should stay borrowed from the program, not be copied into every reply.

**Check**: `cargo verify` passes.

**Rule**: see S1.

## I34. Borrow the error catalogue text with `Cow`

**Before**: `ApiError::from_entry` in `src/errors/api_error.rs` ran `.to_string()` on `entry.message` and `entry.error`, two copies of text that already lives for the whole program, on every error response. `ApiError::new` also copied `code.message()`. `ApiError` and `ErrorResponse` stored both texts as `String`.

**After**: `ApiError` and `ErrorResponse` hold `Cow<'static, str>` for `message` and `error`. `from_entry` and `new` use `Cow::Borrowed` for the fixed text. `new` and `with_message` take `impl Into<Cow<'static, str>>`, so a caller can still pass a text built at run time, such as `format!("Gmail API Error ({other})")` or the "Chunks already published" message, which becomes owned. `into_response` moves both fields into `ErrorResponse` without a copy.

**Detail**: the `utoipa-gen` 6.0.1 source treats `Cow` as a transparent wrapper, so the OpenAPI schema keeps string types. The saving is reasoned, not measured: two small heap copies per error response.

**Why**: the normal path only needs borrowed text, and owned text is needed only when a caller builds its own, which is what `Cow` is for.

**Check**: `cargo verify` passes.

**Rule**: see S12.

## Summary of the xtask pass

- Dependencies: 358 packages down to 73 (I7). In jobs-api-gateway-rust, `xtask` is at 75 after I7 and I15.1, and `subscriber` is at 280 after I16.
- `cargo verify` on a warm cache: about 65s down to about 1s (I4).
- Allocations removed: per-argument Strings (I1), two per output line (I2, I3), one per output line for colour stripping (I5), three at subscriber boot (I17), a full copy of every event frame (I18), a full payload copy per failed event (I19), a temporary copy of every parsed payload (I20, I21), three per token signed (I27), the username copy in two lookups and the refresh token copy in one (I29, I29.1), a Vec per cleaned mail text (I30.1), two per published chunk (I31), one message per success response (I32), two texts per app health request (I33), two texts per error response (I34).
- Processes: the extra `sh` process is gone (I8).
- Secrets: the env type no longer prints or copies its secrets (I24), and neither do the client headers (I26) or the api user (I28).
- Running the app: `cargo start` and `cargo preview` build in release mode before they run, so they never stop for a missing build and never run an old one (I23).
- Skipped on purpose: `release_binary` and `build.target-dir`, because nothing in the repo sets it.

## Applied in

- recordlog-api: I1 to I15.
- jobs-api-gateway-rust: I1 to I21, I23 and I24 (2026-11-13 and 2026-11-14), I22 skipped. I26 to I29, I31 to I34 and the jobs-only I29.1 and I30.1 (2026-11-15), I25 and I30 skipped. I28 and I31 are reduced forms, and I32 uses `Cow` instead of `&'static str`. I13 and I14 were applied first and then replaced by I23 (D62). I7 is the `jobs-env` crate, and I15.1 and I15.2 exist only there. In I16 the logger and the Azure pools are separate crates. The Docker images were not built after the `COPY crates ./crates` change.

## Sources

- [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/): C-CALLER-CONTROL, C-GENERIC.
- [The Rust Performance Book, Heap Allocations](https://nnethercote.github.io/perf-book/heap-allocations.html)
