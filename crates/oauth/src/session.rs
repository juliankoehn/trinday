//! Keeps the user signed in: the refresh token in a vault, the access token only in memory.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as Lock};
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, OnceCell, oneshot};
use url::{Host, Url};

use crate::sign_in::{Pages, ProviderConfig, Secret, SignInError, Tokens, client, refresh, sign_in};

/// An access token this close to its end is renewed first.
const MARGIN: Duration = Duration::from_secs(60);

/// Public settings, none of them is a secret.
pub struct Provider {
    pub issuer: String,
    pub client_id: String,
    /// The server the access token is for.
    pub audience: String,
    pub ports: Vec<u16>,
    pub timeout: Duration,
}

#[derive(Debug)]
pub struct VaultError;

/// Where the refresh token survives a restart, such as the system keyring. May block.
pub trait Vault: Send + Sync + 'static {
    fn load(&self) -> Result<Option<Secret>, VaultError>;
    fn save(&self, value: &Secret) -> Result<(), VaultError>;
    fn clear(&self) -> Result<(), VaultError>;
}

#[derive(Clone, Default, PartialEq, Eq, Serialize)]
pub struct Account {
    /// What the provider calls the user. Tells accounts apart, and is no secret.
    pub id: Option<String>,
    pub name: Option<String>,
    pub email: Option<String>,
    /// An address at the provider, for whoever loads it.
    #[serde(skip)]
    pub picture: Option<String>,
    /// The vault took the sign-in, so it survives a restart.
    pub kept: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenError {
    SignedOut,
    /// May work later.
    Unavailable,
}
impl fmt::Display for TokenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if *self == Self::SignedOut { "signed out" } else { "the sign-in service could not be reached" })
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Saved {
    refresh: Secret,
    #[serde(flatten)]
    claims: Claims,
}

struct Access {
    token: Secret,
    until: Instant,
}

#[derive(Default)]
struct State {
    loaded: bool,
    saved: Option<Saved>,
    kept: bool,
    /// The vault holds something from this app, maybe an older token.
    stored: bool,
    /// The vault could not be read. Asking may open a window, so only the next sign-in tries again.
    unreadable: bool,
    /// The provider refused the refresh token. Asking again would not help.
    ended: bool,
    access: Option<Access>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct Endpoints {
    issuer: String,
    pub(crate) authorization_endpoint: String,
    pub(crate) token_endpoint: String,
    revocation_endpoint: Option<String>,
}

pub struct Session<V> {
    provider: Provider,
    vault: Arc<V>,
    endpoints: OnceCell<Endpoints>,
    /// Held while renewing, because a refresh token may work only once.
    state: Mutex<State>,
    /// Dropping it ends the sign-in that is waiting for the browser.
    waiting: Lock<Option<oneshot::Sender<()>>>,
    /// Counts sign-ins and their ends, so one that was overtaken changes nothing.
    turn: AtomicU64,
}

impl<V: Vault> Session<V> {
    pub fn new(provider: Provider, vault: V) -> Self {
        Self { provider, vault: Arc::new(vault), endpoints: OnceCell::new(), state: Mutex::default(), waiting: Lock::default(), turn: AtomicU64::new(0) }
    }

    /// Replaces a sign-in that is still waiting. Needs no browser when the vault can be read again.
    pub async fn sign_in(&self, pages: Pages, open: impl FnOnce(&str)) -> Result<Account, SignInError> {
        let (stop, stopped) = oneshot::channel();
        *self.waiting.lock().unwrap() = Some(stop);
        let turn = self.turn.fetch_add(1, Ordering::SeqCst) + 1;
        let attempt = async {
            if self.read_again().await {
                return Ok(None);
            }
            let mut config = self.config().await.map_err(|_| SignInError::Network)?;
            config.pages = pages;
            sign_in(&config, open).await.map(Some)
        };
        let tokens = tokio::select! {
            tokens = attempt => tokens?,
            _ = stopped => return Err(SignInError::Cancelled),
        };
        let mut state = self.state.lock().await;
        if self.turn.load(Ordering::SeqCst) != turn {
            drop(state);
            if let Some(refresh) = tokens.and_then(|tokens| tokens.refresh) {
                self.revoke(refresh).await;
            }
            return Err(SignInError::Cancelled);
        }
        if let Some(tokens) = tokens {
            *state = State { loaded: true, stored: state.stored, ..State::default() };
            self.take(&mut state, tokens).await;
        }
        Ok(account_of(&state).unwrap_or_default())
    }

