use crate::config::EngineConfig;
use crate::terminal::{self, Source};
use anyhow::{Context, Result, anyhow, bail};
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Hint,
    Eval,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: u64,
    pub purpose: Purpose,
    pub position: String,
    pub think_ms: u64,
    pub lines: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub depth: u32,
    pub seldepth: u32,
    pub nodes: u64,
    pub nps: u64,
    pub hashfull: u32,
    pub wdl: Option<[u32; 3]>,
}

#[derive(Clone, Debug)]
pub struct Analysis {
    pub id: u64,
    pub purpose: Purpose,
    pub line: Option<PvLine>,
    pub lines: Vec<PvLine>,
    pub stats: Stats,
    pub done: bool,
}

const PARTIAL_EVERY: Duration = Duration::from_millis(400);

const LIVE_FROM_MS: u64 = 1000;

const READY_WAIT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug)]
pub enum EngineEvent {
    Analysis(Analysis),
    Failed(String),
}

enum Message {
    Plan(Vec<Request>),
    Stop,
    NewGame,
    Line(String),
    Eof,
    Quit,
}

pub struct Engine {
    tx: Sender<Message>,
    worker: Option<thread::JoinHandle<()>>,
    name: String,
    pid: u32,
}

pub fn engine_name(lines: &[String]) -> String {
    lines
        .iter()
        .find_map(|l| l.strip_prefix("id name "))
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Stockfish".to_string())
}

struct Process {
    child: Child,
    stdin: ChildStdin,
}

