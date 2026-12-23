use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, bail};
use spike_oauth::sign_in::{ProviderConfig, Secret, refresh, sign_in};
use spike_oauth::vault;
use url::Url;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Domain and client ID are public, so they may also be given as arguments.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [domain, client_id] = &args[..] {
        vault::put("auth0-domain", &Secret::new(domain))?;
        vault::put("auth0-client-id", &Secret::new(client_id))?;
    }
    if args == ["clear"] {
        vault::clear()?;
        println!("stored secrets deleted");
        return Ok(());
    }
    let domain = vault::ask("auth0-domain", "Auth0 domain (input stays hidden)")?;
    let domain = domain.expose().trim_start_matches("https://").trim_end_matches('/');
    let client_id = vault::ask("auth0-client-id", "Auth0 client ID (input stays hidden)")?;
    if ![".eu.auth0.com", ".eu-2.auth0.com"].iter().any(|end| domain.ends_with(end)) {
        println!("note: this does not look like an EU domain, check the region");
    }
    let cfg = ProviderConfig {
        auth_url: format!("https://{domain}/authorize"),
        token_url: format!("https://{domain}/oauth/token"),
        client_id: client_id.expose().to_owned(),
        client_secret: None,
        scopes: vec!["openid".into(), "offline_access".into()],
        // Always show the sign-in page, so the passkey is really used the second time.
        extra: vec![("prompt".into(), "login".into())],
        ports: vec![51089, 51090, 51091],
        timeout: Duration::from_secs(900),
    };

    let mut port = None;
    let tokens = sign_in(&cfg, |url| {
        port = redirect_port(url);
        println!("browser opened, waiting up to 15 minutes");
        let opened = Command::new("xdg-open").arg(url).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        if opened.is_err() {
            println!("could not open the browser");
        }
    })
    .await?;
    println!("sign-in ok (port {})", port.context("no redirect port")?);

    let token = tokens.refresh.context("no refresh token: turn on offline access in Auth0")?;
    let fresh = refresh(&cfg, &token).await?;
    println!("refresh ok");

    let response = reqwest::Client::new()
        .get(format!("https://{domain}/userinfo"))
        .bearer_auth(fresh.access.expose())
        .send()
        .await
        .map_err(|_| anyhow::anyhow!("userinfo could not be reached"))?;
    if !response.status().is_success() {
        bail!("userinfo answered {}", response.status().as_u16());
    }
    let user: serde_json::Value = response.json().await.map_err(|_| anyhow::anyhow!("userinfo is not readable"))?;
    println!("subject {}", if user["sub"].is_string() { "present" } else { "MISSING" });
    Ok(())
}

fn redirect_port(url: &str) -> Option<u16> {
    let url = Url::parse(url).ok()?;
    let redirect = url.query_pairs().find(|(key, _)| key == "redirect_uri")?.1.into_owned();
    Url::parse(&redirect).ok()?.port()
}
