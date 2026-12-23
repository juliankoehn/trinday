//! OAuth sign-in through the system browser with PKCE and a loopback redirect (RFC 8252).

use std::fmt;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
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
}

#[derive(Clone, Deserialize)]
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
    pub expires_in: Option<u64>,
}

#[derive(Debug)]
pub enum SignInError {
    Denied(String),
    StateMismatch,
    Timeout,
    PortsBusy(Vec<u16>),
    Token(u16),
    Network,
}

impl fmt::Display for SignInError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Denied(reason) => write!(f, "sign-in was refused: {reason}"),
            Self::StateMismatch => f.write_str("the answer does not belong to this sign-in"),
            Self::Timeout => f.write_str("no answer from the browser in time"),
            Self::PortsBusy(ports) => write!(f, "all sign-in ports are in use: {ports:?}"),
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
    let state = random();
    let verifier = random();
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));

    let mut url = Url::parse(&cfg.auth_url).map_err(|_| SignInError::Network)?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &cfg.client_id)
        .append_pair("redirect_uri", &redirect)
        .append_pair("scope", &cfg.scopes.join(" "))
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .extend_pairs(&cfg.extra);
    open(url.as_str());

    let answer = timeout(cfg.timeout, wait_for_answer(listener)).await.map_err(|_| SignInError::Timeout)?;
    if answer.state.as_deref() != Some(&state) {
        return Err(SignInError::StateMismatch);
    }
    let code = answer.code.ok_or_else(|| SignInError::Denied(answer.error.unwrap_or_else(|| "no code".into())))?;
    let form = [("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", &redirect), ("code_verifier", &verifier)];
    request_tokens(cfg, &form).await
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
    let request = reqwest::Client::new().post(&cfg.token_url).timeout(Duration::from_secs(20)).form(&form);
    let response = request.send().await.map_err(|_| SignInError::Network)?;
    let status = response.status();
    if !status.is_success() {
        return Err(SignInError::Token(status.as_u16()));
    }
    response.json().await.map_err(|_| SignInError::Token(status.as_u16()))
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

fn random() -> String {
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

async fn wait_for_answer(listener: TcpListener) -> Answer {
    let (tx, mut rx) = mpsc::channel(1);
    loop {
        tokio::select! {
            Some(answer) = rx.recv() => return answer,
            // Browsers open spare connections, so each one gets its own task.
            Ok((stream, _)) = listener.accept() => {
                let tx = tx.clone();
                tokio::spawn(async move {
                    if let Ok(Some(answer)) = timeout(Duration::from_secs(10), serve(stream)).await {
                        let _ = tx.send(answer).await;
                    }
                });
            }
        }
    }
}

async fn serve(mut stream: TcpStream) -> Option<Answer> {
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
        reply(&mut stream, "404 Not Found", "").await;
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
    let message = if answer.code.is_some() {
        "Anmeldung abgeschlossen. Du kannst dieses Fenster schließen."
    } else {
        "Anmeldung abgebrochen. Du kannst dieses Fenster schließen."
    };
    reply(&mut stream, "200 OK", message).await;
    Some(answer)
}

async fn reply(stream: &mut TcpStream, status: &str, message: &str) {
    let body = format!("<!doctype html><html lang=\"de\"><meta charset=\"utf-8\"><title>Kalender</title><p>{message}</p></html>");
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(body.as_bytes()).await;
    let _ = stream.shutdown().await;
}
