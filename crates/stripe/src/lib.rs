//! Stripe takes the money. It learns who pays, for which plan and for how many people, and nothing else.

use std::time::Duration;

use app::Error;
use app::billing::{Address, Cashier, State, Subscription};
use aws_lc_rs::hmac;
use chrono::{DateTime, Utc};
use domain::{Interval, Plan};
use futures_util::future::BoxFuture;
use reqwest::{Client, Method, StatusCode};
use serde::Deserialize;
use tokio::sync::OnceCell;

/// Fixed, so that the answers keep their shape.
const VERSION: &str = "2025-03-31.basil";
/// Marks what this server made there, so that it is found again after a restart.
const MARK: &str = "trinday-1";
const VAT: &str = "19";
/// How old a message may be, in seconds. Otherwise someone could send one they have seen again and again.
const MOST_AGE: i64 = 300;

pub struct Keys {
    secret: String,
    /// For the messages Stripe sends. Without it none are accepted.
    messages: Option<String>,
}
impl Keys {
    /// Real money only moves when the owner of the server says so in a second setting.
    pub fn new(secret: String, messages: Option<String>, live: bool) -> Result<Self, &'static str> {
        let test = ["sk_test_", "rk_test_"].iter().any(|start| secret.starts_with(start));
        let real = ["sk_live_", "rk_live_"].iter().any(|start| secret.starts_with(start));
        match (test, real) {
            (true, _) => Ok(Self { secret, messages }),
            (_, true) if live => Ok(Self { secret, messages }),
            (_, true) => Err("this Stripe key moves real money, which has to be switched on separately"),
            _ => Err("this is not a secret key of Stripe"),
        }
    }
}

pub struct Stripe {
    http: Client,
    base: String,
    keys: Keys,
    tax: OnceCell<String>,
    portal: OnceCell<String>,
}

type Form = Vec<(String, String)>;

#[derive(Deserialize)]
struct Thing {
    id: String,
}
#[derive(Deserialize)]
struct Page {
    url: String,
}
#[derive(Deserialize)]
struct List<T> {
    data: Vec<T>,
}
#[derive(Deserialize)]
struct Marked {
    id: String,
    #[serde(default)]
    metadata: std::collections::HashMap<String, String>,
}
#[derive(Deserialize)]
struct Problem {
    error: Details,
}
#[derive(Deserialize)]
struct Details {
    code: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
}
#[derive(Deserialize)]
struct Raw {
    id: String,
    status: String,
    #[serde(default)]
    cancel_at_period_end: bool,
    /// Someone can also set a day by hand in the dashboard.
    cancel_at: Option<i64>,
    items: List<Item>,
}
#[derive(Deserialize)]
struct Item {
    id: String,
    quantity: Option<i64>,
    current_period_start: i64,
    current_period_end: i64,
    price: Price,
}
#[derive(Deserialize)]
struct Price {
    recurring: Option<Recurring>,
}
#[derive(Deserialize)]
struct Recurring {
    interval: String,
}

enum Trouble {
    /// What was asked for does not exist there.
    Missing,
    Other,
}
impl From<Trouble> for Error {
    fn from(_: Trouble) -> Self {
        Self::Provider
    }
}

impl Raw {
    /// Nothing when it has ended or never began.
    fn read(self) -> Option<Subscription> {
        let state = match self.status.as_str() {
            "active" | "trialing" => State::Paid,
            "past_due" => State::Late,
            "unpaid" | "paused" => State::Unpaid,
            _ => return None,
        };
        let time = |seconds| DateTime::from_timestamp(seconds, 0);
        let item = self.items.data.into_iter().next()?;
        let end = self.cancel_at.map_or(item.current_period_end, |at| at.min(item.current_period_end));
        Some(Subscription {
            id: self.id,
            item: item.id,
            interval: if item.price.recurring.is_some_and(|every| every.interval == "year") { Interval::Year } else { Interval::Month },
            seats: item.quantity.unwrap_or(1),
            state,
            start: time(item.current_period_start)?,
            end: time(end)?,
            ending: self.cancel_at_period_end || self.cancel_at.is_some(),
        })
    }
}

