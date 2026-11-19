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

**Update (2026-11-19)**: the copy is gone anyway, through I68.1. `with_azure_write` now lends the payload as a view that writes the range while the frame is written, so the original payload is not edited and the retry path stays correct.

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

## I35. Render the page into one buffer instead of copying it into a second `String`

**Before**: `render` and `render_with_props` in `src/pages/render.rs` called `dioxus_ssr::render(&dom)`, which builds the page body in one `String`. Then `wrap` ran `format!("<!DOCTYPE html><html lang=\"en\">{body}</html>")`, which allocates a second, larger `String` and copies the whole body into it, on every page view.

**After**: a new `render_document` starts a `String` with the doctype and the opening `html` tag, lets `dioxus_ssr::Renderer::new().render_to(&mut html, dom)` write the page into that same `String`, then pushes the closing tag. `wrap` is deleted. The page is built once and never copied.

**Detail**: the locked `dioxus-ssr` 0.7.10 is the version the other project checked, where `render` is `render_to` on an empty `String` followed by an `unwrap`. Writing into a `String` cannot fail, so a failure there is a bug and `.expect` with that reason is the right choice (S7). The saving is reasoned, not measured: one page-sized allocation and copy per page view. The page size was not measured.

**Why**: building the front and back of a document around a finished body forces a copy of the body. Writing front, body and back into one buffer in order does not.

**Check**: `cargo verify` passes.

**Rule**: see S2 and S7.

## I36. Keep fixed page texts as `&'static str` in the component props

**Before**: every page copied fixed texts into `String`s on each view. The pages ran `.to_string()` on the title, and on the About heading and description. The Home page and the health components ran `.to_string()` on the `Layout` title and on every `Row` label. Five components then ran `props.title.clone()` to pass the title on to `Layout`.

**After**: `LayoutProps.title`, the title of every page's props, the About heading and description, and `RowProps.label` are all `&'static str`. The pages and components pass the literals directly, and `Layout { title: props.title }` copies a plain pointer instead of a `String`. 11 files changed. No title or label in jobs is built at run time.

**Detail**: the saving is reasoned, not measured: roughly 5 to 10 tiny heap copies per page view. It is small next to the work of building and rendering the virtual document. `cargo tree` cannot show it.

**Why**: texts fixed in the source live for the whole program, so borrowing them costs nothing and copying them costs an allocation each time.

**Check**: `cargo verify` passes.

**Rule**: see S1.

## I37. Build the OpenAPI JSON once instead of on every request

**Before**: `spec()` in `src/openapi/mod.rs` returned `Json(ApiDoc::openapi())`. Every `GET /openapi/json` rebuilt the whole document: the derived tree, the example for every error catalogue entry from `ErrorExamples`, then the JSON text. All of it was thrown away after the response.

**After**: a `static SPEC_JSON: LazyLock<String>` builds the JSON text on the first request and keeps it. `spec()` returns that text with the `application/json` content type, so later requests do no building and no copying of the document. A failure to turn the spec into JSON is a bug in our own code, so `.expect` with a reason is used (S7).

**Detail**: this is a trade, not a pure gain. The JSON text now stays in memory for the whole run. I did not measure its size; it is probably some tens of KB at most. The `/openapi` Scalar page is unchanged: in the locked `utoipa-scalar` 0.4.0 source its page is already built once when the router is created. The speed gain is reasoned, not measured. The route is rarely used and Vercel instances are short-lived; the choice was to cache.

**Why**: a document that never changes should be built once, not on every request.

**Check**: `cargo verify` passes.

**Rule**: see S2 and S7.

## I38. Keep the icon class as `&'static str`

**Before**: `IconProps.class` in `src/components/icons.rs` was a `String` with `#[props(default = String::new())]`. All icon uses pass a literal such as `class: "text-success"`, and Dioxus turns a `&str` into a `String` for a `String` prop, so each icon made one heap copy.

**After**: `class` is `&'static str` with `#[props(default = "")]`. The literal is borrowed and nothing is copied. An icon used without a class still works.

**Detail**: the saving is reasoned, not measured: one tiny heap copy per icon, so one to three per health page view.

**Why**: fixed text should stay borrowed from the program, not be copied into every render.

**Check**: `cargo verify` passes.

**Rule**: see S1.

## I39. Keep one copy of the client header check

**Before**: the client id and secret check was written twice. `has_valid_client_headers` in `src/middleware/server_gate.rs` and the `NoAuth` extractor in `src/middleware/no_auth.rs` both read the two headers, turned them into text, built `NoAuthHeaders`, ran `validate()` and compared with the env. They differed only in what they did on failure: the gate returned `false`, the extractor returned a 401 or 400 error.

**After**: `check_client_headers(headers: &HeaderMap) -> Result<(), ApiError>` in `no_auth.rs` holds the one copy. The extractor calls it with `?`, so its 401 and 400 results are unchanged. The gate keeps its own `wants_html` rule and treats any error as `false`: `!wants_html(headers) && check_client_headers(headers).is_ok()`. `credentials_match` is now private to `no_auth.rs`, and the gate lost its imports of `Validate` and the header schema items.

**Detail**: this is a code-quality change, not a measured saving: about 20 duplicated lines removed, same behaviour. Since I34, `ApiError::from_entry` copies no text, so the gate pays nothing extra when a check fails.

**Why**: two copies of a security rule can drift apart, and then the gate and the extractor would disagree about which requests are valid.

**Check**: `cargo verify` passes.

**Rule**: see S8.

## I40. Allocate the number text once in `format_number`

**Before**: `format_number` in `src/components/health_parts.rs` started with `String::new()` and pushed one character at a time. An empty `String` holds nothing, so the first push allocates room for about 8 characters, and a longer number made it allocate again and copy, up to three allocations for a large uptime.

**After**: `String::with_capacity(digits.len() + digits.len() / 3)`. Every third digit adds one comma, so this size always fits and one allocation is enough.

**Detail**: the saving is reasoned, not measured: up to two allocations and copies, once per health page view. It is tiny.

**Why**: when the final size is known before the loop, reserving it once avoids growing and copying inside the loop.

**Check**: `cargo verify` passes.

**Rule**: see S2.

