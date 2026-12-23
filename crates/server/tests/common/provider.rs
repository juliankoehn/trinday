use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::{KeyPair, KeySize};
use aws_lc_rs::signature::{KeyPair as _, RSA_PKCS1_SHA256};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use server::OidcIdentity;
use tokio::net::TcpListener;

pub const AUDIENCE: &str = "https://calendar";

/// A sign-in service on this computer. Every code gets the tokens in `tokens`, if its verifier fits the challenge in `challenge`.
pub struct Provider {
    pub issuer: String,
    key: KeyPair,
    pub requests: Arc<AtomicUsize>,
    pub down: Arc<AtomicBool>,
    pub tokens: Arc<Mutex<Value>>,
    pub challenge: Arc<Mutex<String>>,
}

pub fn encode(value: &Value) -> String {
    URL_SAFE_NO_PAD.encode(value.to_string())
}
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

impl Provider {
    pub async fn start() -> Self {
        let key = KeyPair::generate(KeySize::Rsa2048).unwrap();
        let public = key.public_key();
        let (n, e) = (public.modulus().big_endian_without_leading_zero(), public.exponent().big_endian_without_leading_zero());
        let keys = json!({ "keys": [{ "kty": "RSA", "use": "sig", "alg": "RS256", "kid": "one", "n": URL_SAFE_NO_PAD.encode(n), "e": URL_SAFE_NO_PAD.encode(e) }] });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let found = json!({ "issuer": format!("{base}/"), "jwks_uri": format!("{base}/keys"), "authorization_endpoint": format!("{base}/authorize"), "token_endpoint": format!("{base}/token") });
        let (requests, down) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let (count, fails) = (requests.clone(), down.clone());
        let answer = move || async move {
            count.fetch_add(1, Ordering::Relaxed);
            if fails.load(Ordering::Relaxed) { Err(StatusCode::BAD_GATEWAY) } else { Ok(Json(keys)) }
        };
        let (tokens, challenge) = (Arc::new(Mutex::new(Value::Null)), Arc::new(Mutex::new(String::new())));
        let (give, expect) = (tokens.clone(), challenge.clone());
        let redeem = move |Form(form): Form<HashMap<String, String>>| async move {
            let fits = form.get("code_verifier").is_some_and(|verifier| URL_SAFE_NO_PAD.encode(digest(&SHA256, verifier.as_bytes())) == *expect.lock().unwrap());
            if fits { Ok(Json(give.lock().unwrap().clone())) } else { Err((StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid_grant" })))) }
        };
        let app = Router::new().route("/.well-known/openid-configuration", get(|| async move { Json(found) })).route("/keys", get(answer)).route("/token", post(redeem));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { issuer: format!("{base}/"), key, requests, down, tokens, challenge }
    }
    pub fn identity(&self) -> OidcIdentity {
        OidcIdentity::new(self.issuer.clone(), AUDIENCE).unwrap()
    }
    pub fn claims(&self) -> Value {
        json!({ "iss": self.issuer, "aud": [AUDIENCE, "other"], "sub": "auth0|1", "iat": now(), "exp": now() + 3600 })
    }
    pub fn sign(&self, header: Value, claims: &Value) -> String {
        let text = format!("{}.{}", encode(&header), encode(claims));
        let mut signature = vec![0; self.key.public_modulus_len()];
        self.key.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), text.as_bytes(), &mut signature).unwrap();
        format!("{text}.{}", URL_SAFE_NO_PAD.encode(signature))
    }
    pub fn token(&self, change: impl FnOnce(&mut Value)) -> String {
        let mut claims = self.claims();
        change(&mut claims);
        self.sign(json!({ "alg": "RS256", "kid": "one", "typ": "JWT" }), &claims)
    }
}
