# Rust Coding Standards

Living document. A new rule is added each time we find a bad practice during review. Each rule has: the rule, why, bad example, good example, and where it was found.

This file is the same in every Rust project of ours (recordlog-api, jobs-api-gateway-rust). Rules that belong to one project only live in that project's own file, for example `PROJECT-CONVENTIONS.md` in jobs-api-gateway-rust.

## How to read a rule

- **Rule**: one sentence.
- **Why**: the reasoning, so it can be applied to new cases.
- **Found in**: file and line where we met it.

## S1. Borrow first, own only when you must

**Rule**: Take `&str`, `&[T]` or a generic `AsRef`/`IntoIterator` in function signatures. Use `String` or `Vec` only when the function must keep the data after the caller's value is gone.

**Why**: Every `String` or `Vec<String>` is a heap allocation. If the data is only read once (for example passed to `Command::args`), the allocation is pure waste. Ownership should follow a real need, not silence the compiler.

**Bad**

```rust
fn package_args(command: &str, package: &str, release: bool) -> Vec<String> {
    let mut args = vec![command.to_string(), "--package".to_string(), package.to_string()];
    if release { args.push("--release".to_string()); }
    args
}
```

**Good**

```rust
fn package_args<'a>(command: &'a str, package: &'a str, release: bool) -> impl Iterator<Item = &'a str> {
    [command, "--package", package].into_iter().chain(release.then_some("--release"))
}
```

**Found in**: `xtask/src/main.rs` (`package_args`, `run_step`, `run_verify`).

## S2. Never allocate inside a loop if one buffer can be reused

**Rule**: Create a `Vec` or `String` once before the loop, call `.clear()` at the start of each round, and let the read or write functions fill it. `clear()` empties the contents but keeps the memory.

**Why**: An allocation inside a loop is paid on every round. A reused buffer is paid once, so later rounds cost nothing and memory stays flat.

**Bad**

```rust
for line in reader.split(b'\n') {
    let line = String::from_utf8_lossy(&line?).into_owned();
}
```

**Good**

```rust
let mut raw = Vec::new();
loop {
    raw.clear();
    if reader.read_until(b'\n', &mut raw)? == 0 { break; }
    let line = String::from_utf8_lossy(&raw);
}
```

**Found in**: `xtask/src/quiet.rs` (output reading loop). Applied and checked with `cargo check -p xtask`.

## S3. A tool that spawns cargo must clean the environment it inherited

**Rule**: When a program started by `cargo run` (such as an xtask) spawns another `cargo` command, remove the variables that `cargo run` set for it: `CARGO_PKG_*`, `CARGO_MANIFEST_*`, `CARGO_CRATE_NAME`, `CARGO_BIN_NAME`, `CARGO_PRIMARY_PACKAGE`.

**Why**: Build scripts such as the one in `ring` track these variables. If a nested cargo sees different values than a direct cargo, the two keep invalidating each other's cache and every dependency rebuilds.

**How to check**: `CARGO_LOG=cargo::core::compiler::fingerprint=info cargo verify 2>&1 | grep EnvVarChanged`. It names the variable and shows the old and new values.

**Good**

```rust
for (key, _) in std::env::vars_os() {
    if key.as_encoded_bytes().starts_with(b"CARGO_PKG_") {
        sh.env_remove(&key);
    }
}
```

**Found in**: `xtask/src/quiet.rs`. Warm `cargo verify` went from about 65s to about 1s.

## S4. When you build a new Command from another, copy every setting you need

**Rule**: `Command::get_program()` and `get_args()` return only the program and arguments. Environment changes, working directory and other settings on the old `Command` are not carried over to a new one.

**Why**: `cmd.env_remove(...)` in `run_step` was silently ignored because `quiet::run` created a fresh `Command::new("sh")`. Code that looked correct did nothing.

**Good**: apply the setting on the `Command` that is actually spawned, or pass the original `Command` through without rebuilding it.

**Found in**: `xtask/src/main.rs` (`run_step`) and `xtask/src/quiet.rs` (`run`).

## S5. Tooling crates must not depend on the application crate

**Rule**: A helper crate such as `xtask` depends only on what it really uses. If it needs something that lives in the application crate (for example the env schema), move that thing into a small shared library crate and make both crates depend on it.

**Why**: A dependency on the application crate brings in its whole dependency tree. Every build of the tool compiles all of it, and the tool rebuilds whenever any application file changes. A small shared crate keeps one source of truth without that cost.