## I41. Skipped: asking tokio for fewer features in the root package

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: the other project cut the root list from `["full"]` to `["macros", "net", "rt-multi-thread", "time"]` and the package count stayed the same, because the Cargo Book (Features page) says Cargo builds a dependency with the union of every feature that any crate in the tree asks for. Another crate in the tree, such as `axum` or `hyper`, still turns on what `full` turns on. The jobs root has the same `tokio = { version = "1", features = ["full"] }` and the same stack, so the same result is expected. It was not measured here. With a short list, a future `tokio::sync` call would fail to build until its feature is added by hand.

**Revisit when**: `cargo tree -p jobs-api-gateway --prefix none | sort -u | wc -l` shows a drop with a shorter feature list.

## I42. Move the test response body into the String instead of copying it

**Before**: `body_text` in `tests/common/mod.rs` called `String::from_utf8(bytes.to_vec())`. `to_vec()` always makes a second copy of the whole response body.

**After**: `String::from_utf8(Vec::from(bytes))`. In the locked `bytes` 1.12.1, `Vec::from(Bytes)` reuses the buffer when nothing else holds it, and copies only when the buffer is shared. So it is never worse than before.

**Detail**: this is test code, so it is about avoiding a copy, not speed. Not measured, and I did not check whether axum hands over an unshared buffer in these tests. A reasoned saving only. What every test checks is unchanged.

**Why**: `to_vec()` copies to get an owned buffer. The body is already owned and used once, so it can be moved (S9).

**Check**: `cargo verify` passes.

**Rule**: see S9.

## I43. Keep the answer, not a copy of the header

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: the test `login_page_returns_200_with_form` in `tests/login.rs` already calls `.to_str().unwrap().contains("text/html")` on the borrowed header inside the `assert!`. No test in jobs copies a header with `.to_string()` only to end a borrow.

**Revisit when**: a test copies a header only to end a borrow.

## I44. Use a fixed array for the authorization test headers

**Before**: `with_authorization` in `tests/auth_extractor.rs` called `auth_headers().to_vec()` and then `push` to add the authorization header. That put the two client headers on the heap in a `Vec`, then grew it to three.

**After**: `let [client_id, client_secret] = auth_headers();` and one array of three headers on the stack, `[client_id, client_secret, ("authorization", authorization)]`. The function returns `[(&str, &str); 3]`, and `call(&...)` takes it as a slice.

**Detail**: test code, so this is clarity plus one heap allocation, not speed. Reasoned, not measured. The request that is sent is the same. `post_login` in `tests/auth.rs` and `post_form` in `tests/login.rs` stay as they are, because they add a caller-supplied slice of unknown length, so an array cannot hold it.

**Why**: a `Vec` is for a list that can grow. When the length is known at compile time, an array says so and needs no heap (S1).

**Check**: `cargo verify` passes.

**Rule**: see S1.

## I45. Use a fixed array for the CORS test headers

**Before**: `get_with_origin` in `tests/cors.rs` built `vec![("origin", origin)]` and then called `extend(auth_headers())`. That put one header on the heap and grew it to three.

**After**: `let [client_id, client_secret] = auth_headers();` and `[("origin", origin), client_id, client_secret]`, one array on the stack.

**Detail**: the same pattern as I44. Test code, so this is clarity plus one heap allocation, not speed. Reasoned, not measured. The request that is sent is the same.

**Why**: when the length is known at compile time, an array says so and needs no heap (S1).

**Check**: `cargo verify` passes.

**Rule**: see S1.

## I46. Use a fixed array for the gate test headers

**Before**: `html_request_with_client_headers_is_redirected` in `tests/gate.rs` built `vec![("accept", "text/html")]` and then called `extend(auth_headers())`. That put one header on the heap and grew it to three.

**After**: `let [client_id, client_secret] = auth_headers();` and `[("accept", "text/html"), client_id, client_secret]`, one array on the stack.

**Detail**: the same pattern as I44 and I45. Test code, so this is clarity plus one heap allocation, not speed. Reasoned, not measured. The request that is sent is the same.

**Why**: when the length is known at compile time, an array says so and needs no heap (S1).

**Check**: `cargo verify` passes.

**Rule**: see S1.

## I47. One request-sending helper for the test requests

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: `tests/common/mod.rs` already has one helper that does the header loop, the router and the send, `send_with_body`, and `send` only calls it with an empty body. Nothing is repeated. `send_with_body` still copies its body with `to_string()`, because `Body` must own its bytes and the argument is a borrowed `&str`.

**Revisit when**: a second helper repeats the header loop.

## I48. Write the Bearer header line once in the extractor tests

**Before**: seven tests in `tests/auth_extractor.rs` repeated `call(&with_authorization(&format!("Bearer {token}"))).await`.

**After**: one helper `call_with_token(token: &str)` holds that line. The seven tests call `call_with_token(&token)`. The two tests that pass a literal (`"Bearer "` and `"Bearer not-a-token"`) are unchanged.

**Detail**: this is about duplication and clarity only. The `format!` allocation stays, because the header value must be built from the token. Not measured. No test changed what it checks.

**Why**: the header format is written in one place, so a change to it (another scheme, another prefix) is one edit (S8).

**Check**: `cargo verify` passes.

**Rule**: see S8.

## I49. Use the shared test client id constant instead of plain text

**Before**: `tests/gate.rs` and `tests/auth_extractor.rs` wrote the client id as the plain text `"test-client"`, while `tests/common/mod.rs` already holds the same value as `TEST_CLIENT_ID`.

**After**: both tests import `TEST_CLIENT_ID` and use it. The `"wrong"` secret stays as plain text, because it is meant to be wrong.

**Detail**: this is about duplication and clarity only. Not measured. No test changed what it checks. `tests/gateway.rs` also has `"test-client"`, but that is the Kafka gateway's own client id, a different thing with the same value, so it stays.

**Why**: the id the tests configure and the id they send now come from one place. If the constant changes, the tests cannot silently stop matching it (S8).

**Check**: `cargo verify` passes.

**Rule**: see S8.

## I50. Choose the TLS provider in the subscriber package

