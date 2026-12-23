use std::env;

use app::Service;
use server::{DevIdentity, router};
use store_pg::PgStore;

type Failure = Box<dyn std::error::Error>;

#[tokio::main]
async fn main() -> Result<(), Failure> {
    tracing_subscriber::fmt().with_max_level(tracing::Level::INFO).init();
    let read = |name: &str| env::var(name).map_err(|_| format!("{name} is not set, run scripts/dev-setup"));

    let identity = DevIdentity::new([(read("CALENDAR_DEV_TOKEN")?, "developer".to_owned())]);
    let store = PgStore::connect(&read("DATABASE_URL")?).await?;
    // The development identity is only safe on this computer.
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 4870)).await?;
    tracing::info!("listening on {}", listener.local_addr()?);
    axum::serve(listener, router(Service::new(identity, store))).with_graceful_shutdown(stop()).await?;
    Ok(())
}

async fn stop() {
    let _ = tokio::signal::ctrl_c().await;
}