**How to check**: `cargo tree -p <crate> --prefix none | sort -u | wc -l` counts the unique packages a crate pulls in.

**Bad**

```toml
# xtask/Cargo.toml: 358 packages
[dependencies]
recordlog-api = { path = ".." }
```

**Good**

```toml
# xtask/Cargo.toml: 73 packages
[dependencies]
recordlog-env = { path = "../crates/recordlog-env" }
```

**Related**: an `impl` block must be in the crate that defines the type, so shared logic such as `load()` moves into the shared crate together with the type. In `lib.rs`, keep only the module list and re-exports, and put the code in named files.

**Found in**: `xtask/Cargo.toml`. New crate: `crates/recordlog-env`.

## S6. Use the standard library to merge or capture output, not a shell

**Rule**: To read a child process's stdout and stderr as one stream, create `std::io::pipe()`, give one clone of the writer to `.stdout(...)` and the other to `.stderr(...)`, and read from the reader. Do not spawn `sh -c '... 2>&1'` for this. After `spawn()`, `drop` the `Command` so its copy of the writer is closed.

**Why**: A shell adds a process, depends on `sh` being present, and brings quoting rules. The pipe needs none of that and keeps using the original `Command` with all its settings (S4). If the writer is not dropped, the reader never sees the end of the output and the program hangs.

**Bad**

```rust
let mut sh = Command::new("sh");
sh.args(["-c", "exec \"$0\" \"$@\" 2>&1"])
    .arg(command.get_program())
    .args(command.get_args());
```

**Good**

```rust
let (reader, writer) = io::pipe()?;
command.stdout(writer.try_clone()?).stderr(writer);
let mut child = command.spawn()?;
drop(command);
```

**Needs**: Rust 1.87 or newer.

**Found in**: `xtask/src/quiet.rs` (`run`).

## S7. Panic for bugs, print and exit for mistakes the user can make

**Rule**: Use `panic!`, `.expect(...)` and `.unwrap()` for situations that mean the program itself is wrong. When the cause is outside the program (a missing tool, a missing file, a bad argument), print one clear line with the reason and exit with code 1, or return an error.

**Why**: A panic prints a crash report with a source location and exits with code 101, which tells the user the tool is broken. A clear message tells them what to fix. Printing the underlying error (`{error}`) keeps the real reason visible.

**Bad**

```rust
let status = Command::new("docker").status().expect("Failed to execute docker");
```

**Good**

```rust
let status = command.status().unwrap_or_else(|error| {
    eprintln!("Failed to execute docker: {error}");
    exit(1);
});
```

**Found in**: `xtask/src/main.rs` (`status_or_exit`, `load_env`).

## S7.1. Tasks that need application code live in a tools crate, not in xtask

**Rule**: `xtask` only starts other commands (cargo, docker, tailwind) and reads the env through the small env crate. A task that needs application code (database, HTTP clients, services) goes in its own workspace crate, such as `crates/<project>-tools`, and `xtask` runs it with `cargo run --package <project>-tools -- <task>`.

**Why**: S5 keeps `xtask` light, but one task that imports the server brings the whole server tree back into every `xtask` build. A separate crate compiles only when that task runs, and it shares the build cache of the workspace.

**How to check**: `cargo tree -p xtask --prefix none | sort -u | wc -l` stays small.

**Bad**

```toml
# xtask/Cargo.toml: the whole server tree again
[dependencies]
jobs-api-gateway = { path = ".." }
```

**Good**

```toml
# xtask/Cargo.toml: 75 packages
[dependencies]
jobs-env = { path = "../crates/jobs-env" }
dotenvy = "0.15"
```

**Related**: `xtask` loads the env file, and the tool inherits the process env, so the tool never reads a file itself.

**Found in**: jobs-api-gateway-rust, `xtask/src/main.rs` (`run_tool`) and `crates/jobs-tools`.

## S8. Put shared code in the smallest crate that owns it, and never keep two copies

**Rule**: When two crates need the same code, move it into a small library crate named for what it holds, and make both depend on it. If a piece brings heavy dependencies (a database driver), give it its own crate, so a crate that needs only the light part does not pay for the heavy one. Delete the old copy in the same change.