**Before**: after I16 the subscriber container started and then crashed in a loop (`Restarting (101)`). The log said rustls 0.23.46 "Could not automatically determine the process-level CryptoProvider". `cargo verify` passed, because `cargo test` builds the whole workspace and unifies the features of every package. `Dockerfile.subscriber` runs `cargo build --release --package subscriber`, and in that build nothing enabled a provider for rustls 0.23. `tokio-tungstenite` with `rustls-tls-webpki-roots` does not enable one. The `ring` provider had come from `reqwest` (`rustls-tls`) through the API crate, which I16 removed. The `tiberius` TLS uses rustls 0.21, a different version, so it does not help.

**After**: `subscriber/Cargo.toml` has one more line, `rustls = { version = "0.23", default-features = false, features = ["ring", "std", "tls12", "logging"] }`. No Rust code changed: with exactly one provider feature on, rustls picks it by itself. `Cargo.lock` got the new dependency edge, and `ring` was already in the lock file.

**Result**: the image was rebuilt (169s) and the container stayed up. The log shows `WS connected`, `control ready` and the three `control subscribed` lines (2026-11-15).

**Detail**: `ring` was chosen over `aws-lc-rs` (D68). The first build of `Dockerfile.subscriber` after I16 is what found this, so it was an open item until now.

**Why**: a feature that a binary needs must be named by that binary's own package, not borrowed from a package it no longer depends on.

**Check**: `cargo verify` passes. `cargo docker-build` and `cargo docker-up` were run by hand and the log was read.

**Rule**: see S13.

## I51. One logging crate for the API and the subscriber

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: jobs already has it as I15.2. `crates/jobs-logging` holds `init()` and `iso_now_ist()` with one line format, and both `main` functions call `logging::init()` first. The only `println!` and `eprintln!` left are in `jobs-env`, which runs before the logger starts, and in the tools (`gen-token`, `extract-mails`), which print for a person on purpose.

**Revisit when**: a new package that runs for a long time prints with `println!` instead of the logger.

## I51.1. Test the timestamp in the logging crate

**Before**: `crates/jobs-logging` had no test (`cargo test` ran 0 tests for it). The other project's logging crate tests the shape of `iso_now_ist()`.

**After**: `crates/jobs-logging/src/lib.rs` has the same unit test: the text is 29 characters long, ends with `+05:30`, and has `T` and `.` at the fixed places.

**Detail**: this is jobs-only. Test only, no behavior change. The test reads the clock, but it checks only the shape, so it cannot fail by the time of day.

**Why**: the one timestamp function is used by the API, the subscriber and the tools, so a change of its format should fail a test.

**Check**: `cargo verify` passes.

**Rule**: see S8.

## I52. Move the subscriber into crates/

**Before**: `subscriber/` sat in the repo root, the root `Cargo.toml` listed it by that path, and both Dockerfiles copied it with their own `COPY subscriber ./subscriber` line.

**After**: it lives in `crates/subscriber`. The package name is still `subscriber`, so `--package subscriber`, the `cargo` aliases and `xtask` did not change, and `Cargo.lock` needs no change. Its path dependencies are `../jobs-env`, `../jobs-azure` and `../jobs-logging`. The two `COPY subscriber` lines are gone, because `COPY crates ./crates` already covers it. `xtask/` stays at the root. The layout lines in `README.md` and `docs/SPEC.md` name the new folder.

**Detail**: this is layout only. It changes no memory, no speed and no package count. `xtask` was not moved: the cargo-xtask README shows `xtask` in the workspace root, and `compose_file()` finds `docker/docker-compose.yml` from `CARGO_MANIFEST_DIR` with fixed `..` steps, so a move would silently break every `cargo docker-*` command. Older decisions and plan entries keep the old `subscriber/` path, because they record what was true when they were written.

**Why**: shared and runnable crates sit together, and the Dockerfiles need one `COPY` line less.

**Check**: `cargo verify` passes. The subscriber image is built and the container is started by hand after the move.

**Rule**: none.

## I53. Publish the log lines in chunks of 100

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: jobs has had it from the start. `publisher.rs` has `CHUNK_SIZE = 100` and `publish_chunks`, which publishes one event per chunk, oldest first, and stops at the first failed chunk. A failure after some chunks were published ends with "Chunks already published". `PublishConfig` and `GatewayTarget` are passed in, `post_to_gateway_at` takes the target, and the reply lists several correlation ids (D10, D12).

**Revisit when**: the chunk size or the reply shape changes in the other project.

## I54. Apply I35 in the code, and fix a duplicate comment and a typo

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: the other project wrote I35 in the doc but never changed the code. In jobs, `src/pages/render.rs` already has `render_document`, which writes the page into one buffer (I35). The duplicate comment and the typo of the other project are not in the jobs files.

**Revisit when**: never, it is already true here.

## I55. Tune the release profile for speed and a small binary

**Before**: `Cargo.toml` had no `[profile.release]`. The Cargo Book lists the release defaults as `lto = false`, 16 codegen units and `strip = "none"`.

**After**: `[profile.release]` sets `codegen-units = 1`, `lto = "fat"` and `strip = "symbols"`. `panic` stays `"unwind"` on purpose: `CatchPanicLayer` turns a handler panic into a 500, and the Rust Performance Book says `panic = "abort"` is only for programs that do not need to unwind.

**Detail**: the Rust Performance Book names `codegen-units = 1`, `lto = "fat"` and `strip = "symbols"` among the options for speed and binary size. Release builds get slower, so `cargo start`, `cargo preview`, the Vercel build and both Docker builds take longer. `cargo dev` uses the dev profile and is not affected. The gain was not measured, because no toolchain is installed here, so compare binary size and `cargo build --release` time before and after.

**Why**: these three settings cost build time and nothing else, and every request runs the resulting code.

**Check**: `cargo verify` passes.

**Rule**: none, this is a build setting.

## I56. Let browsers reuse the static files for one hour

**Before**: `/global.css`, `/logo.png` and `/favicon.ico` were sent with no `Cache-Control`, so every page view could download them again.

**After**: `STATIC_CACHE_CONTROL` in `src/app.rs` is `public, max-age=3600`, and all three handlers send it. `tests/gate.rs` checks the header on all three.

**Detail**: MDN and the Lighthouse guidance only recommend `immutable` with a one year `max-age` for URLs whose name changes when the content changes. These urls have no content hash, so a long cache would keep an old stylesheet after a deploy. One hour is the compromise.

