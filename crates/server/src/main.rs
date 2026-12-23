use std::env;
use std::time::Duration;

use app::{Identity, Service};
use server::{DevIdentity, OidcIdentity, router};
use store_pg::PgStore;

type Failure = Box<dyn std::error::Error>;

#[tokio::main]
async fn main() -> Result<(), Failure> {
    tracing_subscriber::fmt().with_max_level(tracing::Level::INFO).init();
    let read = |name: &str| env::var(name).map_err(|_| format!("{name} is not set, run scripts/dev-setup"));

    let store = PgStore::connect(&read("DATABASE_URL")?).await?;
    match env::var("CALENDAR_ISSUER") {
        Ok(issuer) => run(OidcIdentity::new(issuer, &read("CALENDAR_AUDIENCE")?)?, store).await,
        Err(_) => {
            tracing::warn!("no sign-in service is set, only the development token works");
            run(DevIdentity::new([(read("CALENDAR_DEV_TOKEN")?, "developer".to_owned())]), store).await
        }
    }
}

async fn run(identity: impl Identity, store: PgStore) -> Result<(), Failure> {
    // The development identity is only safe on this computer.
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 4870)).await?;
    tracing::info!("listening on {}", listener.local_addr()?);
    let serve = axum::serve(listener, router(Service::new(identity, store))).with_graceful_shutdown(stop());
    tokio::select! {
        done = serve => done?,
        // Clients that watch for changes never hang up by themselves.
        () = async { stop().await; tokio::time::sleep(Duration::from_secs(3)).await } => {}
    }
    Ok(())
}

async fn stop() {
    let _ = tokio::signal::ctrl_c().await;
}
