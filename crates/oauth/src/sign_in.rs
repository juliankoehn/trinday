//! OAuth sign-in through the system browser with PKCE and a loopback redirect (RFC 8252).

use std::fmt;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::time::timeout;
use url::Url;

pub struct ProviderConfig {
    pub auth_url: String,
    pub token_url: String,
    pub client_id: String,
    pub client_secret: Option<Secret>,
    pub scopes: Vec<String>,
    pub extra: Vec<(String, String)>,
    /// Ports registered with the provider. Empty means any free port.
    pub ports: Vec<u16>,
    pub timeout: Duration,
    pub pages: Pages,
}

/// What the browser shows when it comes back. Plain text.
#[derive(Clone, Deserialize)]
pub struct Pages {
    pub title: String,
    pub done: String,
    pub cancelled: String,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

#[derive(Debug, Deserialize)]
pub struct Tokens {
    #[serde(rename = "access_token")]
    pub access: Secret,
    #[serde(rename = "refresh_token")]
    pub refresh: Option<Secret>,
    #[serde(rename = "id_token")]
    pub id: Option<Secret>,
    pub expires_in: Option<u64>,
    /// What was allowed, when it is said.
    pub scope: Option<String>,
}

#[derive(Debug)]
pub enum SignInError {
    Denied(String),
    /// The code or the refresh token does not work any more.
    InvalidGrant,
    Timeout,
    PortsBusy(Vec<u16>),
    Cancelled,
    Token(u16),
    Network,
}

impl fmt::Display for SignInError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Denied(reason) => write!(f, "sign-in was refused: {reason}"),
            Self::InvalidGrant => f.write_str("the provider does not accept this sign-in any more"),
            Self::Timeout => f.write_str("no answer from the browser in time"),
            Self::PortsBusy(ports) => write!(f, "all sign-in ports are in use: {ports:?}"),
            Self::Cancelled => f.write_str("the user cancelled"),
            Self::Token(status) => write!(f, "the provider refused the token request with status {status}"),
            Self::Network => f.write_str("the provider could not be reached"),
        }
    }
}

impl std::error::Error for SignInError {}

pub async fn sign_in(cfg: &ProviderConfig, open: impl FnOnce(&str)) -> Result<Tokens, SignInError> {
    let listener = bind(&cfg.ports).await?;
    let port = listener.local_addr().map_err(|_| SignInError::Network)?.port();
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let start = Start::new();

    let url = address(cfg, &redirect, &start)?;
    open(&url);

    let answer = timeout(cfg.timeout, wait_for_answer(listener, &cfg.pages, &start.state)).await.map_err(|_| SignInError::Timeout)?;
    let code = answer.code.ok_or_else(|| SignInError::Denied(answer.error.unwrap_or_else(|| "no code".into())))?;
    redeem(cfg, &redirect, &code, &start.verifier).await
}

/// Two secrets of one sign-in. The first comes back with the answer, the second goes along with the code.
pub struct Start {
    pub state: String,
    pub verifier: String,
}
impl Start {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self { state: random(), verifier: random() }
    }
}

/// Where the browser has to go.
pub fn address(cfg: &ProviderConfig, redirect: &str, start: &Start) -> Result<String, SignInError> {
    let mut url = Url::parse(&cfg.auth_url).map_err(|_| SignInError::Network)?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &cfg.client_id)
        .append_pair("redirect_uri", redirect)
        .append_pair("scope", &cfg.scopes.join(" "))
        .append_pair("state", &start.state)
        .append_pair("code_challenge", &challenge(&start.verifier))
        .append_pair("code_challenge_method", "S256")
        .extend_pairs(&cfg.extra);
    Ok(url.into())
}

/// Trades the code that came back for tokens.
pub async fn redeem(cfg: &ProviderConfig, redirect: &str, code: &str, verifier: &str) -> Result<Tokens, SignInError> {
    request_tokens(cfg, &[("grant_type", "authorization_code"), ("code", code), ("redirect_uri", redirect), ("code_verifier", verifier)]).await
}

pub async fn refresh(cfg: &ProviderConfig, token: &Secret) -> Result<Tokens, SignInError> {
    request_tokens(cfg, &[("grant_type", "refresh_token"), ("refresh_token", token.expose())]).await
}

