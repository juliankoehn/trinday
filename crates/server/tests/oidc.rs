use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use app::{Error, Identity};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::{KeyPair, KeySize};
use aws_lc_rs::signature::{KeyPair as _, RSA_PKCS1_SHA256};
use axum::http::StatusCode;
use axum::{Json, Router, routing::get};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use server::OidcIdentity;
use tokio::net::TcpListener;

const AUDIENCE: &str = "https://calendar";

struct Provider {
    issuer: String,
    key: KeyPair,
    requests: Arc<AtomicUsize>,
    down: Arc<AtomicBool>,
}

fn encode(value: &Value) -> String {
    URL_SAFE_NO_PAD.encode(value.to_string())
}
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

impl Provider {
    async fn start() -> Self {
        let key = KeyPair::generate(KeySize::Rsa2048).unwrap();
        let public = key.public_key();
        let (n, e) = (public.modulus().big_endian_without_leading_zero(), public.exponent().big_endian_without_leading_zero());
        let keys = json!({ "keys": [{ "kty": "RSA", "use": "sig", "alg": "RS256", "kid": "one", "n": URL_SAFE_NO_PAD.encode(n), "e": URL_SAFE_NO_PAD.encode(e) }] });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let found = json!({ "issuer": format!("{base}/"), "jwks_uri": format!("{base}/keys") });
        let (requests, down) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let (count, fails) = (requests.clone(), down.clone());
        let answer = move || async move {
            count.fetch_add(1, Ordering::Relaxed);
            if fails.load(Ordering::Relaxed) { Err(StatusCode::BAD_GATEWAY) } else { Ok(Json(keys)) }
        };
        let app = Router::new().route("/.well-known/openid-configuration", get(|| async move { Json(found) })).route("/keys", get(answer));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { issuer: format!("{base}/"), key, requests, down }
    }
    fn identity(&self) -> OidcIdentity {
        OidcIdentity::new(self.issuer.clone(), AUDIENCE).unwrap()
    }
    fn claims(&self) -> Value {
        json!({ "iss": self.issuer, "aud": [AUDIENCE, "other"], "sub": "auth0|1", "iat": now(), "exp": now() + 3600 })
    }
    fn sign(&self, header: Value, claims: &Value) -> String {
        let text = format!("{}.{}", encode(&header), encode(claims));
        let mut signature = vec![0; self.key.public_modulus_len()];
        self.key.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), text.as_bytes(), &mut signature).unwrap();
        format!("{text}.{}", URL_SAFE_NO_PAD.encode(signature))
    }
    fn token(&self, change: impl FnOnce(&mut Value)) -> String {
        let mut claims = self.claims();
        change(&mut claims);
        self.sign(json!({ "alg": "RS256", "kid": "one", "typ": "JWT" }), &claims)
    }
}

async fn refused(identity: &OidcIdentity, token: &str, why: &str) {
    assert!(matches!(identity.verify(token).await, Err(Error::Unauthenticated)), "{why}");
}

#[tokio::test]
async fn a_token_of_the_provider_names_its_user() {
    let provider = Provider::start().await;
    let identity = provider.identity();
    for _ in 0..3 {
        let login = identity.verify(&provider.token(|c| c["iat"] = json!(now() - 5))).await.unwrap();
        assert!((now() as i64 - 8..=now() as i64 - 4).contains(&login.issued_at));
        let subject = login.subject;
        assert_eq!((subject.issuer.as_str(), subject.subject.as_str()), (provider.issuer.as_str(), "auth0|1"));
    }
    assert_eq!(provider.requests.load(Ordering::Relaxed), 1, "the keys are kept");
}

#[tokio::test]
async fn every_other_token_is_refused() {
    let (provider, stranger) = (Provider::start().await, Provider::start().await);
    let identity = provider.identity();
    refused(&identity, &provider.token(|c| c["exp"] = json!(now() - 120)), "expired").await;
    refused(&identity, &provider.token(|c| c["nbf"] = json!(now() + 600)), "not valid yet").await;
    refused(&identity, &provider.token(|c| c["aud"] = json!("client-id")), "an id token, or one for another server").await;
    refused(&identity, &provider.token(|c| c["iss"] = json!("https://evil.example/")), "another issuer").await;
    refused(&identity, &provider.token(|c| c["sub"] = json!("")), "nobody").await;
    for name in ["exp", "aud", "iss", "sub", "iat"] {
        refused(&identity, &provider.token(|c| drop(c.as_object_mut().unwrap().remove(name))), name).await;
    }
    refused(&identity, &stranger.token(|c| c["iss"] = json!(provider.issuer)), "signed by someone else").await;
    let claims = provider.claims();
    refused(&identity, &format!("{}.{}.", encode(&json!({ "alg": "none", "kid": "one" })), encode(&claims)), "not signed").await;
    refused(&identity, &provider.sign(json!({ "alg": "HS256", "kid": "one" }), &claims), "another algorithm").await;
    refused(&identity, &provider.sign(json!({ "alg": "RS256" }), &claims), "no key id").await;
    let good = provider.token(|_| {});
    let parts: Vec<_> = good.split('.').collect();
    let changed = encode(&json!({ "iss": provider.issuer, "aud": AUDIENCE, "sub": "auth0|2", "iat": now(), "exp": now() + 3600 }));
    refused(&identity, &format!("{}.{changed}.{}", parts[0], parts[2]), "changed afterwards").await;
    for text in ["", "x", "a.b.c", "developer"] {
        refused(&identity, text, "no token").await;
    }
    assert!(identity.verify(&good).await.is_ok());
}

#[tokio::test]
async fn unknown_keys_do_not_flood_the_provider() {
    let provider = Provider::start().await;
    let identity = provider.identity();
    for n in 0..5 {
        let answer = identity.verify(&provider.sign(json!({ "alg": "RS256", "kid": format!("k{n}") }), &provider.claims())).await;
        // Only right after asking it is certain that the provider does not have the key.
        assert!(if n == 0 { matches!(answer, Err(Error::Unauthenticated)) } else { matches!(answer, Err(Error::Identity)) });
    }
    assert_eq!(provider.requests.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn without_the_provider_nobody_is_called_signed_out() {
    let provider = Provider::start().await;
    provider.down.store(true, Ordering::Relaxed);
    assert!(matches!(provider.identity().verify(&provider.token(|_| {})).await, Err(Error::Identity)));
}

#[test]
fn the_issuer_must_be_encrypted() {
    assert!(OidcIdentity::new("http://example.com/".into(), AUDIENCE).is_err());
}
