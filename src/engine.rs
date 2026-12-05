use crate::config::EngineConfig;
use anyhow::{Context, Result, anyhow, bail};
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Analysis {
    pub id: u64,
    pub lines: Vec<PvLine>,
    pub done: bool,
}

#[derive(Clone, Debug)]
pub enum EngineEvent {
    Analysis(Analysis),
    Failed(String),
}

enum Message {
    Analyze {
        id: u64,
        position: String,
        think_ms: u64,
    },
    Stop,
    NewGame,
    Line(String),
    Eof,
    Quit,
}

pub struct Engine {
    tx: Sender<Message>,
    worker: Option<thread::JoinHandle<()>>,
}

struct Process {
    child: Child,
    stdin: ChildStdin,
}

impl Process {
    fn send(&mut self, command: &str) -> io::Result<()> {
        writeln!(self.stdin, "{command}")?;
        self.stdin.flush()
    }
}

fn spawn_process(path: &str) -> Result<(Process, std::process::ChildStdout)> {
    let mut child = match Command::new(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(e) if e.kind() == io::ErrorKind::NotFound => bail!(
            "Stockfish was not found (tried `{path}`). Install it from the AUR with `yay -S stockfish`, or set engine.path in the config file"
        ),
        Err(e) => return Err(e).with_context(|| format!("failed to start Stockfish (`{path}`)")),
    };
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| anyhow!("no stdin for Stockfish"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow!("no stdout for Stockfish"))?;
    Ok((Process { child, stdin }, stdout))
}

fn wait_for(rx: &Receiver<Message>, prefix: &str, timeout: Duration) -> Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(Message::Line(line)) if line.starts_with(prefix) => return Ok(()),
            Ok(Message::Line(_)) => {}
            Ok(Message::Eof) => bail!("Stockfish exited during startup"),
            Ok(_) => {}
            Err(_) => bail!("Stockfish did not answer `{prefix}` in time"),
        }
    }
}

impl Engine {
    pub fn start(
        config: &EngineConfig,
        on_event: impl Fn(EngineEvent) + Send + 'static,
    ) -> Result<Engine> {
        let (mut process, stdout) = spawn_process(&config.path)?;
        let (tx, rx) = mpsc::channel();
        let reader_tx = tx.clone();
        thread::Builder::new()
            .name("stockfish-reader".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    match line {
                        Ok(line) => {
                            if reader_tx.send(Message::Line(line)).is_err() {
                                return;
                            }
                        }
                        Err(_) => break,
                    }
                }
                reader_tx.send(Message::Eof).ok();
            })?;
        process.send("uci")?;
        wait_for(&rx, "uciok", Duration::from_secs(10))
            .context("Stockfish did not start correctly")?;
        process.send(&format!(
            "setoption name Threads value {}",
            config.effective_threads().max(1)
        ))?;
        process.send(&format!(
            "setoption name Hash value {}",
            config.effective_hash_mb().max(1)
        ))?;
        process.send(&format!(
            "setoption name MultiPV value {}",
            config.multipv.max(1)
        ))?;
        process.send("ucinewgame")?;
        process.send("isready")?;
        wait_for(&rx, "readyok", Duration::from_secs(10))
            .context("Stockfish did not become ready")?;
        let worker = thread::Builder::new()
            .name("stockfish".into())
            .spawn(move || worker(process, rx, on_event))?;
        Ok(Engine {
            tx,
            worker: Some(worker),
        })
    }

    pub fn analyze(&self, id: u64, position: String, think_ms: u64) {
        self.tx
            .send(Message::Analyze {
                id,
                position,
                think_ms,
            })
            .ok();
    }

    pub fn stop(&self) {
        self.tx.send(Message::Stop).ok();
    }

    pub fn new_game(&self) {
        self.tx.send(Message::NewGame).ok();
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.tx.send(Message::Quit).ok();
        if let Some(worker) = self.worker.take() {
            worker.join().ok();
        }
    }
}

struct Search {
    id: u64,
    lines: Vec<PvLine>,
    stopping: bool,
    last_emit: Instant,
}