**Why**: a file that is already in the browser cache costs no request at all.

**Check**: `cargo verify` passes.

**Rule**: none.

## I57. Let browsers reuse the CORS preflight answer for one hour

**Before**: `cors_layer` in `src/middleware/cors.rs` sent no `Access-Control-Max-Age`, so browsers fall back to a short default and ask with an OPTIONS request again and again.

**After**: `.max_age(PREFLIGHT_MAX_AGE)` with one hour. `tests/cors.rs` checks the header value `3600`.

**Detail**: the `tower-http` source shows `max_age` takes anything that converts into `MaxAge`, and `Duration` does.

**Why**: every skipped preflight is one request fewer before the real call.

**Check**: `cargo verify` passes.

**Rule**: none.

## I58. Compare the client id and secret in constant time

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: jobs has had it since D35 and D39. `secrets_match` in `src/security.rs` uses `subtle::ConstantTimeEq`, and `subtle` is already a direct dependency.

**Revisit when**: never, it is already true here.

## I59. Render the fixed pages once

**Before**: `GET /` (and `/home`), `GET /about` and `GET /login` built a `VirtualDom` and rendered it on every request, although the output never changes.

**After**: each page module has a `static ...: LazyLock<String>` that renders the page on first use. The handler returns `Html(&'static str)`, so no render and no copy happens per request. `GET /login` still answers a logged in browser with the 302 redirect before it reaches the cached page.

**Detail**: the `dioxus-ssr` docs say a `Renderer` keeps its template cache, but `render_document` makes a new `Renderer` per page, so nothing is reused. The health pages are not cached because their uptime and timestamp change. The cost is three small strings that stay in memory.

**Why**: work whose result never changes should be done once.

**Check**: `cargo verify` passes.

**Rule**: see S16.

## I60. Serve the Scalar page from one cached `String`

**Before**: `Scalar::with_url` in `utoipa-scalar` 0.4 builds the html when the router is made (at start-up), and its axum route clones that whole text, spec included, for every request.

**After**: `SCALAR_HTML` in `src/openapi/mod.rs` is a `LazyLock<String>` built with `Scalar::new(...).title(...).to_html()` on the first request, and `scalar()` returns `Html(&'static str)`. The `Servable` import is gone. This also moves the one-time build from start-up to the first request, so the process starts a little sooner.

**Detail**: the `axum` feature of `utoipa-scalar` is no longer used by the code, but it was left in `Cargo.toml` so `Cargo.lock` does not change.

**Why**: one copy of the page held for the whole program is cheaper than one new copy per request.

**Check**: `cargo verify` passes.

**Rule**: see S16.

## I61. Print the health numbers into the page without temporary `String`s

**Before**: `format_number` built a `String` of digits and a second `String` for the result, and `format_latency` allocated a `String` for the dash. Dioxus then copied them into the page.

**After**: both functions return `impl Display`. `Grouped` keeps up to 20 digits in a stack array and writes them with commas straight into the page buffer, and `Latency` writes the number or the dash. The call sites did not change. `tests/format.rs` checks 0, 999, 1,000, 12,345, 1,234,567 and `u64::MAX`.

**Detail**: before this change, I checked the new digit loop against the old function on 200,021 numbers with a small std-only program, and every result was the same.

**Why**: a value that only exists to be printed once does not need a heap copy.

**Check**: `cargo verify` passes.

**Rule**: see S2.

## I62. One password check for both logins, and it logs the cause

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: jobs has one `verify_password` in `src/security.rs`, used by the login page and by the token login. It runs bcrypt on a blocking thread and checks a dummy hash when the user does not exist (D42).

**Revisit when**: a second password check is added.

## I63. Build the JWT header, keys and rules once

**Before**: every `verify_token` call ran `Validation::new`, `set_issuer` and `DecodingKey::from_secret`, and every `sign_token` call ran `Header::new` and `EncodingKey::from_secret`.

**After**: `src/features/v1/auth/jwt.rs` has `HEADER`, `ENCODING_KEY`, `DECODING_KEY` and `VALIDATION` as `LazyLock` statics.

**Detail**: the `jsonwebtoken` source shows `Validation::new` allocates a `Vec` and a `HashSet` with a `String`, `set_issuer` allocates another set and `String`, and both `from_secret` functions copy the secret. That is about seven allocations on each authenticated request. Not measured. The secret is still read from the env once, so changing it needs a restart, as before.

**Why**: the keys and rules are the same for every request.

**Check**: `cargo verify` passes.

**Rule**: see S16.

## I64. Declare shared dependencies once in the workspace

**Before**: `axum`, `chrono`, `reqwest`, `serde`, `serde_json`, `tiberius`, `tokio`, `tracing`, `uuid`, `validator` and the three `jobs-*` paths were written out in two to four manifests each.

**After**: the root `Cargo.toml` has `[workspace.dependencies]` for them and every crate uses `{ workspace = true }`. Where a crate needs more features than the shared entry, it adds them next to `workspace = true`: `tokio` with `rt` in `jobs-tools` and `full` in the root package and the subscriber, and `axum` with `ws` in the subscriber tests.

**Detail**: `[package]` and `version` were not moved to `[workspace.package]`, because `semantic-release-cargo` edits the version of `Cargo.toml`. The resolved packages are the same, so `Cargo.lock` does not change for this. All seven manifests were parsed and every `workspace = true` name was checked against the workspace table.

**Why**: one place to change a version or a feature, so crates cannot drift apart.

**Check**: `cargo verify` passes.

**Rule**: see S17.

## I65. Build the socket frames with a borrowing struct instead of a `Map` and `json!`

**Before**: `Transport::publish_with_timeout` in `crates/subscriber/src/transport.rs` built every publish frame as a `serde_json::Map`. It inserted the keys with `.into()`, and `json!(request.topic)`, `json!(request_id)`, `json!(key)` and `json!(request.headers)` each clone their argument, because `json!` serializes a reference. It then moved the whole record payload into the map and turned it into text with `Value::Object(frame).to_string()`. `send_processed` did the same with `json!` for the acknowledge frame. Every event makes three or four publishes and one acknowledge.

