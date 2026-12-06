use anyhow::{Context, Result, anyhow, bail};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;
use std::{fs, thread};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Toggle,
    Resync,
    Flip,
    Status,
    Quit,
    Start,
    Stop,
    Calibrate,
    CopyFen,
    Threat,
}

impl Command {
    pub fn parse(text: &str) -> Option<Command> {
        match text.trim().to_ascii_lowercase().as_str() {
            "toggle" | "t" => Some(Command::Toggle),
            "resync" | "r" => Some(Command::Resync),
            "flip" | "f" => Some(Command::Flip),
            "status" | "s" => Some(Command::Status),
            "quit" | "q" => Some(Command::Quit),
            "start" => Some(Command::Start),
            "stop" => Some(Command::Stop),
            "calibrate" | "c" => Some(Command::Calibrate),
            "copy-fen" | "fen" => Some(Command::CopyFen),
            "threat" => Some(Command::Threat),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Command::Toggle => "toggle",
            Command::Resync => "resync",
            Command::Flip => "flip",
            Command::Status => "status",
            Command::Quit => "quit",
            Command::Start => "start",
            Command::Stop => "stop",
            Command::Calibrate => "calibrate",
            Command::CopyFen => "copy-fen",
            Command::Threat => "threat",
        }
    }
}

pub fn socket_path() -> PathBuf {
    match dirs::runtime_dir() {
        Some(dir) => dir.join("chess-helper.sock"),
        None => std::env::temp_dir().join(format!(
            "chess-helper-{}.sock",
            std::env::var("USER").unwrap_or_else(|_| "user".to_string())
        )),
    }
}

pub fn send(command: Command) -> Result<String> {
    let path = socket_path();
    let mut stream = UnixStream::connect(&path).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => {
            anyhow!("chess-helper is not running; start it with `chess-helper run`")
        }
        _ => anyhow!("cannot reach chess-helper at {}: {e}", path.display()),
    })?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    writeln!(stream, "{}", command.name())?;
    let mut reply = String::new();
    BufReader::new(stream)
        .read_line(&mut reply)
        .context("no reply from chess-helper")?;
    Ok(reply.trim_end().to_string())
}

pub struct Server {
    path: PathBuf,
}

impl Server {
    pub fn start(handler: impl Fn(Command) -> String + Send + 'static) -> Result<Server> {
        let path = socket_path();
        if path.exists() {
            if UnixStream::connect(&path).is_ok() {
                bail!(
                    "chess-helper is already running (socket {}). Stop it with `chess-helper quit`",
                    path.display()
                );
            }
            fs::remove_file(&path)
                .with_context(|| format!("removing the stale socket {}", path.display()))?;
        }
        let listener = UnixListener::bind(&path)
            .with_context(|| format!("creating the control socket {}", path.display()))?;
        thread::Builder::new().name("ipc".into()).spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
                let mut line = String::new();
                if BufReader::new(&stream).read_line(&mut line).is_err() {
                    continue;
                }
                let reply = match Command::parse(&line) {
                    Some(command) => handler(command),
                    None => format!("error: unknown command {:?}", line.trim()),
                };
                writeln!(stream, "{reply}").ok();
            }
        })?;
        Ok(Server { path })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        fs::remove_file(&self.path).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_commands() {
        assert_eq!(Command::parse("toggle\n"), Some(Command::Toggle));
        assert_eq!(Command::parse(" Resync "), Some(Command::Resync));
        assert_eq!(Command::parse("q"), Some(Command::Quit));
        assert_eq!(Command::parse("dance"), None);
        for c in [
            Command::Toggle,
            Command::Resync,
            Command::Flip,
            Command::Status,
            Command::Quit,
            Command::Start,
            Command::Stop,
            Command::Calibrate,
            Command::CopyFen,
            Command::Threat,
        ] {
            assert_eq!(Command::parse(c.name()), Some(c));
        }
    }
}
