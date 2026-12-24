use std::sync::{Arc, Mutex};

use mail::{Fault, Mail, Mailer, receive};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

type Taken = Arc<Mutex<Vec<(String, String)>>>;

async fn letterbox(fine: bool) -> (u16, Taken) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (port, taken) = (listener.local_addr().unwrap().port(), Taken::default());
    let seen = taken.clone();
    tokio::spawn(receive(listener, move |to, mail| {
        seen.lock().unwrap().push((to, mail.text));
        async move { fine }
    }));
    (port, taken)
}
fn mail(text: &str) -> Mail {
    Mail { to: "Ada@example.com".into(), from: "x".into(), reply_to: None, id: "1".into(), subject: "s".into(), text: text.into(), html: String::new(), invite: None }
}

#[tokio::test]
async fn takes_a_mail_as_it_was_written() {
    let (port, taken) = letterbox(true).await;
    // Long lines and equals signs are written differently on the way.
    let text = format!("Öffne\n.punkt\nhttps://auth.example.com/x?a=1&b={}\n", "c".repeat(120));
    Mailer::local(port, "a@example.org").unwrap().send(mail(&text)).await.unwrap();
    let taken = taken.lock().unwrap();
    assert_eq!((taken[0].0.as_str(), taken[0].1.replace("\r\n", "\n")), ("ada@example.com", text));
}

#[tokio::test]
async fn says_when_it_could_not_be_passed_on() {
    let (port, _) = letterbox(false).await;
    assert_eq!(Mailer::local(port, "a@example.org").unwrap().send(mail("x")).await, Err(Fault::Later));
}

#[tokio::test]
async fn half_a_mail_or_nonsense_is_never_taken() {
    let (port, taken) = letterbox(true).await;
    let endless = format!("RCPT TO:<a@b.c>\r\nDATA\r\n{}", "x".repeat(300_000));
    for said in ["RCPT TO:<a@b.c>\r\nDATA\r\nhalf", "DATA\r\n\u{fc}\r\n.\r\n", "\u{fc}\u{fc}\u{fc}\r\n", &endless] {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let _ = stream.write_all(said.as_bytes()).await;
        let _ = stream.shutdown().await;
        let _ = stream.read_to_end(&mut vec![]).await;
    }
    assert!(taken.lock().unwrap().is_empty());
}