fn form<const N: usize>(fields: [(&str, &str); N]) -> Form {
    fields.into_iter().map(|(name, value)| (name.to_owned(), value.to_owned())).collect()
}

/// What Stripe calls a price. The amount is part of it, so another price becomes another one there.
fn key(plan: Plan, interval: Interval) -> String {
    let (plan_name, every) = (name(plan).to_lowercase(), every(interval));
    format!("trinday_{plan_name}_{every}_{}", plan.cents(interval))
}
fn name(plan: Plan) -> &'static str {
    match plan {
        Plan::Personal => "Personal",
        Plan::Pro => "Pro",
        Plan::Team => "Team",
    }
}
fn every(interval: Interval) -> &'static str {
    match interval {
        Interval::Month => "month",
        Interval::Year => "year",
    }
}

impl Stripe {
    pub fn new(keys: Keys) -> Result<Self, reqwest::Error> {
        let http = Client::builder().timeout(Duration::from_secs(20)).redirect(reqwest::redirect::Policy::none()).build()?;
        Ok(Self { http, base: "https://api.stripe.com".into(), keys, tax: OnceCell::new(), portal: OnceCell::new() })
    }

    /// Only for a server on this computer that stands in for the real one.
    pub fn moved_to(self, base: &str) -> Option<Self> {
        let local = base.starts_with("http://127.0.0.1:");
        local.then(|| Self { base: base.trim_end_matches('/').to_owned(), ..self })
    }

    async fn ask<T: for<'a> Deserialize<'a>>(&self, method: Method, path: &str, fields: Form) -> Result<T, Trouble> {
        let request = self.http.request(method.clone(), format!("{}/v1/{path}", self.base)).bearer_auth(&self.keys.secret).header("Stripe-Version", VERSION);
        let request = if method == Method::GET { request.query(&fields) } else { request.form(&fields) };
        let answer = request.send().await.map_err(|_| {
            tracing::warn!("Stripe could not be reached");
            Trouble::Other
        })?;
        let status = answer.status();
        if status.is_success() {
            return answer.json().await.map_err(|_| {
                tracing::warn!("Stripe answered something unexpected");
                Trouble::Other
            });
        }
        // The message can quote what was sent, so only the names of the problem get into the log.
        let problem = answer.json::<Problem>().await.ok().map(|problem| problem.error);
        let (code, kind) = problem.map_or((None, None), |problem| (problem.code, problem.kind));
        if status == StatusCode::NOT_FOUND || code.as_deref() == Some("resource_missing") {
            return Err(Trouble::Missing);
        }
        tracing::warn!(status = status.as_u16(), code = code.unwrap_or_default(), kind = kind.unwrap_or_default(), "Stripe refused");
        Err(Trouble::Other)
    }

    /// The VAT that comes on top.
    async fn tax(&self) -> Result<&str, Trouble> {
        let find = async || {
            let all: List<Marked> = self.ask(Method::GET, "tax_rates", form([("active", "true"), ("limit", "100")])).await?;
            if let Some(known) = marked(all) {
                return Ok(known);
            }
            let fields = form([("display_name", "USt."), ("percentage", VAT), ("inclusive", "false"), ("country", "DE"), ("metadata[made_by]", MARK)]);
            Ok(self.ask::<Thing>(Method::POST, "tax_rates", fields).await?.id)
        };
        self.tax.get_or_try_init(find).await.map(String::as_str)
    }

