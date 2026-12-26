//! Trying, buying and ending a plan. A personal workspace buys Pro for one person, a team buys Team for everyone in it.
//! The payment service knows what is true. Here is only a copy, so that no check has to wait for it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use domain::{Interval, Plan, Text};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::sync::Provider;
use crate::ending::Term;
use crate::team::Role;
use crate::{Access, Error, Identity, Service, Store};

pub const TRIAL_DAYS: i32 = 14;
/// After a payment failed, counted from the start of the first unpaid period.
const GRACE: TimeDelta = TimeDelta::days(14);
/// The next period starts here once the payment service says so, which can take a while.
const LEEWAY: TimeDelta = TimeDelta::days(3);

/// Whose plan it is about. Only the permission checks of the service and the list of what is due make one.
#[derive(Debug, Clone, Copy)]
pub struct Payer {
    user_id: Uuid,
    workspace_id: Uuid,
}
impl Payer {
    /// Nobody in particular while the server compares by itself.
    pub fn user_id(&self) -> Uuid {
        self.user_id
    }
    pub fn workspace_id(&self) -> Uuid {
        self.workspace_id
    }
}

/// For the invoice. It goes on to the payment service and is not kept here.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Address {
    pub company: Text,
    pub street: Text,
    pub postcode: Text,
    pub city: Text,
    pub email: Text,
}
impl Address {
    fn is_valid(&self) -> bool {
        let fine = |text: &Text, most: usize| {
            let text = text.expose();
            text.trim() == text && (1..=most).contains(&text.chars().count()) && !text.chars().any(char::is_control)
        };
        // Only Germany for now, so the VAT is always the same.
        let postcode = self.postcode.expose();
        let german = postcode.len() == 5 && postcode.bytes().all(|b| b.is_ascii_digit());
        fine(&self.company, 150) && fine(&self.street, 150) && fine(&self.city, 100) && german && domain::valid_email(self.email.expose())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Paid,
    /// The last payment failed, and another attempt follows.
    Late,
    /// All attempts failed.
    Unpaid,
}

/// As the payment service has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subscription {
    pub id: String,
    /// The line with the seats.
    pub item: String,
    pub interval: Interval,
    pub seats: i64,
    pub state: State,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    /// Ends with the period instead of going on.
    pub ending: bool,
}
impl Subscription {
    /// `late_since`: when payments began to fail, as far as that was known before.
    pub fn good_until(&self, late_since: Option<DateTime<Utc>>) -> Option<DateTime<Utc>> {
        match self.state {
            State::Paid if self.ending => Some(self.end),
            State::Paid => Some(self.end + LEEWAY),
            State::Late => Some(late_since.unwrap_or(self.start) + GRACE),
            State::Unpaid => None,
        }
    }
    /// Whether the seats have to change for this many people.
    fn wants(&self, people: i64) -> bool {
        self.seats != people && self.state != State::Unpaid
    }
}

/// The service that takes the money. `Provider` means that it cannot be reached.
pub trait Cashier: Send + Sync + 'static {
    /// Makes the customer, or gives a known one another address.
    fn customer<'a>(&'a self, known: Option<&'a str>, address: &'a Address) -> BoxFuture<'a, Result<String, Error>>;
    /// Where the customer pays. An earlier page of theirs stops working.
    fn checkout<'a>(&'a self, customer: &'a str, plan: Plan, interval: Interval, seats: i64, back: &'a str) -> BoxFuture<'a, Result<String, Error>>;
    /// Where the customer finds invoices and changes how they pay.
    fn portal<'a>(&'a self, customer: &'a str, back: &'a str) -> BoxFuture<'a, Result<String, Error>>;
    /// The one that has not ended.
    fn subscription<'a>(&'a self, customer: &'a str) -> BoxFuture<'a, Result<Option<Subscription>, Error>>;
    /// Counts from the next payment.
    fn set_seats<'a>(&'a self, subscription: &'a Subscription, seats: i64) -> BoxFuture<'a, Result<Subscription, Error>>;
    fn set_ending<'a>(&'a self, subscription: &'a Subscription, ending: bool) -> BoxFuture<'a, Result<Subscription, Error>>;
    /// Removes the customer and ends at once what they pay for. Someone already gone counts as removed.
    fn forget<'a>(&'a self, customer: &'a str) -> BoxFuture<'a, Result<(), Error>>;
    /// The customer a message is about. `Refused` when it is not from the payment service.
    fn heard(&self, message: &[u8], signature: &str) -> Result<Option<String>, Error>;
}

