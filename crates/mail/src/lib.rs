//! Sends mail through any SMTP service and reads the answers from any IMAP mailbox. Knows nothing about what they say.

mod inbox;
mod letterbox;

use std::fmt;
use std::time::Duration;

pub use inbox::{Inbox, Received, Verdict, read};
pub use letterbox::receive;

use lettre::message::header::{ContentType, Header, HeaderName, HeaderValue};
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

pub struct Mail {
    pub to: String,
    /// The name next to our own address.
    pub from: String,
    pub reply_to: Option<String>,
    /// Names the mail in answers. Our host comes behind it.
    pub id: String,
    pub subject: String,
    pub text: String,
    pub html: String,
    pub invite: Option<Invite>,
}

/// An iCalendar file that programs offer to put into the calendar.
pub struct Invite {
    /// `REQUEST` or `CANCEL`, the same as inside.
    pub method: &'static str,
    pub ics: String,
}

/// Never says who it was for or what the service answered, so it may be logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Will never work, for example because there is no such address.
    Refused,
    Later,
}
impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Refused => "the mail service refused it",
            Self::Later => "the mail service could not take it",
        })
    }
}
impl std::error::Error for Fault {}

pub struct Mailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Address,
}

impl Mailer {
    /// Always encrypted (STARTTLS). `None` when `from` is no address or the host is no name.
    pub fn new(host: &str, port: u16, user: String, password: String, from: &str) -> Option<Self> {
        let transport = AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host).ok()?.port(port).credentials(Credentials::new(user, password));
        Self::build(transport, from)
    }

    /// Without encryption, so only for a server on this computer.
    pub fn local(port: u16, from: &str) -> Option<Self> {
        Self::build(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous("127.0.0.1").port(port), from)
    }

    fn build(transport: lettre::transport::smtp::AsyncSmtpTransportBuilder, from: &str) -> Option<Self> {
        Some(Self { transport: transport.timeout(Some(Duration::from_secs(20))).build(), from: from.parse().ok()? })
    }

    pub async fn send(&self, mail: Mail) -> Result<(), Fault> {
        let message = self.message(mail).ok_or(Fault::Refused)?;
        match self.transport.send(message).await {
            Ok(_) => Ok(()),
            Err(error) if concerns_receiver(&error) => Err(Fault::Refused),
            Err(_) => Err(Fault::Later),
        }
    }

    fn message(&self, mail: Mail) -> Option<Message> {
        let mut message = Message::builder()
            .from(Mailbox::new(Some(line(&mail.from)), self.from.clone()))
            .to(Mailbox::new(None, mail.to.parse().ok()?))
            .message_id(Some(format!("<{}@{}>", mail.id, self.from.domain())))
            .header(Automatic)
            .subject(line(&mail.subject));
        if let Some(address) = mail.reply_to {
            message = message.reply_to(Mailbox::new(None, address.parse().ok()?));
        }
        let mut same = MultiPart::alternative().singlepart(SinglePart::plain(mail.text)).singlepart(SinglePart::html(mail.html));
        let Some(Invite { method, ics }) = mail.invite else { return message.multipart(same).ok() };
        // Gmail and Outlook read the part, others only show the attached file.
        let kind = ContentType::parse(&format!("text/calendar; charset=utf-8; method={method}")).ok()?;
        same = same.singlepart(SinglePart::builder().header(kind).body(ics.clone()));
        let file = Attachment::new("invite.ics".into()).body(ics, ContentType::parse("application/ics").ok()?);
        message.multipart(MultiPart::mixed().multipart(same).singlepart(file)).ok()
    }
}

/// Other refusals, such as a wrong password or too many mails, are ours, and the same mail can go out later.
fn concerns_receiver(error: &lettre::transport::smtp::Error) -> bool {
    let code = error.status().map(|code| code.to_string());
    // 5.7 is about who sends (RFC 3463).
    matches!(code.as_deref(), Some("550" | "551" | "553")) && !error.to_string().contains(" 5.7.")
}

/// Keeps notes of absence away.
#[derive(Clone)]
struct Automatic;
impl Header for Automatic {
    fn name() -> HeaderName {
        HeaderName::new_from_ascii_str("Auto-Submitted")
    }
    fn parse(_: &str) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Self)
    }
    fn display(&self) -> HeaderValue {
        HeaderValue::new(Self::name(), "auto-generated".to_owned())
    }
}

/// People choose these texts, so nothing in them may start another header.
fn line(text: &str) -> String {
    text.split(char::is_control).collect::<Vec<_>>().join(" ").trim().to_owned()
}