**Why**: Cargo compiles every dependency of every crate you depend on, even if you call one function of it. A global written twice (a `LazyLock` static) is two separate values: two loads, two validations, two pools. One copy in one crate gives one global. The crates of a workspace share one `Cargo.lock` and one `target` directory, so a small shared crate is compiled once for all of them.

**How to check**: `cargo tree -p <crate> --prefix none | sort -u | wc -l` before and after the change.

**Bad**

```toml
# subscriber/Cargo.toml: 405 packages
[dependencies]
recordlog-api = { path = ".." }
```

**Good**

```toml
# subscriber/Cargo.toml: 237 packages
[dependencies]
recordlog-env = { path = "../crates/recordlog-env" }
recordlog-azure = { path = "../crates/recordlog-azure" }
```

**Related**: Delete a file only after every user of it has switched, otherwise the build breaks in between. A one-line `pub use` in the old place (`src/config/env.rs`) keeps old import paths working, so the files that use it need no edit.

**Found in**: `subscriber/Cargo.toml`. `env()` and `init()` moved into `crates/recordlog-env`. New crate: `crates/recordlog-azure`.

## S9. If a function must keep or change the data, take it by value and move it

**Rule**: When a function keeps or edits its input, take the input by value and move the parts out of it. Do not take a reference and then call `clone()`, `cloned()` or `to_string()` to get an owned copy. The caller either hands over data it no longer needs, which is a move with no copy, or clones once on purpose.

**Why**: A reference plus a clone means two full copies exist for a while, and the cost grows with the size of the data. Taking ownership puts the question at the call site: does anyone still need the original? A move copies only the small handle (pointer, length, capacity), not the data behind it. S1 is the other side of the same idea: borrow when you only read, own when you keep or edit.

**Bad**

```rust
fn parse_event(message: &Value) {
    let mut payload = message.as_object().cloned().unwrap_or_default();
}
```

**Good**

```rust
fn parse_event(message: Value) {
    let mut payload = match message {
        Value::Object(fields) => fields,
        _ => Map::new(),
    };
}
```

**Related**: A move must come after the last use of anything that borrows from the moved value. Here the log line that reads `correlation_id` had to move above the line that moves `message`. `Map::remove` returns the removed value, so taking a field out moves it as well.

**Found in**: `subscriber/src/gateway.rs` (`parse_event`).

## S10. Before cloning to call an owning function, look for its borrowed form

**Rule**: When a function takes its argument by value and you only hold a reference, do not clone to bridge the gap before checking whether the library offers a borrowed form. Many do: `&Value` is a serde `Deserializer`, so `T::deserialize(&value)` replaces `serde_json::from_value(value.clone())`.

**Why**: A clone made only to satisfy a signature copies data that nothing needs. A borrowed form reads the data where it is. The compiler cannot warn about this clone, because it is valid code, so it has to be found by reading.

**Bad**

```rust
let event: Self = serde_json::from_value(payload.clone())?;
```

**Good**

```rust
let event = Self::deserialize(payload)?;
```

**Related**: S9 covers the other case, where the function needs ownership and the caller no longer needs the value.

**Found in**: `subscriber/src/event.rs` (`JobsEvent::parse`).

## S11. A type that holds secrets must not derive Debug or Clone

**Rule**: Do not derive `Debug` on a type that holds a password, a key or a token. Write `Debug` by hand and list only the fields that are safe to show, an allowlist, then end with `finish_non_exhaustive()`. Leave out `Clone` unless a copy is really needed.

**Why**: `Debug` is what `{:?}`, `dbg!` and a failed `unwrap` print, so a derived `Debug` puts every secret into the logs the first time someone prints the value. Every `Clone` leaves one more copy of the secrets in memory. The Rust API Guidelines (C-DEBUG) say all public types implement `Debug` and that exceptions are rare. A hand-written `Debug` keeps the guideline and still hides the secrets. With an allowlist, a field added later stays hidden until someone adds it on purpose.

**Bad**

```rust
#[derive(Clone, Debug, Deserialize)]
pub struct EnvSchema {
    pub jwt_secret: String,
}
```

**Good**

```rust
#[derive(Deserialize)]
pub struct EnvSchema {
    pub app_port: u16,
    pub jwt_secret: String,
}

impl fmt::Debug for EnvSchema {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnvSchema")
            .field("app_port", &self.app_port)
            .finish_non_exhaustive()
    }
}
```

**Found in**: `crates/jobs-env/src/schema.rs` (`EnvSchema`).

## S12. When a value is borrowed on one path and owned on another, use `Cow`

