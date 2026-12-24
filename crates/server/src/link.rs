//! Signing in with a link by mail. The sign-in service makes the link and checks it. We decide who gets one, and write the mail.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app::post::{Post, sign_in_letter};
use app::{Attempts, Error};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use domain::{Lang, valid_email};
use serde::Deserialize;
use tokio::net::TcpListener;
use uuid::Uuid;

use crate::booking::from;
use crate::web::cookie;
use crate::{Failure, FerrisKey};

/// The sign-in service knows by it which sign-in a browser is in the middle of.
const ATTEMPT: &str = "FERRISKEY_SESSION";
const DAY: Duration = Duration::from_secs(24 * 3600);
/// How long its mail may take to reach us.
const SOON: Duration = Duration::from_secs(60);

pub struct Links<M> {
    service: FerrisKey,
    post: Arc<M>,
    /// What a link begins with.
    page: String,
    /// Whether people without an account get one.
    open: bool,
    /// Who asked just now, and in which language.
    waiting: Mutex<HashMap<String, (Lang, Instant)>>,
    senders: Attempts<String>,
    receivers: Attempts<String>,
    all: Attempts<()>,
}

impl<M: Post> Links<M> {
    pub fn new(service: FerrisKey, post: Arc<M>, issuer: &str, open: bool) -> Self {
        let page = format!("{}/authentication/magic-link?", issuer.trim_end_matches('/'));
        Self { service, post, page, open, waiting: Mutex::default(), senders: Attempts::new(10), receivers: Attempts::new(3), all: Attempts::within(DAY, 1000) }
    }

    /// Takes the mails of the sign-in service, as long as the server runs.
    pub async fn pass_on_forever(self: Arc<Self>, listener: TcpListener) {
        mail::receive(listener, move |to, mail| {
            let links = self.clone();
            async move { links.pass_on(to, &mail.text).await }
        })
        .await;
    }

    async fn pass_on(&self, to: String, text: &str) -> bool {
        // Only what somebody asked for here goes out, so nobody can write to others through this.
        let asked = self.waiting.lock().unwrap().remove(&to).filter(|(_, since)| since.elapsed() < SOON);
        let (Some((lang, _)), Some(link)) = (asked, self.link_in(text)) else {
            tracing::warn!("a mail of the sign-in service was not expected");
            return false;
        };
        self.post.send(sign_in_letter(to, &lang, link)).await.is_ok()
    }

    fn link_in<'a>(&self, text: &'a str) -> Option<&'a str> {
        let link = text.split_whitespace().find(|word| word.starts_with(&self.page))?;
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.=&%~".contains(&byte);
        link[self.page.len()..].bytes().all(plain).then_some(link)
    }

    async fn ask(&self, email: String, lang: Lang, attempt: Uuid) {
        let work = async {
            if self.open {
                self.service.welcome(&email).await?;
            }
            {
                let mut waiting = self.waiting.lock().unwrap();
                waiting.retain(|_, (_, since)| since.elapsed() < SOON);
                waiting.insert(email.clone(), (lang, Instant::now()));
            }
            self.service.send_link(&email, attempt).await
        };
        if let Err(what) = work.await {
            tracing::warn!(what, "no link to sign in could be made");
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wish {
    email: String,
    lang: Lang,
}

pub fn router<M: Post>(links: Arc<Links<M>>) -> Router {
    Router::new().route("/signin/link", get(about::<M>).post(ask::<M>)).layer(DefaultBodyLimit::max(4 * 1024)).with_state(links)
}

/// That links can be sent at all, and whether to people without an account too.
async fn about<M: Post>(State(links): State<Arc<Links<M>>>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "open": links.open }))
}

async fn ask<M: Post>(State(links): State<Arc<Links<M>>>, headers: HeaderMap, Json(wish): Json<Wish>) -> Result<StatusCode, Failure> {
    let email = wish.email.trim().to_lowercase();
    // Without it the link would lead nowhere.
    let attempt = cookie(&headers, ATTEMPT).and_then(|value| value.parse().ok()).ok_or(Error::NotFound)?;
    if !valid_email(&email) {
        return Err(Error::Invalid.into());
    }
    links.senders.take(from(&headers))?;
    links.receivers.take(email.clone())?;
    links.all.take(()).inspect_err(|_| tracing::warn!("too many links to sign in for one day"))?;
    // The answer comes before the work, so neither it nor its time tells whether there is such an account.
    tokio::spawn(async move { links.ask(email, wish.lang, attempt).await });
    Ok(StatusCode::ACCEPTED)
}
