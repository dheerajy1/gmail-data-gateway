// The global env lives in jobs-env so the API, the subscriber and the tools share one copy
// Env is the name the rest of the app and the tests use for the schema
pub use jobs_env::{EnvSchema as Env, env, init};
