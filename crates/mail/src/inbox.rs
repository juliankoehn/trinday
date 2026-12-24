//! Reads the mailbox that answers arrive in.

use std::fmt::Debug;
use std::sync::Arc;
use std::time::Duration;

use async_imap::Client;
use futures_util::TryStreamExt;
use mail_parser::MessageParser;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::crypto::aws_lc_rs;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::rustls::{ClientConfig, RootCertStore};

use crate::Fault;

/// More than any answer needs. The rest of a longer mail is not read.
const MOST_BYTES: u32 = 2_000_000;
const AT_ONCE: usize = 50;

/// What matters of a mail that came in.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Received {
    /// Its own id, when it has one.
    pub id: Option<String>,
    /// In lower case.
    pub from: String,
    /// The ids of the mails it answers or could not deliver, the newest first, without what follows the `@`.
    pub answers: Vec<String>,
    /// Written by a program.
    pub automatic: bool,
    /// A mail could finally not be delivered.
    pub bounce: bool,
    pub calendar: Option<String>,
    pub text: String,
}

/// What becomes of a mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Dealt with, so nobody needs it any more.
    Delete,
    /// Someone has to look at it.
    Keep,
    /// Comes again the next time.
    Again,
}

pub struct Inbox {
    host: String,
    port: u16,
    user: String,
    password: String,
    /// `None` for a server on this computer.
    tls: Option<(TlsConnector, ServerName<'static>)>,
}

impl Inbox {
    /// Encrypted from the first byte (port 993). `None` when the host is no name or this computer trusts nobody.
    pub fn new(host: &str, port: u16, user: String, password: String) -> Option<Self> {
        let mut roots = RootCertStore::empty();
        roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
        if roots.is_empty() {
            return None;
        }
        let config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider())).with_safe_default_protocol_versions().ok()?;
        let config = config.with_root_certificates(roots).with_no_client_auth();
        let name = ServerName::try_from(host.to_owned()).ok()?;
        Some(Self { host: host.into(), port, user, password, tls: Some((TlsConnector::from(Arc::new(config)), name)) })
    }

    /// Without encryption, so only for a server on this computer.
    pub fn local(port: u16, user: String, password: String) -> Self {
        Self { host: "127.0.0.1".into(), port, user, password, tls: None }
    }

    /// Shows every new mail once. `Refused` means that the mailbox does not open with this password.
    pub async fn read<V: Future<Output = Verdict> + Send>(&self, look: impl FnMut(Received) -> V + Send) -> Result<(), Fault> {
        let wait = Duration::from_secs(20);
        let stream = timeout(wait, TcpStream::connect((self.host.as_str(), self.port))).await.map_err(|_| Fault::Later)?.map_err(|_| Fault::Later)?;
        match &self.tls {
            Some((tls, name)) => {
                let stream = timeout(wait, tls.connect(name.clone(), stream)).await.map_err(|_| Fault::Later)?.map_err(|_| Fault::Later)?;
                self.visit(stream, look).await
            }
            None => self.visit(stream, look).await,
        }
    }

    async fn visit<T: AsyncRead + AsyncWrite + Unpin + Debug + Send, V: Future<Output = Verdict> + Send>(&self, stream: T, mut look: impl FnMut(Received) -> V + Send) -> Result<(), Fault> {
        let later = |_| Fault::Later;
        timeout(Duration::from_secs(300), async {
            let mut client = Client::new(stream);
            client.read_response().await.map_err(|_| Fault::Later)?.ok_or(Fault::Later)?;
            let mut session = client.login(&self.user, &self.password).await.map_err(|(error, _)| if matches!(error, async_imap::error::Error::No(_)) { Fault::Refused } else { Fault::Later })?;
            session.select("INBOX").await.map_err(later)?;
            let mut new: Vec<_> = session.uid_search("UNSEEN UNDELETED").await.map_err(later)?.into_iter().collect();
            new.sort_unstable();
            for uid in new.into_iter().take(AT_ONCE) {
                let uid = uid.to_string();
                let found: Vec<_> = session.uid_fetch(&uid, format!("(UID BODY.PEEK[]<0.{MOST_BYTES}>)")).await.map_err(later)?.try_collect().await.map_err(later)?;
                let Some(raw) = found.iter().find_map(|mail| mail.body()) else { continue };
                let flags = match look(read(raw)).await {
                    Verdict::Delete => "+FLAGS.SILENT (\\Seen \\Deleted)",
                    Verdict::Keep => "+FLAGS.SILENT (\\Seen)",
                    Verdict::Again => continue,
                };
                let _: Vec<_> = session.uid_store(&uid, flags).await.map_err(later)?.try_collect().await.map_err(later)?;
            }
            let _: Vec<_> = session.expunge().await.map_err(later)?.try_collect().await.map_err(later)?;
            let _ = session.logout().await;
            Ok(())
        })
        .await
        .map_err(|_| Fault::Later)?
    }
}

/// Never fails: from what nobody can read, nothing is known.
pub fn read(raw: &[u8]) -> Received {
    let Some(mail) = MessageParser::default().parse(raw) else { return Received::default() };
    let from = mail.from().and_then(|from| from.mailboxes().next()?.address().map(str::to_lowercase)).unwrap_or_default();
    let header = |name: &str| mail.headers().get(name.to_owned()).map(|header| String::from_utf8_lossy(header.raw_value()).trim().to_lowercase());
    let report = mail.is_content_type("multipart", "report");
    let whole = String::from_utf8_lossy(raw);
    let bounce = report && whole.to_lowercase().contains("\naction: failed");
    // The mail that did not arrive is inside, as a whole or only its head.
    let named = if report { whole.into_owned() } else { ["In-Reply-To", "References"].into_iter().filter_map(header).collect::<Vec<_>>().join(" ") };
    let mut answers = vec![];
    for id in named.split('<').skip(1).filter_map(|rest| rest.split('>').next()?.split_once('@')) {
        if id.0.len() <= 100 && !answers.iter().any(|known| known == id.0) {
            answers.push(id.0.to_owned());
        }
    }
    let calendar = mail.parts().filter(|part| part.is_content_type("text", "calendar") || part.is_content_type("application", "ics")).find_map(|part| String::from_utf8(part.decoded().into_owned()).ok());
    let automatic = report || header("Auto-Submitted").is_some_and(|value| !value.starts_with("no")) || header("X-Autoreply").is_some() || header("Precedence").is_some_and(|value| ["bulk", "junk", "auto_reply", "list"].contains(&value.as_str()));
    let id = mail.message_id().filter(|id| id.len() <= 250 && !id.contains('\0')).map(str::to_owned);
    Received { id, from, answers, automatic, bounce, calendar, text: mail.body_text(0).map(|text| text.into_owned()).unwrap_or_default() }
}