fn worker(mut process: Process, rx: Receiver<Message>, on_event: impl Fn(EngineEvent)) {
    let mut search: Option<Search> = None;
    let mut queued: Option<(u64, String, u64)> = None;
    let mut new_game = false;
    let fail = |e: &dyn std::fmt::Display| on_event(EngineEvent::Failed(format!("Stockfish: {e}")));
    loop {
        let message = match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(message) => message,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        match message {
            Message::Analyze {
                id,
                position,
                think_ms,
            } => {
                queued = Some((id, position, think_ms));
                if let Some(s) = &mut search {
                    if !s.stopping {
                        s.stopping = true;
                        if let Err(e) = process.send("stop") {
                            fail(&e);
                            break;
                        }
                    }
                    continue;
                }
            }
            Message::Stop => {
                queued = None;
                if let Some(s) = &mut search
                    && !s.stopping
                {
                    s.stopping = true;
                    if let Err(e) = process.send("stop") {
                        fail(&e);
                        break;
                    }
                }
                continue;
            }
            Message::NewGame => {
                new_game = true;
                continue;
            }
            Message::Line(line) => {
                if let Some(best) = parse_bestmove(&line) {
                    if let Some(s) = search.take()
                        && !s.stopping
                    {
                        let lines = if best.is_some() { s.lines } else { Vec::new() };
                        on_event(EngineEvent::Analysis(Analysis {
                            id: s.id,
                            lines,
                            done: true,
                        }));
                    }
                } else if let Some(info) = parse_info(&line)
                    && let Some(s) = &mut search
                    && !s.stopping
                {
                    let index = info.multipv.saturating_sub(1) as usize;
                    if s.lines.len() <= index {
                        s.lines.resize(index + 1, info.clone());
                    }
                    s.lines[index] = info;
                    if s.last_emit.elapsed() > Duration::from_millis(250) {
                        s.last_emit = Instant::now();
                        on_event(EngineEvent::Analysis(Analysis {
                            id: s.id,
                            lines: s.lines.clone(),
                            done: false,
                        }));
                    }
                }
                if search.is_some() {
                    continue;
                }
            }
            Message::Eof => {
                fail(&"the engine process exited");
                break;
            }
            Message::Quit => break,
        }
        if search.is_none()
            && let Some((id, position, think_ms)) = queued.take()
        {
            let mut commands = Vec::new();
            if new_game {
                new_game = false;
                commands.push("ucinewgame".to_string());
            }
            commands.push(position);
            commands.push(format!("go movetime {}", think_ms.max(10)));
            if let Err(e) = commands.iter().try_for_each(|c| process.send(c)) {
                fail(&e);
                break;
            }
            search = Some(Search {
                id,
                lines: Vec::new(),
                stopping: false,
                last_emit: Instant::now(),
            });
        }
    }
    process.send("quit").ok();
    let deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < deadline {
        if let Ok(Some(_)) = process.child.try_wait() {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    process.child.kill().ok();
    process.child.wait().ok();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Score {
    Cp(i32),
    Mate(i32),
}

impl Score {
    pub fn label(self) -> String {
        match self {
            Score::Cp(cp) => format!("{:+.1}", cp as f64 / 100.0),
            Score::Mate(n) if n > 0 => format!("M{n}"),
            Score::Mate(n) => format!("-M{}", -n),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PvLine {
    pub multipv: u32,
    pub depth: u32,
    pub score: Score,
    pub moves: Vec<String>,
}

pub fn parse_info(line: &str) -> Option<PvLine> {
    let mut tokens = line.split_whitespace();
    if tokens.next()? != "info" {
        return None;
    }
    let mut multipv = 1;
    let mut depth = None;
    let mut score = None;
    let mut bound = false;
    let mut moves = Vec::new();
    while let Some(token) = tokens.next() {
        match token {
            "depth" => depth = tokens.next()?.parse().ok(),
            "multipv" => multipv = tokens.next()?.parse().ok()?,
            "score" => {
                let kind = tokens.next()?;
                let value: i32 = tokens.next()?.parse().ok()?;
                score = match kind {
                    "cp" => Some(Score::Cp(value)),
                    "mate" => Some(Score::Mate(value)),
                    _ => return None,
                };
            }
            "lowerbound" | "upperbound" => bound = true,
            "pv" => moves = tokens.by_ref().map(str::to_string).collect(),
            "string" => return None,
            _ => {}
        }
    }
    if bound || moves.is_empty() {
        return None;
    }
    Some(PvLine {
        multipv,
        depth: depth?,
        score: score?,
        moves,
    })
}

pub fn parse_bestmove(line: &str) -> Option<Option<String>> {
    let mut tokens = line.split_whitespace();
    if tokens.next()? != "bestmove" {
        return None;
    }
    match tokens.next() {
        Some("(none)") | Some("0000") | None => Some(None),
        Some(m) => Some(Some(m.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multipv_info() {
        let line = "info depth 18 seldepth 25 multipv 2 score cp -35 nodes 1234567 nps 1500000 hashfull 120 tbhits 0 time 823 pv e7e5 g1f3 b8c6 f1b5";
        let info = parse_info(line).unwrap();
        assert_eq!(info.multipv, 2);
        assert_eq!(info.depth, 18);
        assert_eq!(info.score, Score::Cp(-35));
        assert_eq!(info.moves, vec!["e7e5", "g1f3", "b8c6", "f1b5"]);
    }

    #[test]
    fn parses_mate_scores() {
        let info =
            parse_info("info depth 30 multipv 1 score mate 3 nodes 10 pv d1h5 g7g6 h5f7").unwrap();
        assert_eq!(info.score, Score::Mate(3));
        let info =
            parse_info("info depth 30 multipv 1 score mate -2 nodes 10 pv e1e2 d8h4").unwrap();
        assert_eq!(info.score, Score::Mate(-2));
    }

    #[test]
    fn defaults_to_first_pv_without_multipv() {
        let info = parse_info("info depth 5 score cp 20 pv e2e4").unwrap();
        assert_eq!(info.multipv, 1);
    }

    #[test]
    fn skips_bounds_and_lines_without_pv() {
        assert!(
            parse_info("info depth 20 multipv 1 score cp 50 lowerbound nodes 5 pv e2e4").is_none()
        );
        assert!(
            parse_info("info depth 20 multipv 1 score cp 50 upperbound nodes 5 pv e2e4").is_none()
        );
        assert!(parse_info("info depth 20 currmove e2e4 currmovenumber 1").is_none());
        assert!(parse_info("info string NNUE evaluation using nn-1111.nnue enabled").is_none());
        assert!(parse_info("readyok").is_none());
        assert!(parse_info("info depth 10 score wdl 1 2 3 pv e2e4").is_none());
    }

    #[test]
    fn parses_promotion_pv() {
        let info =
            parse_info("info depth 12 multipv 1 score cp 900 wdl 1000 0 0 pv b7b8q a2a1q").unwrap();
        assert_eq!(info.moves[0], "b7b8q");
        assert_eq!(info.score, Score::Cp(900));
    }

    #[test]
    fn parses_bestmove() {
        assert_eq!(
            parse_bestmove("bestmove e2e4 ponder e7e5"),
            Some(Some("e2e4".to_string()))
        );
        assert_eq!(
            parse_bestmove("bestmove a7a8n"),
            Some(Some("a7a8n".to_string()))
        );
        assert_eq!(parse_bestmove("bestmove (none)"), Some(None));
        assert_eq!(parse_bestmove("info depth 1"), None);
    }

    #[test]
    fn score_labels() {
        assert_eq!(Score::Cp(80).label(), "+0.8");
        assert_eq!(Score::Cp(-126).label(), "-1.3");
        assert_eq!(Score::Cp(0).label(), "+0.0");
        assert_eq!(Score::Mate(3).label(), "M3");
        assert_eq!(Score::Mate(-1).label(), "-M1");
    }
}