    async fn read_again(&self) -> bool {
        let mut state = self.state.lock().await;
        if state.unreadable {
            *state = State::default();
            self.load(&mut state).await;
            return state.saved.is_some();
        }
        false
    }

    pub fn cancel(&self) {
        self.turn.fetch_add(1, Ordering::SeqCst);
        self.waiting.lock().unwrap().take();
    }

    pub async fn account(&self) -> Option<Account> {
        let mut state = self.state.lock().await;
        self.load(&mut state).await;
        account_of(&state)
    }

    pub async fn token(&self) -> Result<Secret, TokenError> {
        let mut state = self.state.lock().await;
        match &state.access {
            Some(access) if access.until > Instant::now() => Ok(access.token.clone()),
            _ => self.renew(&mut state).await,
        }
    }

    /// A new token after the server refused `refused`. The clock stands still in standby, so an old one can look valid.
    pub async fn token_after(&self, refused: &Secret) -> Result<Secret, TokenError> {
        let mut state = self.state.lock().await;
        match &state.access {
            Some(access) if access.token != *refused => Ok(access.token.clone()),
            _ => self.renew(&mut state).await,
        }
    }

    /// Fails only when the token could not be removed from this computer. Then the user is still signed in.
    pub async fn sign_out(self: &Arc<Self>) -> Result<(), VaultError> {
        self.leave(false).await
    }

    /// Signs out in any case, because the account is gone. A token left in the vault is revoked and worth nothing.
    pub async fn drop_account(self: &Arc<Self>) {
        let _ = self.leave(true).await;
    }

    async fn leave(self: &Arc<Self>, anyway: bool) -> Result<(), VaultError> {
        self.cancel();
        let mut state = self.state.lock().await;
        self.load(&mut state).await;
        let cleared = self.blocking(|vault| vault.clear()).await;
        if state.stored && !anyway {
            cleared?;
        }
        let saved = state.saved.take();
        *state = State { loaded: true, ..State::default() };
        drop(state);
        if let Some(saved) = saved {
            let session = self.clone();
            tokio::spawn(async move { session.revoke(saved.refresh).await });
        }
        Ok(())
    }

    /// Without a connection the token stays valid at the provider, but nobody has it any more.
    async fn revoke(&self, token: Secret) {
        if let Ok(Endpoints { revocation_endpoint: Some(url), .. }) = self.endpoints().await {
            let form = [("client_id", self.provider.client_id.as_str()), ("token", token.expose()), ("token_type_hint", "refresh_token")];
            let _ = client().post(url).form(&form).send().await;
        }
    }

    async fn renew(&self, state: &mut State) -> Result<Secret, TokenError> {
        self.load(state).await;
        let saved = state.saved.clone().filter(|_| !state.ended).ok_or(TokenError::SignedOut)?;
        let config = self.config().await?;
        match refresh(&config, &saved.refresh).await {
            Ok(tokens) => Ok(self.take(state, tokens).await),
            Err(SignInError::InvalidGrant) => {
                (state.ended, state.access) = (true, None);
                Err(TokenError::SignedOut)
            }
            Err(_) => Err(TokenError::Unavailable),
        }
    }

