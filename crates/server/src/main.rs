use std::collections::BTreeMap;
use std::env;
use std::sync::Arc;
use std::time::Duration;

use app::{Identity, Service};
use caldav::{CalDav, Site};
use google::Google;
use microsoft::Microsoft;
use mail::{Inbox, Mailer};
use server::link::{self, Links};
use server::post::{Postman, collect_forever};
use server::{DevIdentity, FerrisKey, OidcIdentity, Providers, Web, router_with};
use store_pg::{MasterKey, PgStore};
use stripe::Stripe;

type Failure = Box<dyn std::error::Error>;

#[tokio::main]
async fn main() -> Result<(), Failure> {
    tracing_subscriber::fmt().with_max_level(tracing::Level::INFO).init();
    let read = |name: &str| env::var(name).map_err(|_| format!("{name} is not set, run scripts/dev-setup"));

    let store = PgStore::connect(&read("DATABASE_URL")?, MasterKey::from_hex(&read("CALENDAR_MASTER_KEY")?).ok_or("CALENDAR_MASTER_KEY needs 64 hexadecimal digits")?).await?;
    match env::var("CALENDAR_ISSUER") {
        Ok(issuer) => {
            let mut identity = OidcIdentity::new(issuer.clone(), &read("CALENDAR_AUDIENCE")?)?;
            let web = match (env::var("CALENDAR_WEB_URL").unwrap_or_default(), env::var("CALENDAR_WEB_CLIENT_ID").unwrap_or_default()) {
                (site, client) if site.is_empty() || client.is_empty() => None,
                (site, client) => Some(Web::new(&site, issuer.clone(), client, read("CALENDAR_AUDIENCE")?)?),
            };
            let mut accounts = None;
            match (env::var("CALENDAR_SIGNIN_CLIENT_ID"), env::var("CALENDAR_SIGNIN_CLIENT_SECRET")) {
                (Ok(id), Ok(secret)) => {
                    let service = FerrisKey::new(&env::var("CALENDAR_SIGNIN_URL").unwrap_or(issuer.clone()), id, secret)?;
                    identity = identity.deleting_with(service.clone());
                    accounts = Some((service, issuer));
                }
                _ => tracing::warn!("without access to the sign-in service the sign-in stays when someone deletes their account"),
            }
            run(identity, store, web, accounts).await
        }
        // Its fixed token must never open a server that others can reach.
        Err(_) if !cfg!(debug_assertions) => Err("CALENDAR_ISSUER is not set".into()),
        Err(_) => {
            tracing::warn!("no sign-in service is set, only the development token works");
            // Nobody can sign in with it, but the pages around it work.
            let site = env::var("CALENDAR_WEB_URL").unwrap_or_default();
            let web = if site.is_empty() { None } else { Some(Web::new(&site, "http://localhost".into(), "development".into(), "development".into())?) };
            run(DevIdentity::new([(read("CALENDAR_DEV_TOKEN")?, "developer".to_owned())]), store, web, None).await
        }
    }
}

