use std::{sync::LazyLock, time::Duration};

use bb8::Pool;
use bb8_tiberius::ConnectionManager;
use jobs_env::env;
use tiberius::{AuthMethod, Config, EncryptionLevel};

// Most connections one pool opens
const MAX_CONNECTIONS: u32 = 5;

// A connection that stays unused this long is closed
const IDLE_TIMEOUT: Duration = Duration::from_secs(120);

// Longest a caller waits for a free connection, long enough for an Azure SQL serverless database to wake up
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(90);

// Pool of Azure SQL connections
pub type AzurePool = Pool<ConnectionManager>;

// Builds a pool for one Azure SQL user, no connection is opened until the first query
fn build_pool(user: &str, password: &str) -> AzurePool {
    let env = env();

    let mut config = Config::new();

    config.host(&env.azure_db_server);
    config.database(&env.azure_db_database);
    config.authentication(AuthMethod::sql_server(user, password));
    config.encryption(EncryptionLevel::Required);
    config.application_name("jobs-api-gateway");

    Pool::builder()
        .max_size(MAX_CONNECTIONS)
        .min_idle(Some(0))
        .idle_timeout(Some(IDLE_TIMEOUT))
        .connection_timeout(CONNECTION_TIMEOUT)
        .build_unchecked(ConnectionManager::new(config))
}

// Pool for the public user, used by the logins and the health check
static PUBLIC_POOL: LazyLock<AzurePool> = LazyLock::new(|| {
    let env = env();

    build_pool(&env.azure_db_user_public, &env.azure_db_password_public)
});

// Returns the public user pool, created on first use
pub fn public_pool() -> &'static AzurePool {
    &PUBLIC_POOL
}

// Pool for the service user, used by the stored procedures of the extract flow (SPEC section 9.1)
static SERVICE_POOL: LazyLock<AzurePool> = LazyLock::new(|| {
    let env = env();

    build_pool(&env.azure_db_user_service, &env.azure_db_password_service)
});

// Returns the service user pool, created on first use
pub fn service_pool() -> &'static AzurePool {
    &SERVICE_POOL
}