**After**: `PublishFrame` and `ProcessedFrame` are private `#[derive(Serialize)]` structs whose fields are borrowed from the request. `serde_json::to_string(&frame)` writes straight into the output text. No map is built, no field is cloned, and the payload is borrowed instead of moved. `key` and `headers` are `Option` with `skip_serializing_if`, so they are left out when missing, as before. The existing frame tests in `transport.rs` and `tests/gateway_ws.rs` still read the same field names.

**Detail**: the saving is reasoned, not measured: one `Map`, five key `String`s and up to four field clones per publish. The key order in the text changes, which JSON readers do not care about. The `Value` import stays because `PublishRequest.value` is still a `Value`. The `json!` import moved into the test module, the only place that still uses it there.

**Why**: a struct that borrows its fields lets serde write the text once, where a `Value` tree forces a copy of every field before it is written.

**Check**: `cargo verify` passes.

**Rule**: see S10.

## I65.1. Keep the `Cow` in `clean_text` so clean text is not copied

**Only in jobs-api-gateway-rust.**

**Before**: `clean_text` in `src/features/v1/extract_mails/reader.rs` ended its first step with `pattern.replace_all(input, "").into_owned()`. `replace_all` returns a `Cow` that borrows the input when nothing matched, and `into_owned()` turned that borrow into a new `String` every time. Every mail reads four texts (snippet, From, Subject, Date), and almost none of them hold a control character.

**After**: the `Cow` is kept, so a text with nothing to remove is not copied in this step. The fallback branch without the regex builds an owned `String`, and a `Cow::Owned` wraps it. The second step still builds the one cleaned `String` (I30.1). A test checks that plain text, including accented letters, comes back unchanged.

**Detail**: it saves one `String` per cleaned text, up to four per mail and 400 per list page of 100 mails. Reasoned, not measured.

**Why**: the standard library hands out a `Cow` so the caller can skip a copy, and `into_owned()` throws that away.

**Check**: `cargo verify` passes.

**Rule**: see S12.

## I66. Borrow the event texts from the payload in the subscriber

**Before**: `JobsEvent`, `JobModels`, `JobRecord` and `StatusEvent` in `crates/subscriber/src/event.rs` and `status.rs` owned their texts. Parsing an event of 100 mails copied five texts per record (500 `String`s), plus the ids and procedure names, and the originals in the payload stayed alive next to the copies. The payload is already kept for the retry path (I22), so the copies were pure extra.

**After**: the fields are `&'a str` and the structs carry the lifetime `'a`. serde borrows `&'a str` fields from a `&'a Value` without copying, because `Value` already holds the unescaped text. `parse` takes `&'a Value`, and the handlers, `execute_write_model` and `execute_read_model` take `&[JobRecord<'_>]`. `StatusEvent.details` stays an owned `Value`, because `&Value` cannot be deserialized. A test compares the address of a record id in the event with the address in the payload.

**Detail**: an event now lives no longer than its payload. In the handlers the payload belongs to the gateway event, which outlives the parsing, so no code needed a longer life. `JobsEvent` and the three other structs keep `Clone`, which copies only the references. The error text of a wrong type is still the generic one, so no mail text reaches a log (rule 4). The saving is reasoned, not measured. The other project got the same change on 2026-11-19, so this entry was I65.2 until then.

**Why**: a value that is read once and dropped does not need its own copy of data that is already in memory.

**Check**: `cargo verify` passes.

**Rule**: see S10 and S18.

## I67. Build the Docker images from a cache, locked, and run them as a normal user

**Before**: both Dockerfiles ran `cargo build --release` with no cache between builds, so every image build downloaded and compiled all dependencies again, even for a one line change. The build did not use `--locked`, so a stale `Cargo.lock` could be changed silently, and the container ran as root.

**After**: the build step uses BuildKit cache mounts for `/usr/local/cargo/registry` and `/app/target`, runs `cargo build --release --locked`, and copies the binary out in the same `RUN`, because a cache mount is not part of the image. The final stage creates the system user `app` (uid 10001, no home, no login shell) and runs the binary as that user. `docs/BUILD.md` section 6 names BuildKit.

**Detail**: BuildKit is the default builder since Docker 23.0. Neither process writes files, so the unprivileged user needs no writable folder (checked in `src` and `crates`). The first build after this change is as slow as before, and later builds are faster. The size of the gain was not measured. The `Dockerfile` of the API was not built, as with I50. `Dockerfile.subscriber` was built and started by hand afterwards (see Check). The other project got the same change on 2026-11-19, so this entry was I65.3 until then.

**Why**: a build that reuses its work is faster to repeat, `--locked` makes the image match the lock file, and a process that does not need root should not have it.

**Check**: `cargo verify` passes. The subscriber image was built with `cargo docker-build` and started with `cargo docker-up` by hand. The API `Dockerfile` was not built.

**Rule**: none.

## I68. Write any value straight into the publish frame, and send status events as a struct

**Before**: `PublishRequest` in `crates/subscriber/src/transport.rs` owned its `topic` and `key` as `String`, its `headers` as a `HashMap<String, String>` and its `value` as a `serde_json::Value`. `publish_status` built each status event as a `Map` with one `json!` per field (each clones its argument) and `to_string()` on the topic and the key. The retry and dead letter paths built a `HashMap` of up to six headers with `to_string()` on every key.

**After**: `PublishRequest<'a, T: ?Sized>` borrows everything: `topic: &'a str`, `key: Option<&'a str>`, `value: &'a T` and `headers: &'a [(&'a str, &'a str)]`. `Transport::publish` is generic over `T: Serialize + ?Sized`, and the headers are written as a JSON object by `Serializer::collect_map` from the pairs. The status event is a private `StatusValue<'a, D>` struct and `details` is `Option<&D>`, so a handler can pass a `json!` it already has or a struct. `try_publish_failed_status` builds its details from a small `FailedDetails<'a>` struct. Frame tests check a typed value, a borrowed header list and the same field names as before.

**Detail**: this goes one step further than I65, which only made the frame borrow its fields. The saving is reasoned, not measured: per publish one topic `String`, one key `String`, up to six header keys and values, and the `Map` of a status event with its field clones. The key order of the status event changes, which JSON readers do not care about, and `sequence` is still sent as `null`. The old test `publish_leaves_out_empty_key_and_headers` is now `publish_frame_leaves_out_a_missing_key_and_empty_headers`, and there are three more frame tests and one for a poisoned lock.