impl Process {
    fn send(&mut self, command: &str) -> io::Result<()> {
        terminal::push(Source::ToEngine, command);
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

fn wait_for(rx: &Receiver<Message>, prefix: &str, timeout: Duration) -> Result<Vec<String>> {
    let deadline = Instant::now() + timeout;
    let mut seen = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(Message::Line(line)) if line.starts_with(prefix) => return Ok(seen),
            Ok(Message::Line(line)) => seen.push(line),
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
        let pid = process.child.id();
        let (tx, rx) = mpsc::channel();
        let reader_tx = tx.clone();
        thread::Builder::new()
            .name("stockfish-reader".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    match line {
                        Ok(line) => {
                            terminal::push(Source::FromEngine, &line);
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
        let name = engine_name(
            &wait_for(&rx, "uciok", Duration::from_secs(10))
                .context("Stockfish did not start correctly")?,
        );
        process.send(&format!(
            "setoption name Threads value {}",
            config.effective_threads().max(1)
        ))?;
        process.send(&format!(
            "setoption name Hash value {}",
            config.effective_hash_mb().max(1)
        ))?;
        process.send("setoption name UCI_ShowWDL value true")?;
        let level = strength(config.elo);
        process.send("setoption name UCI_LimitStrength value false")?;
        if let Some(elo) = level.uci_elo {
            process.send(&format!("setoption name UCI_Elo value {elo}"))?;
        }
        process.send("ucinewgame")?;
        process.send("isready")?;
        wait_for(&rx, "readyok", READY_WAIT).context("Stockfish did not become ready")?;
        let worker = thread::Builder::new()
            .name("stockfish".into())
            .spawn(move || worker(process, rx, on_event, level))?;
        Ok(Engine {
            tx,
            worker: Some(worker),
            name,
            pid,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn plan(&self, requests: Vec<Request>) {
        self.tx.send(Message::Plan(requests)).ok();
    }

    pub fn stop(&self) {
        self.tx.send(Message::Stop).ok();
    }

    pub fn new_game(&self) {
        self.tx.send(Message::NewGame).ok();
    }
}

impl Engine {
    pub fn shutdown(&mut self) {
        self.tx.send(Message::Quit).ok();
        if let Some(worker) = self.worker.take() {
            worker.join().ok();
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct Search {
    id: u64,
    purpose: Purpose,
    lines: Vec<Option<PvLine>>,
    stats: Stats,
    stopping: bool,
    live: bool,
    sent: Instant,
}

impl Stats {
    fn merge(&mut self, info: InfoStats) {
        self.nodes = self.nodes.max(info.stats.nodes);
        if info.stats.nps > 0 {
            self.nps = info.stats.nps;
        }
        self.hashfull = info.stats.hashfull;
        if info.multipv == 1 && !info.bound {
            self.depth = info.stats.depth;
            self.seldepth = info.stats.seldepth;
            if info.stats.wdl.is_some() {
                self.wdl = info.stats.wdl;
            }
        }
    }
}

const STOCKFISH_MIN_ELO: u32 = 1320;

const STOCKFISH_MAX_ELO: u32 = 3190;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strength {
    pub uci_elo: Option<u32>,
    pub multipv: u32,
    pub temperature: Option<f64>,
}

pub fn strength(elo: u32) -> Strength {
    match elo {
        0 => Strength {
            uci_elo: None,
            multipv: 1,
            temperature: None,
        },
        e if e >= STOCKFISH_MIN_ELO => Strength {
            uci_elo: Some(e.min(STOCKFISH_MAX_ELO)),
            multipv: 1,
            temperature: None,
        },
        e => Strength {
            uci_elo: None,
            multipv: 4 + (STOCKFISH_MIN_ELO - e) / 90,
            temperature: Some(40.0 + (STOCKFISH_MIN_ELO - e) as f64 * 0.3),
        },
    }
}

fn centipawns(score: Score) -> f64 {
    match score {
        Score::Cp(cp) => cp as f64,
        Score::Mate(n) if n > 0 => 10_000.0 - n as f64 * 10.0,
        Score::Mate(n) => -10_000.0 - n as f64 * 10.0,
    }
}

fn random_unit(state: &mut u64) -> f64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state >> 11) as f64 / (1u64 << 53) as f64
}

pub fn choose_line(
    lines: &[PvLine],
    best: Option<&str>,
    temperature: Option<f64>,
    seed: &mut u64,
) -> Option<PvLine> {
    let best = best?;
    let usable: Vec<&PvLine> = lines.iter().filter(|l| !l.moves.is_empty()).collect();
    if let Some(t) = temperature
        && usable.len() > 1
    {
        let top = usable
            .iter()
            .map(|l| centipawns(l.score))
            .fold(f64::NEG_INFINITY, f64::max);
        let weights: Vec<f64> = usable
            .iter()
            .map(|l| (-(top - centipawns(l.score)) / t.max(1.0)).exp())
            .collect();
        let mut pick = random_unit(seed) * weights.iter().sum::<f64>();
        for (line, weight) in usable.iter().zip(&weights) {
            if pick < *weight {
                return Some((*line).clone());
            }
            pick -= weight;
        }
        return usable.last().map(|l| (*l).clone());
    }
    usable
        .iter()
        .find(|l| l.moves.first().map(String::as_str) == Some(best))
        .map(|l| (*l).clone())
        .or_else(|| {
            usable.first().map(|l| PvLine {
                moves: vec![best.to_string()],
                ..(*l).clone()
            })
        })
        .or_else(|| {
            Some(PvLine {
                multipv: 1,
                depth: 0,
                score: Score::Cp(0),
                moves: vec![best.to_string()],
            })
        })
}

fn worker(
    mut process: Process,
    rx: Receiver<Message>,
    on_event: impl Fn(EngineEvent),
    level: Strength,
) {
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0x9e37_79b9_7f4a_7c15, |d| d.as_nanos() as u64)
        | 1;
    let mut search: Option<Search> = None;
    let mut queue: VecDeque<Request> = VecDeque::new();
    let mut new_game = false;
    let mut multipv_set = 0;
    let mut limited_set = false;
    let fail = |e: &dyn std::fmt::Display| on_event(EngineEvent::Failed(format!("Stockfish: {e}")));
    loop {
        let message = match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(message) => message,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        match message {
            Message::Plan(requests) => {
                queue = requests.into();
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
                queue.clear();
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
                        let lines: Vec<PvLine> = s.lines.into_iter().flatten().collect();
                        let temperature = match s.purpose {
                            Purpose::Hint => level.temperature,
                            Purpose::Eval => None,
                        };
                        let line = choose_line(&lines, best.as_deref(), temperature, &mut seed);
                        on_event(EngineEvent::Analysis(Analysis {
                            id: s.id,
                            purpose: s.purpose,
                            line,
                            lines,
                            stats: s.stats,
                            done: true,
                        }));
                    }
                } else if let Some(s) = &mut search
                    && !s.stopping
                {
                    if let Some(info) = parse_stats(&line) {
                        s.stats.merge(info);
                    }
                    if let Some(info) = parse_info(&line) {
                        let index = info.multipv.saturating_sub(1) as usize;
                        if s.lines.len() <= index {
                            s.lines.resize(index + 1, None);
                        }
                        s.lines[index] = Some(info);
                        if s.live && s.sent.elapsed() >= PARTIAL_EVERY {
                            s.sent = Instant::now();
                            let lines: Vec<PvLine> = s.lines.iter().flatten().cloned().collect();
                            on_event(EngineEvent::Analysis(Analysis {
                                id: s.id,
                                purpose: s.purpose,
                                line: lines.first().cloned(),
                                lines,
                                stats: s.stats,
                                done: false,
                            }));
                        }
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
            && let Some(request) = queue.pop_front()
        {
            let limited = request.purpose == Purpose::Hint && level.uci_elo.is_some();
            let multipv = match request.purpose {
                Purpose::Hint => request.lines.max(level.multipv),
                Purpose::Eval => request.lines,
            }
            .max(1);
            let mut commands = Vec::new();
            if new_game {
                new_game = false;
                commands.push("ucinewgame".to_string());
            }
            if multipv != multipv_set {
                multipv_set = multipv;
                commands.push(format!("setoption name MultiPV value {multipv}"));
            }
            if limited != limited_set {
                limited_set = limited;
                commands.push(format!("setoption name UCI_LimitStrength value {limited}"));
            }
            commands.push(request.position);
            let endless = request.think_ms == 0;
            let unlimited = level.uci_elo.is_none() && level.temperature.is_none();
            let live = endless
                || (request.think_ms >= LIVE_FROM_MS
                    && (request.purpose == Purpose::Eval || unlimited));
            commands.push(if endless {
                "go infinite".to_string()
            } else {
                format!("go movetime {}", request.think_ms.max(10))
            });
            if let Err(e) = commands.iter().try_for_each(|c| process.send(c)) {
                fail(&e);
                break;
            }
            search = Some(Search {
                id: request.id,
                purpose: request.purpose,
                lines: Vec::new(),
                stats: Stats::default(),
                stopping: false,
                live,
                sent: Instant::now(),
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
    pub fn win_fraction(self) -> f32 {
        match self {
            Score::Mate(n) if n > 0 => 1.0,
            Score::Mate(_) => 0.0,
            Score::Cp(cp) => (1.0 / (1.0 + (-0.003_682_08 * cp as f64).exp())) as f32,
        }
    }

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfoStats {
    pub stats: Stats,
    pub multipv: u32,
    pub bound: bool,
}

pub fn parse_stats(line: &str) -> Option<InfoStats> {
    let mut tokens = line.split_whitespace();
    if tokens.next()? != "info" {
        return None;
    }
    let mut info = InfoStats {
        stats: Stats::default(),
        multipv: 1,
        bound: false,
    };
    let mut nodes = false;
    while let Some(token) = tokens.next() {
        let stats = &mut info.stats;
        match token {
            "string" | "pv" => break,
            "depth" => stats.depth = tokens.next()?.parse().ok()?,
            "seldepth" => stats.seldepth = tokens.next()?.parse().ok()?,
            "multipv" => info.multipv = tokens.next()?.parse().ok()?,
            "nodes" => {
                stats.nodes = tokens.next()?.parse().ok()?;
                nodes = true;
            }
            "nps" => stats.nps = tokens.next()?.parse().ok()?,
            "hashfull" => stats.hashfull = tokens.next()?.parse().ok()?,
            "wdl" => {
                let mut next = || tokens.next()?.parse::<u32>().ok();
                stats.wdl = Some([next()?, next()?, next()?]);
            }
            "lowerbound" | "upperbound" => info.bound = true,
            _ => {}
        }
    }
    nodes.then_some(info)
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
    fn parses_search_stats() {
        let info = parse_stats("info depth 14 seldepth 19 multipv 1 score cp -36 wdl 1 952 47 nodes 134189 nps 444334 hashfull 49 tbhits 0 time 302 pv g8f6 f3e5").unwrap();
        assert_eq!(info.multipv, 1);
        assert!(!info.bound);
        assert_eq!(info.stats.depth, 14);
        assert_eq!(info.stats.seldepth, 19);
        assert_eq!(info.stats.nodes, 134189);
        assert_eq!(info.stats.nps, 444334);
        assert_eq!(info.stats.hashfull, 49);
        assert_eq!(info.stats.wdl, Some([1, 952, 47]));
        let bound = parse_stats("info depth 15 seldepth 20 multipv 1 score cp -30 wdl 2 950 48 upperbound nodes 200000 nps 450000 hashfull 60 pv g8f6").unwrap();
        assert!(bound.bound);
        let mut stats = Stats::default();
        stats.merge(info);
        stats.merge(bound);
        assert_eq!(stats.depth, 14);
        assert_eq!(stats.wdl, Some([1, 952, 47]));
        assert_eq!(stats.nodes, 200000);
        assert_eq!(stats.hashfull, 60);
        assert!(parse_stats("info string NNUE evaluation using nn.nnue").is_none());
        assert!(parse_stats("info depth 20 currmove e2e4 currmovenumber 1").is_none());
    }

    #[test]
    fn reads_the_engine_name() {
        let lines = [
            "Stockfish 17.1 by the Stockfish developers (see AUTHORS file)".to_string(),
            "id name Stockfish 17.1".to_string(),
            "id author the Stockfish developers".to_string(),
        ];
        assert_eq!(engine_name(&lines), "Stockfish 17.1");
        assert_eq!(engine_name(&[]), "Stockfish");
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

    fn line(mv: &str, cp: i32) -> PvLine {
        PvLine {
            multipv: 1,
            depth: 10,
            score: Score::Cp(cp),
            moves: vec![mv.to_string()],
        }
    }

    #[test]
    fn strength_levels() {
        assert_eq!(strength(0).uci_elo, None);
        assert_eq!(strength(0).multipv, 1);
        assert_eq!(strength(1500).uci_elo, Some(1500));
        assert_eq!(strength(3000).uci_elo, Some(3000));
        assert_eq!(strength(1320).temperature, None);
        let weak = strength(600);
        assert_eq!(weak.uci_elo, None);
        assert_eq!(weak.multipv, 12);
        assert_eq!(strength(1300).multipv, 4);
        assert!(weak.temperature.unwrap() > strength(1200).temperature.unwrap());
    }

    #[test]
    fn suggestion_follows_stockfish_choice() {
        let lines = [line("e2e4", 30), line("d2d4", 25)];
        let mut seed = 7;
        let chosen = choose_line(&lines, Some("d2d4"), None, &mut seed).unwrap();
        assert_eq!(chosen.moves[0], "d2d4");
        assert_eq!(chosen.score, Score::Cp(25));
        assert_eq!(choose_line(&lines, None, None, &mut seed), None);
        let lonely = choose_line(&[], Some("g1f3"), None, &mut seed).unwrap();
        assert_eq!(lonely.moves[0], "g1f3");
    }

    #[test]
    fn weak_levels_sometimes_pick_worse_moves() {
        let lines = [
            line("a", 50),
            line("b", 0),
            line("c", -100),
            line("d", -400),
        ];
        let mut seed = 12345;
        let mut counts = [0; 4];
        for _ in 0..4000 {
            let chosen = choose_line(&lines, Some("a"), Some(200.0), &mut seed).unwrap();
            let i = ["a", "b", "c", "d"]
                .iter()
                .position(|m| *m == chosen.moves[0])
                .unwrap();
            counts[i] += 1;
        }
        assert!(counts[0] > counts[1] && counts[1] > counts[2] && counts[2] > counts[3]);
        assert!(counts[0] < 4000 && counts[3] > 0);
        let sharp = choose_line(&lines, Some("b"), Some(0.001), &mut seed).unwrap();
        assert_eq!(sharp.moves[0], "a");
    }

    #[test]
    fn winning_chances_for_the_eval_bar() {
        assert!((Score::Cp(0).win_fraction() - 0.5).abs() < 1e-6);
        assert!((Score::Cp(100).win_fraction() - 0.591).abs() < 0.002);
        assert!((Score::Cp(-100).win_fraction() - 0.409).abs() < 0.002);
        assert!(Score::Cp(500).win_fraction() > 0.85);
        assert!(Score::Cp(-500).win_fraction() < 0.15);
        assert_eq!(Score::Mate(3).win_fraction(), 1.0);
        assert_eq!(Score::Mate(-2).win_fraction(), 0.0);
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
