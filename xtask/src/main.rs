mod quiet;

use std::env;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::{Command, ExitStatus, exit};

use jobs_env::EnvSchema as Env;
use quiet::Show;

fn main() {
    let task = env::args().nth(1).unwrap_or_else(|| {
        eprintln!(
            "Usage: cargo <css|dev|start|preview|build-prod|build-preview|dev-subscriber|start-subscriber|build-subscriber|gen-token|extract-mails|verify|docker-*>"
        );
        exit(1);
    });

    match task.as_str() {
        "css" => run_css(),
        "dev" => run_server("development"),
        "start" => run_built("production", "build-prod"),
        "preview" => run_built("preview", "build-preview"),
        "build" => run_build("production"),
        "build-preview" => run_build("preview"),
        "dev-subscriber" => run_subscriber("development", false),
        "start-subscriber" => run_subscriber("production", true),
        "build-subscriber" => run_build_subscriber(),
        "gen-token" => run_tool("production", "gen-token"),
        "extract-mails" => run_tool("development", "extract-mails"),
        "verify" => run_verify(),
        "docker" => run_docker(env::args().nth(2)),
        _ => {
            eprintln!("Unknown task: {task}");
            exit(1);
        }
    }
}

// Exits with the exit code of a finished command, or 1 when a signal ended it
fn exit_with(status: ExitStatus) -> ! {
    exit(status.code().unwrap_or(1))
}

// Runs a command and returns its exit status, or exits with a clear message when it cannot start
fn status_or_exit(command: &mut Command, failure: &str) -> ExitStatus {
    command.status().unwrap_or_else(|error| {
        eprintln!("{failure}: {error}");
        exit(1);
    })
}

// Builds the package quietly, then runs it and exits with its exit code
// The program arguments, when there are any, go after -- so cargo does not read them
fn build_and_run(package: &str, release: bool, port: Option<u16>, program_args: &[String]) -> ! {
    run_step(package_args("build", package, release), Show::All);

    let mut cmd = Command::new("cargo");
    cmd.args(package_args("run", package, release));
    cmd.arg("--quiet");

    if !program_args.is_empty() {
        cmd.arg("--").args(program_args);
    }

    quiet::clean_cargo_env(&mut cmd);

    if let Some(port) = port {
        cmd.env("VERCEL_DEV_PORT", port.to_string());
    }

    let status = status_or_exit(&mut cmd, "Failed to run cargo");

    exit_with(status)
}

// Loads the env file for the profile, then validates it against the schema
fn load_env(profile: &str) -> Env {
    let env_file = format!(".env.{profile}");

    dotenvy::from_filename(&env_file).unwrap_or_else(|error| {
        eprintln!("Failed to load environment file {env_file}: {error}");
        exit(1);
    });

    Env::load().unwrap_or_else(|error| {
        eprintln!("[env] Validation failed for {env_file}: {error}");
        exit(1);
    })
}

// Compiles src/tailwind.css into public/global.css with the standalone Tailwind CLI
fn run_css() {
    let status = status_or_exit(
        Command::new("tailwindcss").args(["-i", "./src/tailwind.css", "-o", "./public/global.css"]),
        "Failed to execute tailwindcss, is it installed and on PATH?",
    );

    if !status.success() {
        exit_with(status);
    }
}

// Cargo arguments for one package, with the release flag added only when asked
fn package_args<'a>(
    command: &'a str,
    package: &'a str,
    release: bool,
) -> impl Iterator<Item = &'a str> {
    [command, "--package", package]
        .into_iter()
        .chain(release.then_some("--release"))
}

// Runs one cargo command quietly, exits with code 1 when it fails
fn run_step<I, S>(args: I, show: Show)
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut cmd = Command::new("cargo");
    cmd.args(args);

    match quiet::run(cmd, show) {
        Ok(true) => {}
        Ok(false) => exit(1),
        Err(error) => {
            eprintln!("Failed to run cargo: {error}");
            exit(1);
        }
    }
}

// Compiles Tailwind CSS, then builds and runs the development server on the port from the env file
fn run_server(profile: &str) {
    let env = load_env(profile);

    run_css();

    println!(
        "-> Loaded .env.{profile} (Port: {}, Mode: {})",
        env.app_port,
        env.app_env.as_str()
    );

    build_and_run("jobs-api-gateway", false, Some(env.app_port), &[])
}

// Path of the release binary that the build tasks produce
fn release_binary() -> PathBuf {
    let target =
        env::var_os("CARGO_TARGET_DIR").map_or_else(|| PathBuf::from("target"), PathBuf::from);

    target
        .join("release")
        .join(format!("main{}", env::consts::EXE_SUFFIX))
}

