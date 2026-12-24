//! Connects the mail about bookings with a real mail service.

use std::sync::Arc;
use std::time::Duration;

use app::post::{Incoming, Letter, Post, Unsent};
use app::sync::Provider;
use app::{Identity, Service, Store};
use mail::{Fault, Inbox, Invite, Mail, Mailer, Received, Verdict};

pub struct Postman {
    mailer: Mailer,
    address: String,
}
impl Postman {
    pub fn new(mailer: Mailer, address: String) -> Self {
        Self { mailer, address }
    }
}

impl Post for Postman {
    fn address(&self) -> &str {
        &self.address
    }
    async fn send(&self, letter: Letter) -> Result<(), Unsent> {
        let Letter { to, from, reply_to, id, subject, text, html, invite } = letter;
        let invite = invite.map(|(method, ics)| Invite { method, ics });
        self.mailer.send(Mail { to, from, reply_to, id, subject, text, html, invite }).await.map_err(|fault| {
            tracing::warn!(%fault, "a mail did not go out");
            if fault == Fault::Refused { Unsent::Refused } else { Unsent::Later }
        })
    }
}

fn incoming(mail: Received) -> Incoming {
    // Ours begin with the id of the booking.
    let about = mail.answers.iter().filter_map(|id| id.get(..36)?.parse().ok()).collect();
    Incoming { from: mail.from, about, automatic: mail.automatic, bounce: mail.bounce, calendar: mail.calendar, text: mail.text }
}

/// Looks into the mailbox once.
pub async fn collect<I: Identity, S: Store, P: Provider>(service: &Service<I, S, P>, post: &impl Post, inbox: &Inbox) -> Result<(), Fault> {
    inbox
        .read(|mail| async move {
            match service.receive(post, incoming(mail)).await {
            Ok(true) => Verdict::Delete,
            Ok(false) => Verdict::Keep,
            Err(error) => {
                tracing::warn!(%error, "an answer has to wait");
                Verdict::Again
            }
            }
        })
        .await
}

/// Runs as long as the server does.
pub async fn collect_forever<I: Identity, S: Store, P: Provider>(service: Arc<Service<I, S, P>>, post: Arc<impl Post>, inbox: Inbox) {
    let mut wrong = 0;
    loop {
        let pause = match collect(&service, &*post, &inbox).await {
            Ok(()) => {
                wrong = 0;
                20
            }
            Err(fault) => {
                wrong += 1;
                tracing::warn!(%fault, "the mailbox could not be read");
                // Asking on and on with a wrong password gets us locked out.
                if fault == Fault::Refused { 900 } else { 60 * wrong.min(10) }
            }
        };
        tokio::time::sleep(Duration::from_secs(pause)).await;
    }
}