**Rule**: if a struct is filled from borrowed text when it is written out and from owned text when it is read in, give its text fields the type `Cow<'a, str>`. `Cow` means "either borrowed or owned". The write path uses `Cow::Borrowed`, so it copies nothing. The read path holds owned text. Call `into_owned` only where a `String` is needed. The same goes for a constructor that takes fixed text most of the time and built text sometimes: take `impl Into<Cow<'static, str>>`.

**Why**: the std docs describe `Cow` as holding borrowed data and cloning it only when ownership or mutation is needed. `into_owned` on a `Cow::Owned` moves the data out without a clone, and `From<&str>` for `Cow` does not allocate. One struct with `Cow` replaces either a copy on every write or a second, borrowed twin of the struct that must be kept in step.

**Bad**

```rust
pub struct JwtClaims { pub sub: String, pub role: String }

let claims = JwtClaims { sub: username.to_string(), role: role.to_string() };
```

**Good**

```rust
pub struct JwtClaims<'a> { pub sub: Cow<'a, str>, pub role: Cow<'a, str> }

let claims = JwtClaims { sub: Cow::Borrowed(username), role: Cow::Borrowed(role) };
```

**Found in**: `JwtClaims` in `src/features/v1/auth/model.rs`, and `ApiError` and `SuccessResponse`.

## S13. A package built on its own must name the features it needs itself

**Rule**: if a binary needs a feature of a dependency to run, list that feature in that package's own `Cargo.toml`. Do not rely on another package in the workspace to turn it on. A feature is a switch inside a crate that turns optional code on.

**Why**: Cargo builds a dependency once, with the union of the features that every package asks for (Cargo Book, Features). `cargo test` builds the whole workspace, so a feature that one package asks for quietly helps all the others. A build of one package alone, such as `cargo build --release --package subscriber` in Docker, gets no such help. `cargo tree -e features -i <crate>` shows which package turns on which feature.

**Bad**

```toml
tokio-tungstenite = { version = "0.28", default-features = false, features = ["connect", "rustls-tls-webpki-roots"] }
```

**Good**

```toml
tokio-tungstenite = { version = "0.28", default-features = false, features = ["connect", "rustls-tls-webpki-roots"] }
rustls = { version = "0.23", default-features = false, features = ["ring", "std", "tls12", "logging"] }
```

**Found in**: `crates/subscriber/Cargo.toml`, the `rustls` line that picks the `ring` provider (see I50).

## S14. Read global state at the edge, pass values into functions as arguments

**Rule**: read the env and other global state in one place at the edge of the program (for example in `extract_mails`), and pass the values into the functions below it as arguments. A function that takes its inputs as arguments can be tested with values the test chooses, such as the address of a fake server.

**Why**: there is no official source for this rule, I did not find one that I opened. It comes from the chunking work in the other project: the function that publishes the chunks used to read the env itself, so no test could reach a successful publish. With `PublishConfig` and `GatewayTarget` passed in, a test points it at a fake gateway on a local port and checks chunk sizes, order and partial failure.

**Bad**

```rust
async fn publish(logs: &[String]) -> Result<(), ApiError> {
    let env = env();
    // the url, the secrets and the topic all come from the env, a test cannot change them
    send(&env.onprem_server_url, &env.record_log_write_topic, logs).await
}
```

**Good**

```rust
async fn publish(logs: &[String], config: &PublishConfig<'_>, gateway: &GatewayTarget<'_>) -> Result<(), ApiError> {
    send(gateway.base_url, config.topic, logs).await
}
```

**Found in**: `publish_chunks` in `src/features/v1/extract_mails/publisher.rs` and `post_to_gateway_at` in `src/clients/kafka_gateway.rs`.

**Not yet following it**: `sign_token` and `verify_token` in `src/features/v1/auth/jwt.rs` read `env().jwt_secret`, `src/clients/gmail.rs` reads `env().google_appid`, and the `post_to_gateway` wrapper in `kafka_gateway.rs` reads the env through `gateway_target_from_env()`. **Revisit when**: a test needs a different secret or app id than the env gives.

## S15. Compare secrets with a constant-time function, never with `==`

**Rule**: compare a secret, token or key with `subtle::ConstantTimeEq`, not with `==` or `!=`. When two secrets are checked together, join the results with `&`, so the second check is not skipped when the first fails.