async fn request_tokens(cfg: &ProviderConfig, form: &[(&str, &str)]) -> Result<Tokens, SignInError> {
    let mut form = form.to_vec();
    form.push(("client_id", &cfg.client_id));
    if let Some(secret) = &cfg.client_secret {
        form.push(("client_secret", secret.expose()));
    }
    let response = client().post(&cfg.token_url).form(&form).send().await.map_err(|_| SignInError::Network)?;
    let status = response.status();
    if !status.is_success() {
        #[derive(Deserialize)]
        struct Refusal {
            error: String,
        }
        // Everything else is trouble on the way or at the provider, whatever the status says.
        let refused = response.json::<Refusal>().await.is_ok_and(|refusal| refusal.error == "invalid_grant");
        return Err(if refused { SignInError::InvalidGrant } else { SignInError::Token(status.as_u16()) });
    }
    response.json().await.map_err(|_| SignInError::Token(status.as_u16()))
}

/// Never follows a redirect, or a secret could end up elsewhere.
pub(crate) fn client() -> reqwest::Client {
    let builder = reqwest::Client::builder().timeout(Duration::from_secs(10)).redirect(reqwest::redirect::Policy::none());
    builder.build().expect("failed to set up the connection")
}

async fn bind(ports: &[u16]) -> Result<TcpListener, SignInError> {
    let any = [0];
    for port in if ports.is_empty() { &any[..] } else { ports } {
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", *port)).await {
            return Ok(listener);
        }
    }
    Err(SignInError::PortsBusy(ports.to_vec()))
}

/// What shows later that someone knows the verifier (RFC 7636, S256).
pub fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
}

/// 256 random bits as text.
pub fn random() -> String {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).expect("the system has no random source");
    URL_SAFE_NO_PAD.encode(bytes)
}

#[derive(Default)]
struct Answer {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

/// Answers of an earlier attempt or from a stranger are turned away, and the wait goes on.
async fn wait_for_answer(listener: TcpListener, pages: &Pages, state: &str) -> Answer {
    let (tx, mut rx) = mpsc::channel(1);
    loop {
        tokio::select! {
            Some(answer) = rx.recv() => return answer,
            // Browsers open spare connections, so each one gets its own task.
            Ok((stream, _)) = listener.accept() => {
                let (tx, pages, state) = (tx.clone(), pages.clone(), state.to_owned());
                tokio::spawn(async move {
                    if let Ok(Some(answer)) = timeout(Duration::from_secs(10), serve(stream, pages, state)).await {
                        let _ = tx.send(answer).await;
                    }
                });
            }
        }
    }
}

async fn serve(mut stream: TcpStream, pages: Pages, state: String) -> Option<Answer> {
    let mut request = Vec::new();
    let mut chunk = [0; 2048];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 || request.len() > 32_768 {
            return None;
        }
        request.extend_from_slice(&chunk[..n]);
    }
    let text = String::from_utf8_lossy(&request);
    let target = text.strip_prefix("GET ")?.split(' ').next()?;
    let url = Url::parse("http://127.0.0.1").ok()?.join(target).ok()?;
    if url.path() != "/callback" {
        reply(&mut stream, "404 Not Found", &pages.title, "").await;
        return None;
    }
    let mut answer = Answer::default();
    for (key, value) in url.query_pairs() {
        match &*key {
            "code" => answer.code = Some(value.into_owned()),
            "state" => answer.state = Some(value.into_owned()),
            "error" => answer.error = Some(value.into_owned()),
            _ => {}
        }
    }
    if answer.state.as_ref() != Some(&state) {
        reply(&mut stream, "400 Bad Request", &pages.title, &pages.cancelled).await;
        return None;
    }
    let message = if answer.code.is_some() { &pages.done } else { &pages.cancelled };
    reply(&mut stream, "200 OK", &pages.title, message).await;
    Some(answer)
}

async fn reply(stream: &mut TcpStream, status: &str, title: &str, message: &str) {
    let style = "body{display:grid;place-content:center;min-height:90vh;margin:0;font:15px/1.5 system-ui,sans-serif;color:#1c1f23;text-align:center}h1{margin:0 0 4px;font-size:20px}p{margin:0;color:#5b626b}";
    let body = format!("<!doctype html><meta charset=\"utf-8\"><title>{title}</title><style>{style}</style><h1>{title}</h1><p>{message}</p>");
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(body.as_bytes()).await;
    let _ = stream.shutdown().await;
}
