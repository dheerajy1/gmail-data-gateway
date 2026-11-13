mod extract_mails;
mod gen_token;

use std::env;
use std::process::exit;

use jobs_api_gateway::config::env as app_env;

// Runs one tool task, cargo xtask has already loaded and validated the env file into this process
fn main() {
    let mut args = env::args().skip(1);

    match args.next().as_deref() {
        Some("gen-token") => gen_token::run(app_env::env().google_appid),
        Some("extract-mails") => extract_mails::run(&args.collect::<Vec<_>>()),
        Some(other) => {
            eprintln!("Unknown tool task: {other}");
            exit(1);
        }
        None => {
            eprintln!("Usage: cargo <gen-token|extract-mails>");
            exit(1);
        }
    }
}