**Why**: `==` on strings or bytes stops at the first byte that differs, so a wrong first byte is answered a little faster than a wrong last byte. An attacker who measures that can learn a secret one byte at a time. The `subtle` crate exists for this, and several Rust crates that check tokens and signatures use `ConstantTimeEq`.

**Bad**

```rust
if given_secret != env.client_secret {
    return Err(rejected());
}
```

**Good**

```rust
use subtle::ConstantTimeEq;

let secret_ok = given_secret.as_bytes().ct_eq(env.client_secret.as_bytes());
let id_ok = given_id.as_bytes().ct_eq(env.client_id.as_bytes());
// One & compares both, a && would skip the secret when the id is wrong
if !bool::from(id_ok & secret_ok) {
    return Err(rejected());
}
```

**Found in**: `secrets_match` in `src/security.rs`, used by `check_client_headers` in `src/middleware/no_auth.rs` (D35, D39). Jobs followed it already, so no code changed for this rule.

## S16. Build fixed output once in a `LazyLock` and lend it as `&'static`

**Rule**: output that is the same for every request (a page, a JSON document, a set of keys) is built once in a `static LazyLock` and lent to the response. Do not use this for output that changes, such as the health pages.

**Why**: a page, a JSON document or a set of keys that is the same for every request should be built on the first request and reused. A handler that returns `Html(&'static str)` does no work and no copy per request.

**Bad**

```rust
async fn about() -> Html<String> {
    render_with_props(About, props())
}
```

**Good**

```rust
static ABOUT_HTML: LazyLock<String> = LazyLock::new(|| render_with_props(About, props()).0);

async fn about() -> Html<&'static str> {
    Html(ABOUT_HTML.as_str())
}
```

**Found in**: `src/pages/home.rs`, `about.rs`, `login.rs`, `src/openapi/mod.rs` and the keys in `src/features/v1/auth/jwt.rs` (I59, I60, I63).

## S17. Declare a dependency used by more than one crate once, in `[workspace.dependencies]`

**Rule**: a dependency that two or more manifests use is written once in the root `[workspace.dependencies]`, and every crate says `{ workspace = true }`. Keep `version` out of `[workspace.package]` while a release tool edits the version in `Cargo.toml`.

**Why**: the Cargo Book lets a workspace declare a dependency once. Crates then write `workspace = true`, so versions and features cannot drift apart.

**Bad**

```toml
# in two manifests
chrono = { version = "0.4", default-features = false, features = ["clock"] }
```

**Good**

```toml
# root Cargo.toml
[workspace.dependencies]
chrono = { version = "0.4", default-features = false, features = ["clock"] }

# every crate
chrono = { workspace = true }
```

**Found in**: the root `Cargo.toml` and the manifests under `crates/` and `xtask/` (I64).

## S18. Read a value that is used once with borrowed fields, not with owned ones

**Rule**: when a struct is read from input that stays alive while the struct is used, give its text fields the type `&'a str`. serde borrows them from the input, and a `&'a Value` input works too. Keep an owned field only where the data has no borrowed form, such as an owned `Value`.

**Why**: serde's lifetimes guide says a `&'a str` field borrows from the input when the format can lend it, and `serde_json::Value` always can, because it already holds the unescaped text. An owned `String` field copies text that is already in memory. The cost is the lifetime parameter: the value cannot outlive its input, and a test must keep the input in a variable.

**Bad**

```rust
#[derive(Deserialize)]
struct JobRecord {
    id: String,
    snippet: String,
}
```

**Good**

```rust
#[derive(Deserialize)]
struct JobRecord<'a> {
    id: &'a str,
    snippet: &'a str,
}

// A nested struct that carries the lifetime asks serde to borrow it too
#[derive(Deserialize)]
struct JobsEvent<'a> {
    #[serde(borrow)]
    records: Vec<JobRecord<'a>>,
}
```

**Found in**: `JobsEvent`, `JobModels` and `JobRecord` in `crates/subscriber/src/event.rs` and `StatusEvent` in `crates/subscriber/src/status.rs` (I66).

## S19. A login does the same work for a missing user as for a wrong password

**Rule**: when a login looks the user up and then checks a slow hash, run the hash check for a missing user too, against a fixed dummy hash, and return false for it. Give the dummy hash the same cost as the real ones.

**Why**: bcrypt is slow on purpose. A login that returns before the check for an unknown user answers much faster than one for a known user, so the response time tells an attacker which user names exist, even when both answers have the same text. The dummy hash must be a valid hash with the same cost, or the check fails fast with an error.

**Bad**

```rust
let Some(hash) = find_hash(&name).await? else {
    return Err(unauthorized());
};