**Why**: serde writes a borrowed struct once into the output text, where a `Map` has to be built and then written.

**Check**: `cargo verify` passes.

**Rule**: see S10.

## I68.1. Lend the payload to the next stage instead of copying it

**Only in jobs-api-gateway-rust.**

**Before**: `with_azure_write` in `crates/subscriber/src/event.rs` cloned the whole payload `Value` to set `azureWrite` on it, and the write handler moved that copy into the publish request. A clone copies every key and every text, so a chunk of 100 mails costs at least 1,000 `String`s (five keys and five texts per mail). I22 explains why the payload cannot be edited in place: the failure path publishes `event.payload` again, and a stale `azureWrite` would travel with every retry.

**After**: `with_azure_write` returns a `WithAzureWrite<'_>`, a view that borrows the fields of the payload and implements `Serialize`. It writes every field as it came, leaves out an old `azureWrite`, and writes the new range last when there is one. The payload is not touched, so the I22 problem cannot happen, and a field this subscriber does not know is still passed on, which a typed event would drop. The handler publishes the view with `value: &next_event`. Five tests: the range is added, a stale range is removed, a new range replaces an old one, an unknown field is kept, and a payload that is not an object is rejected.

**Detail**: `azureWrite` is now written after the other fields instead of at its sorted place. The saving is reasoned, not measured. The recordlog project edits its typed event in place instead (I68), because that event is a separate value, so editing it leaves the payload alone.

**Why**: a value that is only written once can be written from a borrow, so no copy has to exist.

**Check**: `cargo verify` passes.

**Rule**: see S10.

## I69. Borrow the failure context and lend the event to the failure path

**Before**: `FailureContext` in `crates/subscriber/src/failure.rs` owned its two topics, the correlation id, the failure reason, the offset and the payload as `String`s and a `Value` (I19 had moved the payload in). `StageFailure` in `handlers/mod.rs` owned the whole event, and each handler built it with clones of the stage topic and the dead letter topic from `env()`, and the failure path read `env()` again for the status topic. `raw_correlation_id` returned a `String`, and the success path made another with `to_string()`. The failure reason was cut with `chars().take(500).collect::<String>()` and the dead letter headers were a `HashMap` of `String`s.

**After**: `FailureContext<'a>` holds only borrows (`&'a str`, `&'a Value`, `&'a Transport`), and `StageFailure<'a>` lends the event, the reason and the three topics, and carries the status topic. The handlers keep their `process` function with `Result<(), String>`, and the correlation id is lent from the payload (`Option<&'a str>`) and replaced by the validated one. The log lines are the same as before, with the retry and dead letter lines still written before the publish. Five tests in `handlers/mod.rs` check the order status, retry or dead letter and ACK, that a failed publish sends no ACK, that a missing id does nothing, and that the raw correlation id is read only when it is text. `tests/publish_flow.rs` still checks the retry and dead letter headers.

**Detail**: jobs already had one failure path for both handlers (`handle_stage_failure`), so only the owned data is new here. Reasoned, not measured: the topic, id, reason and offset `String`s of every failed event and the six header keys.

**Why**: a context that is only read does not need to own its data, and a failed event is still needed whole when the publish fails.

**Check**: `cargo verify` passes.

**Rule**: see S10.

## I70. Name the stage and status with `as_str`, not with a serde round trip

**Before**: `as_text` in `handlers/status.rs` turned a `PipelineStage` or `PipelineStatus` into its database name with `serde_json::to_value`, then matched `Value::String`, and returned a `Result<String, String>` that every caller had to handle, for a value that is one of a fixed list.

**After**: `PipelineStage::as_str` and `PipelineStatus::as_str` are `const fn` matches in `status.rs`, returning `&'static str`. A test checks every variant against the name serde writes, so the two cannot drift apart. `apply_status` takes the names as `&str`, as before. The old test `stage_and_status_become_database_text` is replaced by `text_names_match_the_serialized_names`.

**Detail**: the error case is gone, because a match over an enum cannot fail. Reasoned, not measured: two `String`s and two `Value`s per status event.

**Why**: a fixed list of names is a `match`, and the compiler then checks that every variant has a name.

**Check**: `cargo verify` passes.

**Rule**: see S1.

## I71. Cut a text with a borrowed slice, not with `chars().take(n).collect()`

**Before**: the failure reason (500 characters) and the failed status error (500 characters) were cut with `text.chars().take(500).collect::<String>()`, which builds a new `String` even when the text is short.

**After**: `truncate_chars(text, max) -> &str` in the new `crates/subscriber/src/text.rs` returns a slice of the same text. It uses `char_indices().nth(max)` to find the byte position of the cut, so it never splits a character and it returns the whole text when it is short enough. The dead letter header and the FAILED status borrow the slice. Four unit tests cover short text, exact length, long text and multi-byte letters, and the existing publish-flow test still cuts 600 `é` to 500 characters in the header.

**Detail**: two call sites. `clean_text` (I65.1) is a different job, it removes characters and keeps its `Cow`. Reasoned, not measured: one `String` per cut.

**Why**: a cut of a text is a view of the same memory, so it needs no copy.

**Check**: `cargo verify` passes.

**Rule**: see S1.

## I72. Pass the topics to the handlers instead of reading the env for every event

**Before**: `report` in `handlers/mod.rs` read `&env().jobs_status_topic` for every status publish, and the write and read handlers read two more topic names from `env()` for every failed event and cloned them (I69).

**After**: `main.rs` already built `Topics::from_env()` once for the routing, and now passes `&topics` to `handle_write_model_event` and `handle_read_model_event`. `report` takes `&Topics`, and `StageFailure` takes the topic names as borrows from it. The status handler needs no topic. No handler module reads `env()` any more.

**Detail**: the rest of I72 was already true in jobs, and the other project took it from here: `GatewayConfig::from_env()`, `Backoff`, `Topics::route`, and gateway log lines that name only the frame type (rule 4). The handlers can now run in a test without any env variable.

**Why**: values read once at the start are plain arguments, and the code that uses them can be tested without global state.

**Check**: `cargo verify` passes.

**Rule**: see S14.