pub(crate) struct Till {
    cashier: Arc<dyn Cashier>,
    /// The address of the web app, where people come back to.
    site: String,
}

/// What is kept about a payer.
#[derive(Debug, Clone)]
pub struct Account {
    pub team: bool,
    /// What they may use right now, without the teams they are in.
    pub plan: Plan,
    /// Given by the owner of the server, so there is nothing to buy.
    pub given: bool,
    pub trial_until: Option<DateTime<Utc>>,
    /// Whether whoever asks has tried a plan before.
    pub tried: bool,
    pub customer: Option<String>,
    pub bought: Option<Bought>,
    pub people: i64,
}
impl Account {
    fn sells(&self) -> Plan {
        if self.team { Plan::Team } else { Plan::Pro }
    }
    fn can_try(&self) -> bool {
        self.plan == Plan::Personal && self.trial_until.is_none() && !self.tried && self.bought.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Bought {
    pub interval: Interval,
    pub seats: i64,
    pub until: DateTime<Utc>,
    pub ending: bool,
    pub failed: bool,
}

/// What is due for one workspace.
pub struct Due {
    pub workspace: Uuid,
    pub jobs: Vec<i64>,
    pub failures: i32,
}

pub trait BillingStore: Send + Sync + 'static {
    /// The plan of the team itself. What guests can do depends on it too.
    fn team_term(&self, team: Uuid) -> impl Future<Output = Result<Term, Error>> + Send;
    /// Nothing when the workspace is gone.
    fn account(&self, payer: Payer) -> impl Future<Output = Result<Option<Account>, Error>> + Send;
    /// Fails with `Stale` when the user or the workspace has tried a plan before.
    fn start_trial(&self, payer: Payer, days: i32) -> impl Future<Output = Result<(), Error>> + Send;
    fn keep_customer(&self, payer: Payer, customer: &str) -> impl Future<Output = Result<(), Error>> + Send;
    /// Someone may pay now. Looks a few times, in case no message comes.
    fn expect_payment(&self, payer: Payer) -> impl Future<Output = Result<(), Error>> + Send;
    /// Replaces what was known. `again` is when to compare next.
    fn keep_subscription(&self, payer: Payer, subscription: Option<&Subscription>, again: Option<DateTime<Utc>>) -> impl Future<Output = Result<(), Error>> + Send;
    /// Something changed for this customer. Says whether anyone here is that.
    fn compare_customer(&self, customer: &str) -> impl Future<Output = Result<bool, Error>> + Send;
    fn billing_due(&self, most: i64) -> impl Future<Output = Result<Vec<Due>, Error>> + Send;
    /// With a pause they come again.
    fn billing_done(&self, due: &Due, pause: Option<Duration>) -> impl Future<Output = Result<(), Error>> + Send;
    /// Customers to forget, with how often that failed.
    fn customers_to_forget(&self, most: i64) -> impl Future<Output = Result<Vec<(String, i32)>, Error>> + Send;
    /// Someone the payment service knows and nobody here does.
    fn forget_later(&self, customer: &str) -> impl Future<Output = Result<(), Error>> + Send;
    fn customer_forgotten(&self, customer: &str, pause: Option<Duration>) -> impl Future<Output = Result<(), Error>> + Send;
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Command {
    /// Without paying, for some days.
    Try {},
    /// `business`: whoever orders says that they do it for a business.
    Buy { interval: Interval, address: Address, business: bool },
    /// Invoices and the way of paying.
    Manage {},
    Cancel {},
    Resume {},
    /// After coming back from the payment service.
    Refresh {},
}

#[derive(Debug, Serialize)]
pub struct Price {
    pub month: u32,
    pub year: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    /// What can be bought here.
    pub offer: Plan,
    pub plan: Plan,
    pub given: bool,
    /// Only while it lasts.
    pub trial: Option<DateTime<Utc>>,
    pub trial_over: bool,
    pub can_try: bool,
    /// Whether this server takes money at all.
    pub sells: bool,
    /// Links to what applies to a purchase, by language.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub terms: BTreeMap<String, String>,
    /// In cents without VAT, for each person.
    pub price: Price,
    pub people: i64,
    pub bought: Option<Bought>,
    /// Whether there may be invoices, also of a plan that has ended.
    pub invoices: bool,
    /// Where to go on, for whoever wants to pay or see invoices.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// From a minute to about four hours.
fn pause(failures: i32) -> Duration {
    Duration::from_secs(60 << failures.clamp(0, 8))
}

impl<I: Identity, S: Store, P: Provider> Service<I, S, P> {
    /// Sells plans. `site` is the address of the web app.
    pub fn with_cashier(self, cashier: Arc<dyn Cashier>, site: &str) -> Self {
        Self { till: Some(Till { cashier, site: site.trim_end_matches('/').to_owned() }), ..self }
    }

    pub async fn billing(&self, token: &str, workspace: Uuid, team: Option<Uuid>) -> Result<View, Error> {
        let payer = self.payer(self.authorize(token, workspace).await?, team).await?;
        self.view(payer, None).await
    }

    pub async fn manage_billing(&self, token: &str, workspace: Uuid, team: Option<Uuid>, command: Command) -> Result<View, Error> {
        let access = self.authorize(token, workspace).await?;
        self.paying.take(access.user_id)?;
        let payer = self.payer(access, team).await?;
        if matches!(&command, Command::Buy { address, business, .. } if !business || !address.is_valid()) {
            return Err(Error::Invalid);
        }
        if let Command::Try {} = command {
            let account = self.store.account(payer).await?.ok_or(Error::NotFound)?;
            if !account.can_try() {
                return Err(Error::Stale);
            }
            self.store.start_trial(payer, TRIAL_DAYS).await?;
            return self.view(payer, None).await;
        }
        let till = self.till.as_ref().ok_or(Error::NotFound)?;
        let _turn = self.billing.lock().await;
        let live = self.compare(till, payer).await?;
        let account = self.store.account(payer).await?.ok_or(Error::NotFound)?;
        // The same for everyone. The payment service must not learn the id of a team, so the web app remembers that.
        let back = format!("{}/settings/plan", till.site);
        let mut url = None;
        match (command, live) {
            (Command::Buy { .. }, Some(_)) => return Err(Error::Stale),
            (Command::Buy { .. }, None) if account.given => return Err(Error::Stale),
            (Command::Buy { interval, address, .. }, None) => {
                let customer = till.cashier.customer(account.customer.as_deref(), &address).await?;
                if account.customer.as_ref() != Some(&customer)
                    && let Err(error) = self.store.keep_customer(payer, &customer).await
                {
                    // The account may have gone meanwhile. Then nobody else would ever remove them there.
                    if till.cashier.forget(&customer).await.is_err() {
                        self.store.forget_later(&customer).await?;
                    }
                    return Err(error);
                }
                self.store.expect_payment(payer).await?;
                url = Some(till.cashier.checkout(&customer, account.sells(), interval, account.people, &format!("{back}?paid")).await?);
            }
            (Command::Manage {}, _) => url = Some(till.cashier.portal(account.customer.as_deref().ok_or(Error::NotFound)?, &format!("{back}?back")).await?),
            (Command::Cancel {}, Some(live)) => self.keep(payer, account.people, Some(till.cashier.set_ending(&live, true).await?)).await?,
            (Command::Resume {}, Some(live)) => self.keep(payer, account.people, Some(till.cashier.set_ending(&live, false).await?)).await?,
            (Command::Cancel {} | Command::Resume {}, None) => return Err(Error::Stale),
            (Command::Refresh {} | Command::Try {}, _) => {}
        }
        self.view(payer, url).await
    }

    /// Something the payment service sent. It only says where to look, so a repeated or late one changes nothing.
    pub async fn heard_of_payment(&self, message: &[u8], signature: &str) -> Result<(), Error> {
        let till = self.till.as_ref().ok_or(Error::NotFound)?;
        if let Some(customer) = till.cashier.heard(message, signature)?
            && self.store.compare_customer(&customer).await?
        {
            self.settling.notify_one();
        }
        Ok(())
    }

    pub async fn settle_forever(self: Arc<Self>) {
        loop {
            if let Err(error) = self.settle_due().await {
                tracing::warn!(%error, "comparing with the payment service failed");
            }
            if let Err(error) = self.end_due().await {
                tracing::warn!(%error, "plans that change could not be looked at");
            }
            _ = tokio::time::timeout(Duration::from_secs(60), self.settling.notified()).await;
        }
    }

    /// Compares everyone who is due, and ends what deleted accounts and teams pay for.
    pub async fn settle_due(&self) -> Result<(), Error> {
        let Some(till) = &self.till else { return Ok(()) };
        loop {
            let (due, gone) = (self.store.billing_due(20).await?, self.store.customers_to_forget(20).await?);
            if due.is_empty() && gone.is_empty() {
                return Ok(());
            }
            for due in due {
                let _turn = self.billing.lock().await;
                let done = self.compare(till, Payer { user_id: Uuid::nil(), workspace_id: due.workspace }).await;
                self.store.billing_done(&due, done.is_err().then(|| pause(due.failures))).await?;
            }
            for (customer, failures) in gone {
                let done = till.cashier.forget(&customer).await;
                self.store.customer_forgotten(&customer, done.is_err().then(|| pause(failures))).await?;
            }
        }
    }

    /// Only administrators decide what a team pays for.
    async fn payer(&self, access: Access, team: Option<Uuid>) -> Result<Payer, Error> {
        let workspace_id = match team {
            None => access.workspace_id,
            Some(team) => {
                let seat = self.seat(access, team).await?;
                if seat.role() != Role::Admin {
                    return Err(Error::Refused);
                }
                team
            }
        };
        if self.plans { Ok(Payer { user_id: access.user_id, workspace_id }) } else { Err(Error::NotFound) }
    }

    /// Takes over what the payment service says, and tells it how many people there are. Call it while holding `billing`.
    async fn compare(&self, till: &Till, payer: Payer) -> Result<Option<Subscription>, Error> {
        let Some(account) = self.store.account(payer).await? else { return Ok(None) };
        let Some(customer) = &account.customer else { return Ok(None) };
        let live = till.cashier.subscription(customer).await?;
        self.keep(payer, account.people, live.clone()).await?;
        // What someone has paid for counts even when the seats cannot be changed. They are tried again later.
        if let Some(there) = live.as_ref().filter(|there| there.wants(account.people))
            && let Ok(there) = till.cashier.set_seats(there, account.people).await
        {
            self.keep(payer, account.people, Some(there.clone())).await?;
            return Ok(Some(there));
        }
        Ok(live)
    }

    async fn keep(&self, payer: Payer, people: i64, live: Option<Subscription>) -> Result<(), Error> {
        // In case a message gets lost.
        let again = live.as_ref().map(|live| match live.state {
            _ if live.wants(people) => Utc::now() + TimeDelta::hours(1),
            State::Paid => (live.end + TimeDelta::hours(2)).max(Utc::now() + TimeDelta::days(1)),
            State::Late | State::Unpaid => Utc::now() + TimeDelta::days(1),
        });
        self.store.keep_subscription(payer, live.as_ref(), again).await?;
        let _ = self.changes.send((payer.workspace_id, Uuid::nil()));
        Ok(())
    }

    async fn view(&self, payer: Payer, url: Option<String>) -> Result<View, Error> {
        let account = self.store.account(payer).await?.ok_or(Error::NotFound)?;
        let (offer, now) = (account.sells(), Utc::now());
        Ok(View {
            offer,
            plan: account.plan,
            given: account.given,
            trial: account.trial_until.filter(|until| *until > now),
            trial_over: account.trial_until.is_some_and(|until| until <= now),
            can_try: account.can_try(),
            sells: self.till.is_some(),
            terms: self.terms.clone(),
            price: Price { month: offer.cents(Interval::Month), year: offer.cents(Interval::Year) },
            people: account.people,
            bought: account.bought,
            invoices: self.till.is_some() && account.customer.is_some(),
            url,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address() -> Address {
        Address { company: "Studio Nord".into(), street: "Hafenweg 1".into(), postcode: "20457".into(), city: "Hamburg".into(), email: "ada@example.com".into() }
    }

    #[test]
    fn paid_time_ends_at_the_right_moment() {
        let day = |day: i64| DateTime::UNIX_EPOCH + TimeDelta::days(day);
        let with = |state, ending| Subscription { id: "s".into(), item: "i".into(), interval: Interval::Month, seats: 1, state, start: day(0), end: day(30), ending }.good_until(None);
        assert_eq!(with(State::Paid, false), Some(day(33)));
        assert_eq!(with(State::Paid, true), Some(day(30)), "cancelled means no day more");
        assert_eq!(with(State::Late, false), Some(day(14)));
        assert_eq!(with(State::Unpaid, false), None);
        let next = Subscription { id: "s".into(), item: "i".into(), interval: Interval::Month, seats: 1, state: State::Late, start: day(30), end: day(60), ending: false };
        assert_eq!(next.good_until(Some(day(0))), Some(day(14)), "another unpaid period gives no more time");
    }

    #[test]
    fn invoices_need_a_whole_address_in_germany() {
        assert!(address().is_valid());
        for wrong in ["1234", "123456", "1234a", ""] {
            assert!(!Address { postcode: wrong.into(), ..address() }.is_valid(), "{wrong}");
        }
        assert!(!Address { company: "".into(), ..address() }.is_valid());
        assert!(!Address { street: "Weg 1\nZeile".into(), ..address() }.is_valid());
        assert!(!Address { email: "ada".into(), ..address() }.is_valid());
    }
}
