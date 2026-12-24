use mail::{Fault, Invite, Mail, Mailer};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

/// Takes one mail, answering `to` for the recipient. Returns everything the client said.
async fn server(to: &'static str) -> (u16, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let said = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let (read, mut write) = stream.into_split();
        let (mut lines, mut said, mut body) = (BufReader::new(read).lines(), String::new(), false);
        write.write_all(b"220 test\r\n").await.unwrap();
        while let Ok(Some(line)) = lines.next_line().await {
            said.push_str(&line);
            said.push('\n');
            let answer = match line.as_str() {
                "." if body => {
                    body = false;
                    "250 ok"
                }
                _ if body => continue,
                "DATA" => {
                    body = true;
                    "354 go on"
                }
                line if line.starts_with("RCPT") => to,
                "QUIT" => break,
                _ => "250 ok",
            };
            write.write_all(format!("{answer}\r\n").as_bytes()).await.unwrap();
        }
        said
    });
    (port, said)
}

fn mail() -> Mail {
    Mail {
        to: "gast@example.com".into(),
        from: "Ada\r\nBcc: other@example.com".into(),
        reply_to: Some("ada@example.com".into()),
        id: "0b1c.2".into(),
        subject: "Kennenlernen\r\nBcc: other@example.com".into(),
        text: "Hallo".into(),
        html: "<p>Hallo</p>".into(),
        invite: Some(Invite { method: "REQUEST", ics: "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nEND:VCALENDAR\r\n".into() }),
    }
}

#[tokio::test]
async fn sends_text_page_and_invitation() {
    let (port, said) = server("250 ok").await;
    let mailer = Mailer::local(port, "termine@example.org").unwrap();
    mailer.send(mail()).await.unwrap();
    drop(mailer);
    let said = said.await.unwrap();
    for part in ["MAIL FROM:<termine@example.org>", "RCPT TO:<gast@example.com>", "Reply-To: ada@example.com", "text/plain", "text/html", "method=REQUEST", "filename=\"invite.ics\"", "Message-ID: <0b1c.2@example.org>", "Auto-Submitted: auto-generated", "multipart/alternative"] {
        assert!(said.contains(part), "{part} is missing in\n{said}");
    }
    assert!(!said.lines().any(|line| line.starts_with("Bcc")), "{said}");
    assert_eq!(said.matches("RCPT").count(), 1);
}

#[tokio::test]
async fn tells_a_wrong_address_from_a_busy_service() {
    for (answer, fault) in [("550 no such user", Fault::Refused), ("550 5.1.1 unknown", Fault::Refused), ("451 later", Fault::Later), ("535 5.7.8 wrong password", Fault::Later), ("550 5.7.1 too many mails", Fault::Later), ("554 not now", Fault::Later)] {
        let (port, _said) = server(answer).await;
        assert_eq!(Mailer::local(port, "termine@example.org").unwrap().send(mail()).await, Err(fault));
    }
    let free = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
    assert_eq!(Mailer::local(free, "termine@example.org").unwrap().send(mail()).await, Err(Fault::Later));
}

#[tokio::test]
async fn never_sends_to_what_is_no_address() {
    let mailer = Mailer::local(1, "termine@example.org").unwrap();
    assert_eq!(mailer.send(Mail { to: "a@example.com, b@example.com".into(), ..mail() }).await, Err(Fault::Refused));
    assert!(Mailer::local(1, "nobody").is_none());
}