## I73. Test the subscriber against a fake gateway

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: jobs already has it. `crates/subscriber/src/lib.rs` exposes the modules, and `tests/gateway_ws.rs` starts a fake gateway on a local port (with `axum`'s `ws` feature in the dev-dependencies, where the other project uses `tokio-tungstenite` on the server side to keep `Cargo.lock` unchanged) and `tests/publish_flow.rs` uses a stub gateway. The subscriber tests went from 71 to 88 in this pass, all passing, because of the new frame, text, status, view and failure-path tests.

**Revisit when**: never, it is already true here.

## I74. Run one bcrypt check for an unknown user too

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: `verify_password` in `src/security.rs` already checks a dummy hash when the user does not exist (D42, I62), and both logins answer `INVALID_CREDENTIALS` for an unknown user and a wrong password. The other project still answers `USER_NOT_FOUND` for an unknown user, which is a contract question and is left open there.

**Revisit when**: the dummy hash is changed. It must stay a valid bcrypt hash of the same cost as real ones.

## I75. Leave Debug and Clone off the two login types

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: neither `LoginRequest` nor `LoginForm` derives `Debug` or `Clone` (checked in `src/features/v1/auth/model.rs` and `src/schemas/auth.rs`).

**Revisit when**: a new type holds a password.

## I76. Convert numbers without `as` where a value can be out of range

**Before**: `health/service.rs` used `elapsed().as_millis() as u64` for the uptime and the database latency. `as` wraps silently, so a duration beyond `u64` milliseconds would turn into a small number. `sign_token` already used `unsigned_abs`, and `health_parts.rs` had one digit cast without a reason.

**After**: `millis(Duration) -> u64` caps at `u64::MAX` with `u64::try_from(..).unwrap_or(u64::MAX)`, and both call sites use it, with two tests (whole milliseconds, and `Duration::MAX` is capped). The digit cast in `health_parts.rs` (`rest % 10` as `u8`) stays, with a comment that it is always below 10.

**Why**: a conversion that can lose data should say what happens when it does.

**Check**: `cargo verify` passes.

**Rule**: see S20.

## I77. Log the panic text from the payload, without copying it

**Before**: `handle_panic` in `errors/panic.rs` turned the panic payload into an owned `String` (`to_string()` and `clone()`) before logging it.

**After**: it borrows the text: `downcast_ref::<&str>().copied()`, then `downcast_ref::<String>().map(String::as_str)`, then a fixed fallback. The text is logged and never sent to the client, as before.

**Detail**: a panic is rare, so this saves almost nothing at run time. It is a shorter function, not a faster one.

**Why**: a text that is only read for a log line is lent, not copied.

**Check**: `cargo verify` passes.

**Rule**: see S1.

## I78. Report a bad env variable by name, never by value, and test the schema

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: `crates/jobs-env/src/env.rs` already has `from_pairs` and `describe_envy_error`, and `tests/env.rs` checks that neither a secret nor an unparsable value is echoed. The other project took the design from here.

**Revisit when**: a variable is added with a new kind of rule.

## I79. Test the two helpers of the server gate

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: `src/middleware/server_gate.rs` already has the four unit tests for `has_open_extension` and `has_auth_cookie`.

**Revisit when**: never, it is already true here.

## I80. Return nothing from `post_to_gateway_at`

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: `tests/gateway.rs` (`accepted_reply_is_parsed`) reads the fields of the parsed reply, so the return value is used, and the change saves nothing at run time. The reply is still checked for `success` and status code 202.

**Revisit when**: that test no longer needs the reply fields.

## I81. Give the Azure pool numbers a name

**Before**: `crates/jobs-azure/src/lib.rs` had `max_size(5)`, `Duration::from_secs(120)` and `Duration::from_secs(90)` in the pool builder, and the reason for 90 seconds (an Azure SQL serverless database waking up) was not written next to it.

**After**: `MAX_CONNECTIONS`, `IDLE_TIMEOUT` and `CONNECTION_TIMEOUT` are constants with a comment each. The values are the same.

**Why**: a number with a meaning should have a name where it is used.

**Check**: `cargo verify` passes.

**Rule**: none.

## I82. Pass the Azure id range to the read-model procedure

**Skipped in jobs-api-gateway-rust.**

**Why it does not apply**: `execute_read_model` in `crates/subscriber/src/postgres.rs` already passes the range: `CALL {procedure}($1::text::uuid, $2::text::jsonb, $3::int, $4::int, NULL, NULL, NULL)`, with the four values bound in the same order (listed in `docs/SPEC.md`). The other project had bound the range without using it, and fixed that.

**Revisit when**: the jobs procedure signature changes.

## Summary of the xtask pass

- Dependencies: 358 packages down to 73 (I7). In jobs-api-gateway-rust, `xtask` is at 75 after I7 and I15.1, and `subscriber` is at 280 after I16.
- `cargo verify` on a warm cache: about 65s down to about 1s (I4).
- Allocations removed: per-argument Strings (I1), two per output line (I2, I3), one per output line for colour stripping (I5), three at subscriber boot (I17), a full copy of every event frame (I18), a full payload copy per failed event (I19), a temporary copy of every parsed payload (I20, I21), three per token signed (I27), the username copy in two lookups and the refresh token copy in one (I29, I29.1), a Vec per cleaned mail text (I30.1), two per published chunk (I31), one message per success response (I32), two texts per app health request (I33), two texts per error response (I34), one page-sized copy per page view (I35), the fixed page texts in the component props (I36), the icon class (I38), the regrowing buffer in `format_number` (I40), a second copy of every test response body (I42, tests only, reasoned and not measured), a heap Vec for three fixed headers in the authorization, CORS and gate tests (I44, I45, I46, tests only, not measured), the OpenAPI document rebuilt on every request (I37, a trade of memory for speed), a page rendered per view for the home, about and login pages (I59), the Scalar page cloned per request (I60), about seven allocations per signed or verified token (I63), the temporary digit and dash Strings in the health pages (I61), a Map and up to four field clones per socket frame (I65), a copy of every clean mail text (I65.1), and 500 text copies per event of 100 mails (I66).
- Processes: the extra `sh` process is gone (I8).
- Secrets: the env type no longer prints or copies its secrets (I24), and neither do the client headers (I26) or the api user (I28).
- Duplicate code: the client id and secret check lives in one function used by both the extractor and the gate (I39). In the tests, the Bearer header line is written once in the extractor tests (I48), and the test client id comes from one constant (I49).
- Running the app: `cargo start` and `cargo preview` build in release mode before they run, so they never stop for a missing build and never run an old one (I23). The subscriber image names its own TLS provider (`ring`), so it no longer crashes in a loop at start (I50). The subscriber lives in `crates/` next to the other crates (I52). The fixed pages, the Scalar page and the JWT keys are built once instead of on every request (I59, I60, I63). Browsers keep the static files and the CORS preflight answer for an hour (I56, I57). The release profile uses one codegen unit, fat LTO and stripped symbols (I55). Both Docker builds reuse their dependency cache, build with `--locked` and run as a normal user (I67).
- Skipped on purpose: `release_binary` and `build.target-dir`, because nothing in the repo sets it. Also skipped: trimming the tokio features of the root package (I41), because the feature union rule means it is expected to save nothing here, as in the other project. Also skipped: a second logging crate (I51) and chunked publishing (I53), because jobs already has both. Also skipped: moving `xtask` into `crates/`, because a move silently breaks the docker commands (I52). Also skipped from the 2026-11-17 pass: I54, I58 and I62, because jobs already has them. Also considered and skipped, because nothing here can measure the gain or the change needs a `Cargo.lock` edit: HTTP/2 in `reqwest`, a faster allocator such as `mimalloc`, `MALLOC_ARENA_MAX`, a current-thread tokio runtime, a limit on tasks per event, a workspace `[lints]` table (the `unsafe` env setup in `tests/common/mod.rs` blocks `unsafe_code = "forbid"`), borrowing the Gmail reply JSON, and `Arc<str>` for the gateway token.

## Summary of the 2026-11-19 pass

- This pass was written without compiling (no network, no registry), with every changed file formatted by `rustfmt --edition 2024` and read line by line. After that `cargo verify` passes, and `cargo build-preview`, `cargo dev`, `cargo preview`, `cargo build-prod`, `cargo start` and the subscriber Docker image were run by hand. `Cargo.lock` does not change, because no dependency was added or removed.
- Allocations removed, all reasoned and none measured: the topic, key, header and `Map` copies of every publish (I68), the whole payload copy for the read-model publish, at least 1,000 `String`s for a chunk of 100 mails (I68.1), the owned failure context and its topic, id and offset copies (I69), two `String`s and two `Value`s per status event for the stage and status names (I70), one `String` per cut text (I71), the topic clones from `env()` per event (I72) and the owned panic text (I77).
- Tests: the subscriber crate went from 71 to 88 tests (73 unit tests, 9 in `publish_flow.rs` and 6 in `gateway_ws.rs`), all passing. The new ones cover the frames, `truncate_chars`, the stage and status names, the status event struct, the payload view and the failure path of the handlers.
- Applied from the other project: I66 to I72, I76, I77 and I81. Jobs-only: I68.1. Already here: I73, I74, I75, I78, I79 and I82. Skipped: I80, because a test reads the reply fields.
- Renumbered: I65.2 is now I66, I65.3 is now I67 and S17.1 is now S18, because the other project got the same changes. Older decisions keep the old numbers, because they record what was true then.
- Skipped on purpose: rate limiting for the login (I74), and moving the `reqwest` client `expect` out of its `LazyLock`, because a bug at start-up is a panic by S7.

## Applied in

- recordlog-api: I1 to I15.
- jobs-api-gateway-rust: I1 to I21, I23 and I24 (2026-11-13 and 2026-11-14), I22 skipped. I26 to I29, I31 to I34 and the jobs-only I29.1 and I30.1 (2026-11-15), I25 and I30 skipped. I28 and I31 are reduced forms, and I32 uses `Cow` instead of `&'static str`. I35 to I40, I42, I44 to I46, I48 and I49 (2026-11-15), I41, I43 and I47 skipped. I44 is applied to `with_authorization` only. I13 and I14 were applied first and then replaced by I23 (D62). I7 is the `jobs-env` crate, and I15.1 and I15.2 exist only there. In I16 the logger and the Azure pools are separate crates. I50 was written first as the jobs-only I16.1 and renumbered to match the other project. I50 and I52 (2026-11-16), I51 and I53 skipped, and the jobs-only I51.1. In I50 the subscriber image (`Dockerfile.subscriber`) was built and run by hand (2026-11-15). The API image (`Dockerfile`) was not built after the `COPY crates ./crates` change. I54 to I65 (2026-11-17): I55 to I57, I59 to I61, I63 to I65 applied, I54, I58 and I62 skipped. I65.1 exists only in jobs, and I65.2 and I65.3 were renumbered to I66 and I67 on 2026-11-19, when the other project got the same changes. Nothing of this pass was compiled where it was written, so `cargo verify` is the first check. I66 to I82 (2026-11-19): I66 to I72, I76, I77 and I81 applied, with the jobs-only I68.1, I73 to I75, I78, I79 and I82 skipped because jobs already has them, and I80 skipped. Nothing of the 2026-11-19 pass was compiled either. Both Docker images must be built by hand after I67.

## Sources

- [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/): C-CALLER-CONTROL, C-GENERIC.
- [The Rust Performance Book, Heap Allocations](https://nnethercote.github.io/perf-book/heap-allocations.html)
- [The Rust Performance Book, Build Configuration](https://nnethercote.github.io/perf-book/build-configuration.html) and [Cargo Book, Profiles](https://doc.rust-lang.org/cargo/reference/profiles.html): I55.
- [MDN, Cache-Control](https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Cache-Control): I56. `immutable` is for urls that change with their content.
- [Cargo Book, Workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html): I64. `[workspace.dependencies]`.
- [serde, Deserializer lifetimes](https://serde.rs/lifetimes.html): I66. `&'a str` fields borrow from the input, and `#[serde(borrow)]` asks for the same on other types.
- [Docker, Optimize cache usage in builds](https://docs.docker.com/build/cache/optimize/): I67. Cache mounts for package managers.
- [Rust std, `TryFrom`](https://doc.rust-lang.org/std/convert/trait.TryFrom.html): I76. A conversion that can fail returns a `Result`.