    /// Cancelling is up to our own page, where people see what they lose.
    async fn portal_settings(&self) -> Result<&str, Trouble> {
        let find = async || {
            let all: List<Marked> = self.ask(Method::GET, "billing_portal/configurations", form([("active", "true"), ("limit", "100")])).await?;
            if let Some(known) = marked(all) {
                return Ok(known);
            }
            let fields = form([("features[invoice_history][enabled]", "true"), ("features[payment_method_update][enabled]", "true"), ("metadata[made_by]", MARK)]);
            Ok(self.ask::<Thing>(Method::POST, "billing_portal/configurations", fields).await?.id)
        };
        self.portal.get_or_try_init(find).await.map(String::as_str)
    }

    async fn price(&self, plan: Plan, interval: Interval) -> Result<String, Trouble> {
        let key = key(plan, interval);
        let known: List<Thing> = self.ask(Method::GET, "prices", form([("active", "true"), ("lookup_keys[]", &key)])).await?;
        if let Some(price) = known.data.into_iter().next() {
            return Ok(price.id);
        }
        let (amount, title) = (plan.cents(interval).to_string(), format!("Trinday {}", name(plan)));
        let fields = form([
            ("currency", "eur"),
            ("unit_amount", &amount),
            ("recurring[interval]", every(interval)),
            ("lookup_key", &key),
            ("tax_behavior", "exclusive"),
            ("product_data[name]", &title),
        ]);
        Ok(self.ask::<Thing>(Method::POST, "prices", fields).await?.id)
    }

    /// Otherwise someone could pay twice with two open pages.
    async fn close_pages(&self, customer: &str) -> Result<(), Trouble> {
        let open: List<Thing> = self.ask(Method::GET, "checkout/sessions", form([("customer", customer), ("status", "open"), ("limit", "100")])).await?;
        for page in open.data {
            self.ask::<Thing>(Method::POST, &format!("checkout/sessions/{}/expire", page.id), vec![]).await?;
        }
        Ok(())
    }

    async fn change(&self, subscription: &Subscription, fields: Form) -> Result<Subscription, Error> {
        let raw: Raw = self.ask(Method::POST, &format!("subscriptions/{}", subscription.id), fields).await?;
        raw.read().ok_or(Error::Stale)
    }

    fn check(&self, message: &[u8], signature: &str, now: DateTime<Utc>) -> Option<()> {
        let key = hmac::Key::new(hmac::HMAC_SHA256, self.keys.messages.as_ref()?.as_bytes());
        let parts = || signature.split(',').filter_map(|part| part.trim().split_once('='));
        let time = parts().find(|(name, _)| *name == "t")?.1;
        if (now.timestamp() - time.parse::<i64>().ok()?).abs() > MOST_AGE {
            return None;
        }
        let signed = [time.as_bytes(), b".", message].concat();
        // There are two while the secret is replaced.
        parts().filter(|(name, _)| *name == "v1").filter_map(|(_, hex)| bytes(hex)).any(|tag| hmac::verify(&key, &signed, &tag).is_ok()).then_some(())
    }
}

fn marked(all: List<Marked>) -> Option<String> {
    all.data.into_iter().find(|one| one.metadata.get("made_by").is_some_and(|by| by == MARK)).map(|one| one.id)
}

fn bytes(hex: &str) -> Option<Vec<u8>> {
    let whole = hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit());
    whole.then(|| (0..32).filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()).collect())
}