let is_valid = verify_password(password, &hash).await?;
```

**Good**

```rust
// None is checked against a dummy hash inside, and never matches
let hash = find_hash(&name).await?;

let is_valid = verify_password(password, hash.as_deref()).await?;
```

**Found in**: `verify_password` in `src/security.rs`, called by the token login in `src/features/v1/auth/service.rs` and by the login page in `src/pages/login.rs` (D42, I62, I74).

## S20. Convert numbers with a method that says what happens out of range

**Rule**: do not use `as` for a conversion that can lose data (a wider to a narrower type, signed to unsigned, a float to an integer). Use `try_from`, `unsigned_abs` or a small helper, and decide in the code what happens when the value does not fit. `as` is fine when the range is proven, with a comment that says why.

**Why**: `as` never fails. A negative number becomes a huge one and a large one is cut, with no error and no warning. `u64::try_from(x).unwrap_or(u64::MAX)` says in the code what the cap is.

**Bad**

```rust
let uptime_ms = started.elapsed().as_millis() as u64;
```

**Good**

```rust
// Whole milliseconds of a duration, capped at u64::MAX instead of wrapping around
fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}
```

**Found in**: `sign_token` in `src/features/v1/auth/jwt.rs` (`unsigned_abs`) and `millis` in `src/features/v1/health/service.rs` (I76). The digit cast in `src/components/health_parts.rs` stays, with its reason in a comment.

## S21. Test network code against a fake peer inside the test

**Rule**: code that talks to a socket gets a test that starts the other side itself, on `127.0.0.1:0` (the system picks a free port), and checks what it received and how the code reacts to every answer, including an error and a closed connection. Wait for a condition with a loop and a time limit, never with one long sleep. Use a library the project already depends on for the fake, so `Cargo.lock` does not change.

**Why**: the logic that decides what is retried, acknowledged or dropped sits next to the socket, and a mock of the socket hides the bugs that matter (ordering, reconnects, a missing answer). A fake on a local port runs in milliseconds and needs no real service.

**Bad**

```rust
// Only the helper that builds the url is tested, `run` is never called
#[test]
fn builds_url() { /* ... */ }
```

**Good**

```rust
let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
let address = listener.local_addr().unwrap();

// The fake gateway accepts the connection, records the frames and answers each publish
// The test then points the config at `address`
```

**Found in**: `crates/subscriber/tests/gateway_ws.rs` (an `axum` websocket server), `crates/subscriber/tests/publish_flow.rs` and the fake gateways in `tests/gateway.rs`, `tests/extract_publish.rs` and `tests/extract_read.rs` (I73).

## S22. A start-up error names the variable, never its value

**Rule**: when the env fails to load, print the name of the variable and what is wrong (missing, invalid, not one of the allowed words). Never print the value that was read. Build the schema from name and value pairs, so a test can pass a fake env instead of changing the real one.

**Why**: the start-up error is the one message that is always read, in logs, in CI output and in screenshots. A parse error that quotes the value prints a secret that was put in the wrong variable.

**Bad**

```rust
envy::from_env::<EnvSchema>().map_err(|error| error.to_string())
```

**Good**

```rust
envy::from_iter::<_, EnvSchema>(pairs)
    .map_err(|error| describe_envy_error(&error.to_string()))
```

**Found in**: `EnvSchema::from_pairs` and `describe_envy_error` in `crates/jobs-env/src/env.rs`, with tests in `tests/env.rs` (I78).

## Sources

- [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/): S1 follows C-CALLER-CONTROL and C-GENERIC.
- [The Rust Performance Book, Heap Allocations](https://nnethercote.github.io/perf-book/heap-allocations.html): heap allocations are moderately expensive; profile before removing clones.
- [`subtle` crate](https://docs.rs/subtle): S15. Constant-time equality for secrets.
- [Cargo Book, Workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html): S17. `[workspace.dependencies]` and `workspace = true`.
- [serde, Deserializer lifetimes](https://serde.rs/lifetimes.html): S18. Borrowing data in a derived impl.
- [Rust std, `TryFrom`](https://doc.rust-lang.org/std/convert/trait.TryFrom.html): S20. A conversion that can fail returns a `Result`.