async fn run(identity: impl Identity, store: PgStore, web: Option<Web>, accounts: Option<(FerrisKey, String)>) -> Result<(), Failure> {
    // The development identity is only safe on this computer.
    let port = env::var("CALENDAR_PORT").map_or(Ok(4870), |port| port.parse::<u16>())?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    tracing::info!("listening on {}", listener.local_addr()?);
    let site = env::var("CALENDAR_WEB_URL").unwrap_or_default();
    let mail = if site.is_empty() { None } else { mail()? };
    let (google, microsoft) = (google_keys(), microsoft_keys());
    let web = web.map(|web| google.as_ref().into_iter().fold(web, Web::with_google)).map(|web| microsoft.as_ref().into_iter().fold(web, Web::with_microsoft));
    if google.is_none() {
        tracing::warn!("without access to Google nobody can connect a Google calendar");
    }
    if microsoft.is_none() {
        tracing::warn!("without access to Microsoft nobody can connect a Microsoft 365 calendar");
    }
    let (google, microsoft) = (google.map(Google::new).transpose()?, microsoft.map(Microsoft::new).transpose()?);
    let service = Service::new(identity, store, Providers { caldav: CalDav::new(icloud()?)?, google, microsoft });
    let service = if mail.is_some() { service.with_mail() } else { service };
    let service = service.with_privacy(links("CALENDAR_PRIVACY_URL", &env::var("CALENDAR_PRIVACY_URL").unwrap_or_default())?).with_terms(links("CALENDAR_TERMS_URL", &env::var("CALENDAR_TERMS_URL").unwrap_or_default())?);
    // Hidden unless the owner of the server wants them.
    let service = if env::var("CALENDAR_TEAMS").is_ok_and(|on| on == "on") { service.with_teams() } else { service };
    // Only our own service sells plans. Without this everything is free.
    let plans = env::var("CALENDAR_PLANS").is_ok_and(|on| on == "on");
    let service = if plans { service.with_plans() } else { service };
    // A wrong key must not keep everyone from their calendar.
    let service = match stripe_keys() {
        Ok(Some(keys)) if plans && !site.is_empty() => service.with_cashier(Arc::new(Stripe::new(keys)?), &site),
        Ok(Some(_)) => {
            tracing::warn!("nothing is sold yet: Stripe also needs CALENDAR_PLANS=on and CALENDAR_WEB_URL");
            service
        }
        Err(problem) => {
            tracing::error!("nothing is sold: {problem}");
            service
        }
        Ok(None) => service,
    };
    service.start_plans().await?;
    let service = Arc::new(service);
    let mut sign_in_links = None;
    match mail {
        Some((postman, inbox)) => {
            let postman = Arc::new(postman);
            // The sign-in service hands its mail over here.
            if let (Some((accounts, issuer)), Ok(port)) = (accounts, env::var("CALENDAR_SIGNIN_MAIL_PORT")) {
                let open = env::var("CALENDAR_SIGNUP").is_ok_and(|who| who == "open");
                let made = Arc::new(Links::new(accounts, postman.clone(), &issuer, open));
                let listener = tokio::net::TcpListener::bind(("127.0.0.1", port.parse::<u16>()?)).await?;
                tokio::spawn(made.clone().pass_on_forever(listener));
                sign_in_links = Some(link::router(made));
            }
            tokio::spawn(service.clone().post_forever(postman.clone(), site.trim_end_matches('/').to_owned()));
            tokio::spawn(collect_forever(service.clone(), inbox));
        }
        None => {
            tracing::warn!("no mailbox is set, nobody gets mail about bookings");
            tokio::spawn(service.clone().align_forever());
        }
    }
    tokio::spawn(service.clone().sync_forever());
    tokio::spawn(service.clone().settle_forever());
    let tidying = service.clone();
    tokio::spawn(async move {
        let mut hourly = tokio::time::interval(Duration::from_secs(3600));
        loop {
            hourly.tick().await;
            match tidying.tidy().await {
                Ok(0) => {}
                Ok(left) => tracing::warn!(left, "sign-ins of deleted accounts could not be removed yet"),
                Err(error) => tracing::warn!(%error, "tidying failed"),
            }
        }
    });
    let serve = axum::serve(listener, router_with(service, web).merge(sign_in_links.unwrap_or_default())).with_graceful_shutdown(stop());
    tokio::select! {
        done = serve => done?,
        // Clients that watch for changes never hang up by themselves.
        () = async { stop().await; tokio::time::sleep(Duration::from_secs(3)).await } => {}
    }
    Ok(())
}

/// Such as `de=https://example.org/datenschutz,en=https://example.org/privacy`.
fn links(name: &str, text: &str) -> Result<BTreeMap<String, String>, Failure> {
    let read = |one: &str| one.split_once('=').filter(|(_, link)| link.starts_with("https://")).map(|(lang, link)| (lang.trim().to_owned(), link.trim().to_owned()));
    text.split(',').filter(|one| !one.trim().is_empty()).map(|one| read(one).ok_or_else(|| format!("{name} needs a language and an https address for each, like en=https://example.org/privacy").into())).collect()
}