/// Ids get into paths.
fn is_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl Cashier for Stripe {
    fn customer<'a>(&'a self, known: Option<&'a str>, address: &'a Address) -> BoxFuture<'a, Result<String, Error>> {
        Box::pin(async move {
            let fields = form([
                ("name", address.company.expose()),
                ("email", address.email.expose()),
                ("address[line1]", address.street.expose()),
                ("address[postal_code]", address.postcode.expose()),
                ("address[city]", address.city.expose()),
                ("address[country]", "DE"),
                ("preferred_locales[]", "de"),
            ]);
            if let Some(known) = known {
                match self.ask::<Thing>(Method::POST, &format!("customers/{known}"), fields.clone()).await {
                    // Someone removed them in the dashboard.
                    Err(Trouble::Missing) => {}
                    other => return Ok(other?.id),
                }
            }
            Ok(self.ask::<Thing>(Method::POST, "customers", fields).await?.id)
        })
    }

    fn checkout<'a>(&'a self, customer: &'a str, plan: Plan, interval: Interval, seats: i64, back: &'a str) -> BoxFuture<'a, Result<String, Error>> {
        Box::pin(async move {
            self.close_pages(customer).await?;
            let (price, tax, seats) = (self.price(plan, interval).await?, self.tax().await?, seats.max(1).to_string());
            let away = back.split('?').next().unwrap_or(back);
            let fields = form([
                ("mode", "subscription"),
                ("customer", customer),
                ("line_items[0][price]", &price),
                ("line_items[0][quantity]", &seats),
                ("subscription_data[default_tax_rates][0]", tax),
                // New accounts have it on. Then Stripe would be the seller and not whoever runs this server.
                ("managed_payments[enabled]", "false"),
                ("success_url", back),
                ("cancel_url", away),
            ]);
            Ok(self.ask::<Page>(Method::POST, "checkout/sessions", fields).await?.url)
        })
    }

    fn portal<'a>(&'a self, customer: &'a str, back: &'a str) -> BoxFuture<'a, Result<String, Error>> {
        Box::pin(async move {
            let settings = self.portal_settings().await?;
            Ok(self.ask::<Page>(Method::POST, "billing_portal/sessions", form([("customer", customer), ("configuration", settings), ("return_url", back)])).await?.url)
        })
    }

    fn subscription<'a>(&'a self, customer: &'a str) -> BoxFuture<'a, Result<Option<Subscription>, Error>> {
        Box::pin(async move {
            match self.ask::<List<Raw>>(Method::GET, "subscriptions", form([("customer", customer), ("limit", "100")])).await {
                Ok(all) => Ok(all.data.into_iter().find_map(Raw::read)),
                Err(Trouble::Missing) => Ok(None),
                Err(other) => Err(other.into()),
            }
        })
    }

    fn set_seats<'a>(&'a self, subscription: &'a Subscription, seats: i64) -> BoxFuture<'a, Result<Subscription, Error>> {
        Box::pin(async move {
            let seats = seats.max(1).to_string();
            self.change(subscription, form([("items[0][id]", &subscription.item), ("items[0][quantity]", &seats), ("proration_behavior", "none")])).await
        })
    }

    fn set_ending<'a>(&'a self, subscription: &'a Subscription, ending: bool) -> BoxFuture<'a, Result<Subscription, Error>> {
        Box::pin(self.change(subscription, form([("cancel_at_period_end", if ending { "true" } else { "false" })])))
    }

    fn forget<'a>(&'a self, customer: &'a str) -> BoxFuture<'a, Result<(), Error>> {
        Box::pin(async move {
            match self.close_pages(customer).await {
                Ok(()) | Err(Trouble::Missing) => {}
                Err(other) => return Err(other.into()),
            }
            match self.ask::<Thing>(Method::DELETE, &format!("customers/{customer}"), vec![]).await {
                Ok(_) | Err(Trouble::Missing) => Ok(()),
                Err(other) => Err(other.into()),
            }
        })
    }

    fn heard(&self, message: &[u8], signature: &str) -> Result<Option<String>, Error> {
        #[derive(Deserialize)]
        struct Message {
            data: Data,
        }
        #[derive(Deserialize)]
        struct Data {
            object: Object,
        }
        #[derive(Deserialize)]
        struct Object {
            customer: Option<String>,
        }
        self.check(message, signature, Utc::now()).ok_or(Error::Refused)?;
        // Other kinds of messages can look different.
        Ok(serde_json::from_slice::<Message>(message).ok().and_then(|message| message.data.object.customer).filter(|id| is_id(id)))
    }
}
