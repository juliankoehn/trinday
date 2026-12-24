//! Takes mail from another program on this computer, instead of a mail service.

use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

use crate::{Received, read};

const LONGEST: u64 = 256 * 1024;
const PATIENCE: Duration = Duration::from_secs(40);

/// Runs as long as the server does. `look` gets who a mail is for and says whether it was taken.
/// Whoever reaches the port can send, so `listener` belongs on this computer and `look` must not trust what it reads.
pub async fn receive<V: Future<Output = bool> + Send>(listener: TcpListener, look: impl Fn(String, Received) -> V + Clone + Send + Sync + 'static) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let look = look.clone();
                tokio::spawn(async move { timeout(PATIENCE, talk(stream, look)).await });
            }
            Err(_) => tokio::time::sleep(Duration::from_secs(1)).await,
        }
    }
}

/// As much of SMTP as one program needs that hands over a mail to one person.
async fn talk<V: Future<Output = bool>>(stream: TcpStream, look: impl Fn(String, Received) -> V) -> std::io::Result<()> {
    let (input, mut output) = stream.into_split();
    let mut lines = BufReader::new(input.take(LONGEST));
    output.write_all(b"220 ready\r\n").await?;
    let mut to = None;
    loop {
        let mut line = String::new();
        if lines.read_line(&mut line).await? == 0 {
            return Ok(());
        }
        let line = line.trim_end();
        let answer = match line.get(..4).unwrap_or(line).to_ascii_uppercase().as_str() {
            // Some programs do not go on without a way to give their password.
            "EHLO" => "250-ready\r\n250 AUTH PLAIN",
            "AUTH" => "235 fine",
            "RCPT" if to.is_some() => "452 one at a time",
            "RCPT" => {
                to = line.split_once('<').and_then(|(_, rest)| rest.split_once('>')).map(|(address, _)| address.to_lowercase());
                if to.is_some() { "250 ok" } else { "501 nobody" }
            }
            "DATA" if to.is_none() => "503 for whom",
            "DATA" => {
                output.write_all(b"354 go on\r\n").await?;
                let Some(mail) = body(&mut lines).await? else { return Ok(()) };
                if look(to.take().unwrap_or_default(), read(&mail)).await { "250 ok" } else { "451 not now" }
            }
            "RSET" => {
                to = None;
                "250 ok"
            }
            "HELO" | "MAIL" | "NOOP" => "250 ok",
            "QUIT" => return output.write_all(b"221 bye\r\n").await,
            _ => "502 no",
        };
        output.write_all(format!("{answer}\r\n").as_bytes()).await?;
    }
}

/// Up to the line with only a dot. `None` when it stops before, or is too long.
async fn body(lines: &mut (impl AsyncBufReadExt + Unpin)) -> std::io::Result<Option<Vec<u8>>> {
    let mut all = vec![];
    loop {
        let start = all.len();
        if lines.read_until(b'\n', &mut all).await? == 0 {
            return Ok(None);
        }
        match &all[start..] {
            b".\r\n" | b".\n" => {
                all.truncate(start);
                return Ok(Some(all));
            }
            // A dot in front of one that belongs to the text.
            [b'.', ..] => drop(all.remove(start)),
            _ => {}
        }
    }
}