/// The mailbox that writes about bookings and gets the answers. `None` without an address or a password.
fn mail() -> Result<Option<(Postman, Inbox)>, Failure> {
    let read = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
    let (Some(address), Some(password)) = (read("CALENDAR_MAIL_ADDRESS"), read("CALENDAR_MAIL_PASSWORD")) else { return Ok(None) };
    let needed = |name: &str| read(name).ok_or(format!("{name} is not set"));
    let port = |name: &str, usual: u16| read(name).map_or(Ok(usual), |port| port.parse::<u16>());
    let user = read("CALENDAR_MAIL_USER").unwrap_or_else(|| address.clone());
    let mailer = Mailer::new(&needed("CALENDAR_SMTP_HOST")?, port("CALENDAR_SMTP_PORT", 587)?, user.clone(), password.clone(), &address).ok_or("the settings for sending mail are wrong")?;
    let inbox = Inbox::new(&needed("CALENDAR_IMAP_HOST")?, port("CALENDAR_IMAP_PORT", 993)?, user, password).ok_or("the settings for reading mail are wrong")?;
    Ok(Some((Postman::new(mailer, address), inbox)))
}

/// What Google gave this server to ask people for their calendars.
fn google_keys() -> Option<google::Keys> {
    let read = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
    Some(google::Keys::new(read("CALENDAR_GOOGLE_CLIENT_ID")?, read("CALENDAR_GOOGLE_CLIENT_SECRET")?))
}

/// The same from Microsoft, and the directory whose accounts may connect.
fn microsoft_keys() -> Option<microsoft::Keys> {
    let read = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
    let tenant = read("CALENDAR_MICROSOFT_TENANT").unwrap_or_else(|| "common".into());
    Some(microsoft::Keys::new(read("CALENDAR_MICROSOFT_CLIENT_ID")?, read("CALENDAR_MICROSOFT_CLIENT_SECRET")?, &tenant))
}

/// The payment service. A key for real money is refused unless that is switched on.
fn stripe_keys() -> Result<Option<stripe::Keys>, &'static str> {
    let read = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
    let Some(secret) = read("CALENDAR_STRIPE_KEY") else { return Ok(None) };
    let messages = read("CALENDAR_STRIPE_WEBHOOK_SECRET");
    if messages.is_none() {
        tracing::warn!("without CALENDAR_STRIPE_WEBHOOK_SECRET payments are only noticed minutes later, and failed ones after a day");
    }
    stripe::Keys::new(secret, messages, read("CALENDAR_STRIPE_LIVE").is_some_and(|on| on == "on")).map(Some)
}

/// The real one, unless a server on this computer stands in for it.
fn icloud() -> Result<Site, &'static str> {
    match env::var("CALENDAR_ICLOUD_URL") {
        Ok(address) => {
            tracing::warn!("a local server stands in for iCloud");
            Site::icloud().moved_to(&address).ok_or("CALENDAR_ICLOUD_URL has to be http://127.0.0.1")
        }
        Err(_) => Ok(Site::icloud()),
    }
}

async fn stop() {
    use tokio::signal::unix::{SignalKind, signal};
    match signal(SignalKind::terminate()) {
        Ok(mut terminate) => tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = terminate.recv() => {} },
        Err(_) => drop(tokio::signal::ctrl_c().await),
    }
}

#[cfg(test)]
mod tests {
    use super::links;

    #[test]
    fn reads_where_the_privacy_policy_is() {
        assert!(links("X", "").unwrap().is_empty());
        let both = links("X", "de=https://example.org/a/, en=https://example.org/b?x=1").unwrap();
        assert_eq!((both["de"].as_str(), both["en"].as_str()), ("https://example.org/a/", "https://example.org/b?x=1"));
        for wrong in ["https://example.org", "de=javascript:alert(1)", "de=http://example.org"] {
            assert!(links("X", wrong).is_err(), "{wrong}");
        }
    }
}