    async fn take(&self, state: &mut State, tokens: Tokens) -> Secret {
        let lifetime = Duration::from_secs(tokens.expires_in.unwrap_or(300));
        state.access = Some(Access { token: tokens.access.clone(), until: Instant::now() + lifetime.saturating_sub(MARGIN) });
        let old = state.saved.take();
        let claims = tokens.id.as_ref().and_then(claims_of).unwrap_or_default();
        let known = old.as_ref().map(|old| old.claims.clone()).unwrap_or_default();
        let claims = Claims { sub: claims.sub.or(known.sub), name: claims.name.or(known.name), email: claims.email.or(known.email), picture: claims.picture.or(known.picture) };
        let refresh = tokens.refresh.or(old.as_ref().map(|old| old.refresh.clone()));
        let Some(refresh) = refresh else { return tokens.access };
        let saved = Saved { refresh, claims };
        let changed = !state.kept || old.is_none_or(|old| old != saved);
        if changed {
            let text = Secret::new(serde_json::to_string(&saved).expect("plain text"));
            state.kept = self.blocking(move |vault| vault.save(&text)).await.is_ok();
            state.stored |= state.kept;
        }
        state.saved = Some(saved);
        tokens.access
    }

    async fn load(&self, state: &mut State) {
        if state.loaded {
            return;
        }
        let text = self.blocking(|vault| vault.load()).await;
        (state.loaded, state.unreadable) = (true, text.is_err());
        let text = text.ok().flatten();
        state.stored = text.is_some();
        state.saved = text.and_then(|text| serde_json::from_str(text.expose()).ok());
        state.kept = state.saved.is_some();
    }

    async fn blocking<T: Send + 'static>(&self, work: impl FnOnce(&V) -> Result<T, VaultError> + Send + 'static) -> Result<T, VaultError> {
        let vault = self.vault.clone();
        tokio::task::spawn_blocking(move || work(&vault)).await.unwrap_or(Err(VaultError))
    }

    async fn config(&self) -> Result<ProviderConfig, TokenError> {
        let endpoints = self.endpoints().await?;
        Ok(ProviderConfig {
            auth_url: endpoints.authorization_endpoint,
            token_url: endpoints.token_endpoint,
            client_id: self.provider.client_id.clone(),
            client_secret: None,
            scopes: ["openid", "profile", "email", "offline_access"].map(Into::into).into(),
            // The browser may still know someone from before. The user decides who signs in.
            extra: vec![("audience".into(), self.provider.audience.clone()), ("prompt".into(), "login".into())],
            ports: self.provider.ports.clone(),
            timeout: self.provider.timeout,
            pages: Pages { title: String::new(), done: String::new(), cancelled: String::new() },
        })
    }

    async fn endpoints(&self) -> Result<Endpoints, TokenError> {
        self.endpoints.get_or_try_init(|| discover(&self.provider.issuer)).await.cloned()
    }
}

pub(crate) async fn discover(issuer: &str) -> Result<Endpoints, TokenError> {
    let url = format!("{}/.well-known/openid-configuration", issuer.trim_end_matches('/'));
    if !is_safe(&url) {
        return Err(TokenError::Unavailable);
    }
    let response = client().get(url).send().await.and_then(|r| r.error_for_status()).map_err(|_| TokenError::Unavailable)?;
    let found: Endpoints = response.json().await.map_err(|_| TokenError::Unavailable)?;
    let safe = [Some(&found.authorization_endpoint), Some(&found.token_endpoint), found.revocation_endpoint.as_ref()].into_iter().flatten().all(|url| is_safe(url));
    if found.issuer == *issuer && safe { Ok(found) } else { Err(TokenError::Unavailable) }
}

/// Encrypted, or it never leaves this computer.
pub fn is_safe(url: &str) -> bool {
    let Ok(url) = Url::parse(url) else { return false };
    let local = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(name)) => name == "localhost",
        None => false,
    };
    url.scheme() == "https" || (url.scheme() == "http" && local)
}

fn account_of(state: &State) -> Option<Account> {
    let saved = state.saved.as_ref().filter(|_| !state.ended)?;
    let Claims { sub: id, name, email, picture } = saved.claims.clone();
    Some(Account { id, name, email, picture, kept: state.kept })
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Claims {
    /// Saved as `id` by an earlier version.
    #[serde(alias = "id")]
    sub: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) email: Option<String>,
    picture: Option<String>,
}

/// The token came straight from the provider, so its signature needs no check.
pub(crate) fn claims_of(token: &Secret) -> Option<Claims> {
    let payload = URL_SAFE_NO_PAD.decode(token.expose().split('.').nth(1)?).ok()?;
    serde_json::from_slice(&payload).ok()
}
