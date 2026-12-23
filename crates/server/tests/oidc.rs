mod common;

use std::sync::atomic::Ordering;

use app::{Error, Identity};
use common::provider::{AUDIENCE, Provider, encode, now};
use serde_json::json;
use server::OidcIdentity;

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