// Runs the release binary that a build task made, it never builds anything
fn run_built(profile: &str, build_task: &str) -> ! {
    let env = load_env(profile);
    let binary = release_binary();

    if !binary.is_file() {
        eprintln!(
            "No release build found at {}, run `cargo {build_task}` first",
            binary.display()
        );
        exit(1);
    }

    println!(
        "-> Loaded .env.{profile} (Port: {}, Mode: {})",
        env.app_port,
        env.app_env.as_str()
    );

    let status = status_or_exit(
        Command::new(&binary).env("VERCEL_DEV_PORT", env.app_port.to_string()),
        "Failed to run the release binary",
    );

    exit_with(status)
}

// Validates the env file for the profile, compiles Tailwind CSS, then builds in release mode
fn run_build(profile: &str) {
    load_env(profile);

    run_css();

    println!("-> Validated .env.{profile}");

    run_step(package_args("build", "jobs-api-gateway", true), Show::All);
}

// Loads and validates the env file for the profile, then runs the subscriber
fn run_subscriber(profile: &str, release: bool) {
    load_env(profile);

    println!(
        "-> Loaded .env.{profile} (Subscriber, Mode: {})",
        if release { "production" } else { "development" }
    );

    build_and_run("subscriber", release, None, &[])
}

// Validates the production env, then builds the subscriber binary in release mode
fn run_build_subscriber() {
    load_env("production");

    println!("-> Validated .env.production");

    run_step(package_args("build", "subscriber", true), Show::All);

    println!("-> Binary: target/release/subscriber");
}

// Loads and validates the env file for the profile, then runs one task of the jobs-tools crate
// The env file is read here and the tool inherits it, so the tool never reads a file
fn run_tool(profile: &str, tool: &str) {
    load_env(profile);

    // The task name comes first, then everything typed after the xtask name
    let mut program_args = vec![tool.to_string()];

    program_args.extend(env::args().skip(2));

    build_and_run("jobs-tools", false, None, &program_args)
}

// Runs the verify sequence of docs/BUILD.md section 3: fmt, check, clippy and test of the whole workspace
fn run_verify() {
    let steps: [(&str, &[&str], Show); 4] = [
        ("cargo fmt", &["fmt"], Show::All),
        (
            "cargo check",
            &["check", "--workspace", "--all-targets"],
            Show::All,
        ),
        (
            "cargo clippy",
            &[
                "clippy",
                "--workspace",
                "--all-targets",
                "--locked",
                "--",
                "-D",
                "warnings",
            ],
            Show::All,
        ),
        ("cargo test", &["test", "--workspace"], Show::TestSummary),
    ];

    for (label, args, show) in steps {
        println!("-> {label}");

        run_step(args, show);
    }

    println!("-> verify passed");
}

// Path of the compose file, found from the xtask folder so it works from any directory
fn compose_file() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("docker")
        .join("docker-compose.yml")
}

// Runs one docker compose action on docker/docker-compose.yml
fn run_docker(action: Option<String>) {
    let action = action.unwrap_or_else(|| {
        eprintln!(
            "Usage: cargo docker-<build|up|down|start|stop|restart|logs|logs-clear|rmi|clean>"
        );
        exit(1);
    });

    let args: &[&str] = match action.as_str() {
        "build" => &["build"],
        "up" => &["up", "-d"],
        "down" => &["down"],
        "start" => &["start"],
        "stop" => &["stop"],
        "restart" => &["restart"],
        "logs" => &["logs", "-f"],
        "rmi" => &["down", "--rmi", "local"],
        "clean" => &["down", "--rmi", "local", "--volumes"],
        "logs-clear" => {
            clear_docker_logs();
            return;
        }
        _ => {
            eprintln!("Unknown docker action: {action}");
            exit(1);
        }
    };

    let status = status_or_exit(
        Command::new("docker")
            .arg("compose")
            .arg("-f")
            .arg(compose_file())
            .args(args),
        "Failed to execute docker compose, is Docker installed?",
    );

    exit_with(status);
}

// Empties the log file of every container in the compose project, asks for the sudo password
fn clear_docker_logs() {
    // The compose file path is passed as $1, so it is never read as shell code
    let script = r#"for c in $(docker compose -f "$1" ps -q); do sudo truncate -s 0 "$(docker inspect --format='{{.LogPath}}' "$c")"; done"#;

    let status = status_or_exit(
        Command::new("sh")
            .args(["-c", script, "sh"])
            .arg(compose_file()),
        "Failed to clear the docker logs",
    );

    exit_with(status);
}
