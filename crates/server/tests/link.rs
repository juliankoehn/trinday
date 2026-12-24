//! Signing in with a link by mail, with a stand-in for the sign-in service.
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::post::{Letter, Post, Unsent};
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use mail::{Mail, Mailer};
use serde_json::{Value, json};
use server::FerrisKey;
use server::link::{Links, router};
use tokio::net::TcpListener;
use tower::ServiceExt;

const ISSUER: &str = "https://auth.example.com/realms/trinday";
const ATTEMPT: &str = "0198c0de-0000-7000-8000-000000000001";

#[derive(Default, Clone)]
struct Sent(Arc<Mutex<Vec<Letter>>>);
impl Post for Sent {
    fn address(&self) -> &str {
        "termine@example.org"
    }
    async fn send(&self, letter: Letter) -> Result<(), Unsent> {
        self.0.lock().unwrap().push(letter);
        Ok(())
    }
}

struct Setup {
    api: Router,
    sent: Sent,
    /// What the sign-in service was asked.
    asked: Arc<Mutex<Vec<String>>>,
    /// Where it hands its mail over.
    port: u16,
}

/// It knows `ada@example.com` and writes `link` into its mail.
async fn setup(open: bool, link: &'static str) -> Setup {
    let letterbox = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = letterbox.local_addr().unwrap().port();
    let asked = Arc::new(Mutex::new(vec![]));
    let (users, links) = (asked.clone(), asked.clone());
    let service = Router::new()
        .route("/realms/trinday/protocol/openid-connect/token", post(async || Json(json!({ "access_token": "management" }))))
        .route("/realms/trinday/users", post(async move |headers: HeaderMap, Json(user): Json<Value>| {
            users.lock().unwrap().push(format!("{} {user}", headers["authorization"].to_str().unwrap()));
            if user["email"] == "ada@example.com" { StatusCode::BAD_REQUEST } else { StatusCode::OK }
        }))
        .route("/realms/trinday/login-actions/send-magic-link", post(async move |headers: HeaderMap, Json(wish): Json<Value>| {
            let to = wish["email"].as_str().unwrap().to_owned();
            let known = to == "ada@example.com" || links.lock().unwrap().iter().any(|asked: &String| asked.contains(&to));
            links.lock().unwrap().push(headers["cookie"].to_str().unwrap().to_owned());
            if known {
                hand_over(port, &to, link).await;
            }
            StatusCode::OK
        }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let realm = format!("http://{}/realms/trinday", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    let sent = Sent::default();
    let links = Arc::new(Links::new(FerrisKey::new(&realm, "client".into(), "right".into()).unwrap(), Arc::new(sent.clone()), ISSUER, open));
    tokio::spawn(links.clone().pass_on_forever(letterbox));
    Setup { api: router(links), sent, asked, port }
}

async fn hand_over(port: u16, to: &str, link: &str) -> bool {
    let mail = Mail { to: to.into(), from: "FerrisKey".into(), reply_to: None, id: "1".into(), subject: "Your magic link".into(), text: format!("Click:\n{link}\n\nThis link expires."), html: "<p></p>".into(), invite: None };
    Mailer::local(port, "a@example.org").unwrap().send(mail).await.is_ok()
}

impl Setup {
    async fn ask(&self, email: &str, lang: &str, from: &str) -> StatusCode {
        self.send(email, lang, from, &format!("FERRISKEY_SESSION={ATTEMPT}")).await
    }
    async fn send(&self, email: &str, lang: &str, from: &str, cookie: &str) -> StatusCode {
        let request = Request::post("/signin/link").header("content-type", "application/json").header("x-forwarded-for", from).header("cookie", cookie);
        self.api.clone().oneshot(request.body(Body::from(json!({ "email": email, "lang": lang }).to_string())).unwrap()).await.unwrap().status()
    }
    /// Once there are that many, or nothing more comes.
    async fn letters(&self, count: usize) -> std::sync::MutexGuard<'_, Vec<Letter>> {
        for _ in 0..40 {
            if count > 0 && self.sent.0.lock().unwrap().len() >= count {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.sent.0.lock().unwrap()
    }
}

const LINK: &str = "https://auth.example.com/realms/trinday/authentication/magic-link?token_id=0198&magic_token=aB-_9";

#[tokio::test]
async fn the_mail_is_ours_and_in_the_language_of_the_person() {
    let setup = setup(true, LINK).await;
    assert_eq!(setup.ask(" Ada@Example.com ", "de", "1.1.1.1").await, StatusCode::ACCEPTED);
    let letters = setup.letters(1).await;
    assert_eq!((letters.len(), letters[0].to.as_str(), letters[0].subject.as_str()), (1, "ada@example.com", "Bei Trinday anmelden"));
    assert!(letters[0].text.contains(LINK) && letters[0].html.contains("magic_token=aB-_9"));
    assert_eq!(setup.asked.lock().unwrap().last().unwrap(), &format!("FERRISKEY_SESSION={ATTEMPT}"));
}

#[tokio::test]
async fn whoever_is_new_gets_an_account_only_where_that_is_open() {
    let open = setup(true, LINK).await;
    assert_eq!(open.ask("new@example.com", "en", "1.1.1.1").await, StatusCode::ACCEPTED);
    assert_eq!(open.letters(1).await[0].subject, "Sign in to Trinday");
    assert_eq!(open.asked.lock().unwrap()[0], r#"Bearer management {"email":"new@example.com","email_verified":true,"username":"new@example.com"}"#);

    let closed = setup(false, LINK).await;
    for (setup, said) in [(&open, r#"{"open":true}"#), (&closed, r#"{"open":false}"#)] {
        let answer = setup.api.clone().oneshot(Request::get("/signin/link").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(axum::body::to_bytes(answer.into_body(), 100).await.unwrap(), said);
    }
    // The answer does not tell that there is no such account.
    assert_eq!(closed.ask("new@example.com", "en", "1.1.1.1").await, StatusCode::ACCEPTED);
    assert_eq!(closed.letters(0).await.len(), 0);
    assert_eq!(closed.ask("ada@example.com", "en", "1.1.1.1").await, StatusCode::ACCEPTED);
    assert_eq!(closed.letters(1).await.len(), 1);
    assert!(!closed.asked.lock().unwrap().iter().any(|asked| asked.contains("Bearer")));
}

#[tokio::test]
async fn nothing_goes_out_that_nobody_asked_for() {
    let other = setup(true, "https://evil.example.com/realms/trinday/authentication/magic-link?token_id=1").await;
    other.ask("ada@example.com", "de", "1.1.1.1").await;
    assert_eq!(other.letters(0).await.len(), 0);
    let setup = setup(true, LINK).await;
    assert!(!hand_over(setup.port, "ada@example.com", LINK).await);
    assert_eq!(setup.letters(0).await.len(), 0);
}

#[tokio::test]
async fn nobody_can_be_flooded() {
    let setup = setup(true, LINK).await;
    for _ in 0..3 {
        assert_eq!(setup.ask("ada@example.com", "de", "1.1.1.1").await, StatusCode::ACCEPTED);
    }
    assert_eq!(setup.ask("ADA@example.com", "de", "2.2.2.2").await, StatusCode::TOO_MANY_REQUESTS);
    for n in 0..7 {
        let _ = setup.ask(&format!("a{n}@example.com"), "de", "3.3.3.3").await;
    }
    for n in 7..10 {
        assert_eq!(setup.ask(&format!("a{n}@example.com"), "de", "3.3.3.3").await, StatusCode::ACCEPTED);
    }
    assert_eq!(setup.ask("b@example.com", "de", "3.3.3.3").await, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn only_in_the_middle_of_signing_in_and_with_an_address() {
    let setup = setup(true, LINK).await;
    for cookie in ["", "FERRISKEY_SESSION=x", "FERRISKEY_SESSION=1; other=2"] {
        assert_eq!(setup.send("ada@example.com", "de", "1.1.1.1", cookie).await, StatusCode::NOT_FOUND);
    }
    for nobody in ["", "ada", "a@b@c", "a b@c.de", "a@b.de\r\nBcc: x@y.z"] {
        assert_eq!(setup.ask(nobody, "de", "1.1.1.1").await, StatusCode::UNPROCESSABLE_ENTITY, "{nobody}");
    }
    assert!(setup.asked.lock().unwrap().is_empty());
}
