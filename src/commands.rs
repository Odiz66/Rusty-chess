use crate::calibration::Homography;
use crate::capture::Capturer;
use crate::config::{Config, Side, config_dir, templates_dir};
use crate::detection::{Cell, Detection, Detector, FEATURE_BOARD, Flattener};
use crate::engine::{Analysis, Engine, EngineEvent, Purpose, Request, Score};
use crate::history::{History, for_color, material, san_line, san_line_numbered};
use crate::ipc::Command;
use crate::media::{self, Media, MediaControl, MediaState};
use crate::overlay::{Mark, OverlayMsg, Scene};
use crate::panel::{
    Action, ENDLESS_FALLBACK_MS, Health, PanelAction, PanelStatus, Setting, TopLine, Widget,
    seconds_label,
};
use crate::perf::Perf;
use crate::tracking::{TrackEvent, Tracker, equals_board, observation, rotated};
use crate::{calibration, detection, games, ipc, openings, overlay, say, terminal, warning};
use anyhow::{Context, Result, anyhow, bail};
use image::RgbImage;
use shakmaty::fen::Fen;
use shakmaty::san::San;
use shakmaty::uci::UciMove;
use shakmaty::{Board, Chess, Position};
use smithay_client_toolkit::reexports::calloop::channel as overlay_channel;
use std::io::IsTerminal;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

fn could_be_start(det: &Detection) -> bool {
    det.cells.iter().enumerate().all(|(i, cell)| {
        let home_row = !(2..6).contains(&(i / 8));
        match cell {
            Cell::Unknown => true,
            Cell::Empty => !home_row,
            Cell::Piece(_) => home_row,
        }
    })
}

fn reads_as_start(det: &Detection, side: Side) -> bool {
    let seen = observation(det, side);
    let start = Board::new();
    equals_board(&start, &seen) || equals_board(&start, &rotated(&seen))
}

fn make_capturer(config: &Config, image: Option<&Path>) -> Result<Capturer> {
    match image {
        Some(path) => Capturer::from_image(path),
        None => Capturer::new(config.capture.backend),
    }
}

pub fn cmd_calibrate(
    manual: bool,
    corners: Option<String>,
    side: Option<Side>,
    no_learn: bool,
    delay: u64,
    image: Option<PathBuf>,
) -> Result<()> {
    let delay = if image.is_some() { 0 } else { delay };
    let existing = Config::load().ok();
    let side = side
        .or(existing.as_ref().map(|c| c.side))
        .unwrap_or(Side::White);
    let mut learn_delay = 0;
    let corners = match corners {
        Some(text) => {
            learn_delay = delay;
            calibration::parse_corners(&text)?
        }
        None if manual => {
            println!("Show the starting position in the game. Press Escape to cancel.");
            calibration::countdown(delay, "Picking the corners")?;
            let corners = calibration::pick_corners()?;
            if image.is_none() {
                thread::sleep(Duration::from_secs(1));
            }
            corners
        }
        None => {
            let backend = existing
                .as_ref()
                .map(|c| c.capture.backend)
                .unwrap_or_default();
            let mut capturer = match image.as_deref() {
                Some(path) => Capturer::from_image(path)?,
                None => Capturer::new(backend)?,
            };
            println!("Show the starting position in the game.");
            calibration::countdown(delay, "Looking for the board")?;
            let frame = capturer.capture_screen()?;
            calibration::find_board(&frame).ok_or_else(|| {
                anyhow!(
                    "could not find the chess board on screen. Make sure the whole board is visible, or run `chess-helper calibrate --manual` to click its corners"
                )
            })?
        }
    };
    calibration::save_calibration(corners, side)?;
    if no_learn {
        println!("Run `chess-helper learn` at the starting position to learn the piece templates.");
        return Ok(());
    }
    cmd_learn(image.as_deref(), learn_delay)
}

pub fn cmd_learn(image: Option<&Path>, delay: u64) -> Result<()> {
    let mut config = Config::load()?;
    let mut capturer = make_capturer(&config, image)?;
    calibration::countdown(delay, "Learning the pieces from the starting position")?;
    let frame = capturer.capture(config.board_rect())?;
    let flat = detection::flatten(&frame, &config.homography()?);
    let dir = templates_dir()?;
    match detection::learn(&flat, config.side, &config.detection, &dir) {
        Ok(result) => {
            if result.side != config.side {
                println!(
                    "The pieces at the bottom are {}, so your side is now set to {}.",
                    result.side.name(),
                    result.side.name()
                );
                config.side = result.side;
                config.save()?;
            }
            println!("Saved {} templates to {}", result.saved, dir.display());
            Ok(())
        }
        Err(e) => {
            let path = config_dir()?.join("learn-failed.png");
            detection::draw_grid(&flat).save(&path).ok();
            Err(e.context(format!(
                "learning failed; the flattened board was saved to {}",
                path.display()
            )))
        }
    }
}

pub fn cmd_detect(debug: bool, out: &Path, image: Option<&Path>) -> Result<()> {
    let config = Config::load()?;
    let mut capturer = make_capturer(&config, image)?;
    let h = config.homography()?;
    let started = Instant::now();
    let frame = capturer.capture(config.board_rect())?;
    let captured = started.elapsed();
    let flattener = detection::Flattener::new(&frame, &h);
    let prepared = started.elapsed();
    let flat = flattener.flatten(&frame);
    let flattened = started.elapsed();
    if debug {
        std::fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;
        let board_path = out.join("chess-helper-board.png");
        detection::draw_grid(&flat)
            .save(&board_path)
            .with_context(|| format!("writing {}", board_path.display()))?;
        println!("Saved {}", board_path.display());
        println!(
            "Capture: {} x {} px at scale {:.2}",
            frame.image.width(),
            frame.image.height(),
            frame.scale[0]
        );
        println!(
            "Board in view: {}",
            if detection::board_in_view(&flat) {
                "yes"
            } else {
                "no"
            }
        );
    }
    let save_mask = |palette: &detection::Palette| -> Result<()> {
        let mask_path = out.join("chess-helper-mask.png");
        detection::debug_mask_image(
            &flat,
            &detection::square_mask(config.detection.mask_label_corners),
            config.detection.foreground_threshold as f32,
            palette,
        )
        .save(&mask_path)
        .with_context(|| format!("writing {}", mask_path.display()))?;
        println!("Saved {}", mask_path.display());
        Ok(())
    };
    let templates = match detection::load_templates(&templates_dir()?) {
        Ok(t) => t,
        Err(e) if debug => {
            save_mask(&detection::Palette::default())?;
            println!("{e:#}");
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let mut detector = Detector::new(templates, config.detection.clone());
    if debug {
        save_mask(detector.palette())?;
    }
    let det = detector.detect(&flat, None);
    let classified = started.elapsed();
    if debug {
        println!();
        println!(
            "Board as seen on screen (? = unreadable), match distance, and margin to the next best guess:"
        );
        for row in 0..8 {
            let line: String = (0..8)
                .map(|col| format!("{} ", det.cell(col, row).symbol()))
                .collect();
            let distances: String = (0..8)
                .map(|col| format!("{:5.1}", det.distances[row * 8 + col]))
                .collect();
            let margins: String = (0..8)
                .map(|col| {
                    let i = row * 8 + col;
                    let margin = det.runner_up[i] - det.distances[i];
                    if margin.is_finite() {
                        format!("{margin:6.1}")
                    } else {
                        "     -".to_string()
                    }
                })
                .collect();
            println!("  {line}  {distances}   {margins}");
        }
        println!(
            "  Lower distance is a better match; squares above {:.0} are unreadable. A small margin means a guess that is easy to confuse.",
            config.detection.unknown_distance
        );
        println!();
        println!(
            "Timing: capture {:.0} ms, setup {:.0} ms, flatten {:.0} ms, classify {:.0} ms",
            captured.as_secs_f64() * 1000.0,
            (prepared - captured).as_secs_f64() * 1000.0,
            (flattened - prepared).as_secs_f64() * 1000.0,
            (classified - flattened).as_secs_f64() * 1000.0
        );
    }
    let (board, unknown) = detection::board_from_detection(&det, config.side);
    let setup = detection::setup_from_board(board, config.side.color());
    let fen = Fen::try_from_setup(setup).unwrap_or_else(|e| e.ignore());
    println!("{fen}");
    if !unknown.is_empty() {
        let names: Vec<String> = unknown.iter().map(|s| s.to_string()).collect();
        eprintln!(
            "warning: {} square(s) could not be read and are shown as empty: {}",
            unknown.len(),
            names.join(" ")
        );
    }
    Ok(())
}

const REPOSITORY: &str = "https://github.com/Odiz66/Rusty-chess";

fn run_step(what: &str, program: &str, args: &[&str]) -> Result<()> {
    let status = std::process::Command::new(program)
        .args(args)
        .status()
        .with_context(|| format!("could not run {program}"))?;
    if !status.success() {
        bail!("{what} failed");
    }
    Ok(())
}

fn source_version(source: &Path) -> Result<String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(source)
        .args(["rev-parse", "HEAD"])
        .output()
        .context("could not run git")?;
    if !output.status.success() {
        bail!("could not read the version of {}", source.display());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub fn cmd_update() -> Result<()> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"));
    if !source.join(".git").exists() {
        bail!(
            "this copy was built from {}, which is not a git clone, so it cannot update itself. Switch once with `git clone {REPOSITORY} ~/Rusty-chess`, then `cd ~/Rusty-chess` and `cargo install --path . --force`",
            source.display()
        );
    }
    let folder = source.to_string_lossy().to_string();
    println!("Getting the newest version from GitHub...");
    let before = source_version(source)?;
    run_step(
        "downloading the update",
        "git",
        &["-C", &folder, "pull", "--ff-only"],
    )?;
    if source_version(source)? == before {
        println!("Rusty-chess is already up to date.");
        return Ok(());
    }
    println!("Building the new version...");
    run_step(
        "building the update",
        "cargo",
        &["install", "--path", &folder, "--force", "--locked"],
    )?;
    if ipc::send(Command::Status).is_err() {
        println!("Updated. Start it with `chess-helper run`.");
        return Ok(());
    }
    ipc::send(Command::Quit).ok();
    let deadline = Instant::now() + Duration::from_secs(5);
    while ipc::send(Command::Status).is_ok() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
    std::process::Command::new("chess-helper")
        .arg("run")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .context("updated, but could not start it again; run `chess-helper run`")?;
    println!("Updated and restarted Rusty-chess.");
    Ok(())
}

pub fn cmd_client(command: Command) -> Result<()> {
    let reply = ipc::send(command)?;
    match reply.strip_prefix("error: ") {
        Some(message) => Err(anyhow!("{message}")),
        None => {
            println!("{reply}");
            announce(&reply);
            Ok(())
        }
    }
}

pub fn notify(message: &str, error: bool) {
    let sent = std::process::Command::new("notify-send")
        .args(["-a", "chess-helper", "-t", "3000"])
        .args(if error {
            ["-u", "critical"]
        } else {
            ["-u", "low"]
        })
        .args(["chess-helper", message])
        .output()
        .is_ok_and(|o| o.status.success());
    if !sent {
        let (icon, color) = if error {
            ("3", "rgb(ff5050)")
        } else {
            ("1", "0")
        };
        std::process::Command::new("hyprctl")
            .args([
                "notify",
                icon,
                "3000",
                color,
                &format!("chess-helper: {message}"),
            ])
            .output()
            .ok();
    }
}

pub fn announce(message: &str) {
    if !std::io::stdout().is_terminal() {
        notify(message, false);
    }
}

fn music_shown(config: &Config) -> bool {
    config
        .panel
        .widgets
        .get(Widget::Music.key())
        .is_none_or(|w| w.show)
}

fn read_terminal_commands(tx: mpsc::Sender<Event>) {
    thread::spawn(move || {
        let stdin = std::io::stdin();
        let mut line = String::new();
        loop {
            line.clear();
            match stdin.read_line(&mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            if line.trim().is_empty() {
                continue;
            }
            match Command::parse(&line) {
                Some(command) => {
                    if tx.send(Event::Command(command, None)).is_err() {
                        return;
                    }
                }
                None => terminal::print(
                    &format!(
                        "Unknown command {:?}. Use t (toggle), r (resync), f (flip), s (status) or q (quit).",
                        line.trim()
                    ),
                    false,
                ),
            }
        }
    });
}

pub fn cmd_run(image: Option<PathBuf>, no_overlay: bool, no_panel: bool) -> Result<()> {
    let config = Config::load()?;
    let started = format!(
        "started, Stockfish {} threads, {} MB",
        config.engine.effective_threads(),
        config.engine.effective_hash_mb()
    );
    let templates = detection::load_templates(&templates_dir()?)?;
    let (tx, rx) = mpsc::channel();
    let ipc_tx = tx.clone();
    let _server = ipc::Server::start(move |command| {
        let (reply_tx, reply_rx) = mpsc::channel();
        if ipc_tx
            .send(Event::Command(command, Some(reply_tx)))
            .is_err()
        {
            return "error: chess-helper is shutting down".to_string();
        }
        reply_rx
            .recv_timeout(Duration::from_secs(3))
            .unwrap_or_else(|_| "error: chess-helper did not answer".to_string())
    })?;
    read_terminal_commands(tx.clone());
    if no_overlay {
        let session = Session::start(config, templates, image, tx, None, false)?;
        announce(&started);
        return run_session(session, rx);
    }
    let (overlay_tx, overlay_rx) = overlay_channel::channel();
    let (ready_tx, ready_rx) = mpsc::channel();
    let panel_tx = tx.clone();
    let with_panel = config.panel.show && !no_panel;
    let on_panel: Option<Box<dyn Fn(PanelAction)>> = with_panel.then(|| {
        Box::new(move |action: PanelAction| {
            let event = match action {
                PanelAction::Command(command) => Event::Command(command, None),
                PanelAction::Setting(setting) => Event::Setting(setting),
                PanelAction::Do(action) => Event::Action(action),
            };
            panel_tx.send(event).ok();
        }) as Box<dyn Fn(PanelAction)>
    });
    let session_config = config.clone();
    let quit_tx = tx.clone();
    let worker = thread::Builder::new()
        .name("session".into())
        .spawn(move || -> Result<()> {
            let _closer = CloseOverlay(overlay_tx.clone());
            let session = match Session::start(
                session_config,
                templates,
                image,
                tx,
                Some(overlay_tx.clone()),
                with_panel,
            ) {
                Ok(session) => {
                    ready_tx.send(Ok(())).ok();
                    session
                }
                Err(e) => {
                    ready_tx.send(Err(e)).ok();
                    return Ok(());
                }
            };
            run_session(session, rx)
        })?;
    ready_rx
        .recv()
        .map_err(|_| anyhow!("the session stopped during startup"))??;
    announce(&started);
    let overlay_result = overlay::run(&config, overlay_rx, on_panel);
    quit_tx.send(Event::Command(Command::Quit, None)).ok();
    let session_result = worker
        .join()
        .map_err(|_| anyhow!("the session thread panicked"))?;
    overlay_result.and(session_result)
}

struct CloseOverlay(overlay_channel::Sender<OverlayMsg>);

impl Drop for CloseOverlay {
    fn drop(&mut self) {
        self.0.send(OverlayMsg::Quit).ok();
    }
}

enum Event {
    Engine(EngineEvent),
    Command(Command, Option<mpsc::Sender<String>>),
    Setting(Setting),
    Action(Action),
    Picked(Result<[[f64; 2]; 4], String>),
    Media(Media),
}

const CALIBRATE_DELAY: Duration = Duration::from_millis(400);

const NOTICE_FOR: Duration = Duration::from_secs(8);

const MASK_LINGER: Duration = Duration::from_millis(1500);

const HIDE_AFTER: Duration = Duration::from_millis(250);

const BOARD_GONE: Duration = Duration::from_secs(1);

const SEARCH_SOON: Duration = Duration::from_secs(2);

const SEARCH_LATER: Duration = Duration::from_secs(5);

const SEARCH_SLOWER_AFTER: Duration = Duration::from_secs(30);

const GRAPH_POINTS: usize = 160;

const LOG_LINES: usize = 40;

const MOVE_PAIRS: usize = 40;

const LINE_PLIES: usize = 8;

struct ShownMarks {
    marks: Vec<Mark>,
    side: Side,
    hidden_at: Option<Instant>,
}

struct Session {
    config: Config,
    capturer: Capturer,
    homography: Homography,
    flattener: Option<Flattener>,
    detector: Detector,
    tracker: Tracker,
    engine: Engine,
    analysis_id: u64,
    latest: Option<Analysis>,
    capture_errors: u32,
    visible: bool,
    lost: bool,
    board_gone_since: Option<Instant>,
    board_hidden: bool,
    last_search: Option<Instant>,
    search_error_shown: bool,
    relearn_allowed: bool,
    last_score: Option<Score>,
    history: History,
    game_file: Option<PathBuf>,
    game_saved: u32,
    perf: Perf,
    media: Media,
    music: Option<MediaControl>,
    picking: bool,
    searching: bool,
    watching: bool,
    events: mpsc::Sender<Event>,
    calibrate_at: Option<Instant>,
    notice: Option<(String, Instant)>,
    status_sent: Option<PanelStatus>,
    overlay: Option<overlay_channel::Sender<OverlayMsg>>,
    scene: Option<Scene>,
    shown: Vec<ShownMarks>,
    mask: Option<Vec<bool>>,
}

impl Session {
    fn start(
        config: Config,
        templates: detection::Templates,
        image: Option<PathBuf>,
        tx: mpsc::Sender<Event>,
        overlay: Option<overlay_channel::Sender<OverlayMsg>>,
        panel: bool,
    ) -> Result<Session> {
        let capturer = make_capturer(&config, image.as_deref())?;
        let events = tx.clone();
        let music = panel.then(|| {
            let media_tx = tx.clone();
            media::watch(music_shown(&config), move |media| {
                media_tx.send(Event::Media(media)).ok();
            })
        });
        let engine = Engine::start(&config.engine, move |e| {
            tx.send(Event::Engine(e)).ok();
        })?;
        let mut session = Session {
            homography: config.homography()?,
            detector: Detector::new(templates, config.detection.clone()),
            tracker: Tracker::new(
                config.side,
                config.detection.stable_frames,
                Duration::from_secs_f64(config.detection.resync_seconds.max(0.3)),
            ),
            config,
            capturer,
            flattener: None,
            engine,
            analysis_id: 0,
            latest: None,
            capture_errors: 0,
            visible: true,
            lost: false,
            board_gone_since: None,
            board_hidden: false,
            last_search: None,
            search_error_shown: false,
            relearn_allowed: true,
            last_score: None,
            history: History::default(),
            game_file: None,
            game_saved: 0,
            perf: Perf::new(),
            media: Media::default(),
            music,
            picking: false,
            searching: false,
            watching: true,
            events,
            calibrate_at: None,
            notice: None,
            status_sent: None,
            overlay,
            scene: None,
            shown: Vec::new(),
            mask: None,
        };
        session.publish();
        Ok(session)
    }

    fn tick(&mut self) -> Result<()> {
        self.expire_mask();
        self.expire_notice();
        if !self.watching {
            self.publish_status();
            return Ok(());
        }
        if self.calibrate_at.is_some_and(|t| Instant::now() >= t) {
            self.calibrate_now();
            return Ok(());
        }
        let started = Instant::now();
        let frame = match self.capturer.capture(self.config.board_rect()) {
            Ok(frame) => {
                self.capture_errors = 0;
                self.perf.frame(started);
                frame
            }
            Err(e) => {
                self.capture_errors += 1;
                if self.capture_errors == 1 || self.capture_errors.is_multiple_of(20) {
                    warning!("warning: capture failed: {e:#}");
                }
                return Ok(());
            }
        };
        if !self.flattener.as_ref().is_some_and(|f| f.fits(&frame)) {
            self.flattener = Some(Flattener::new(&frame, &self.homography));
        }
        let Some(flattener) = &self.flattener else {
            return Ok(());
        };
        let flat = flattener.flatten(&frame);
        let now = Instant::now();
        if !detection::board_in_view(&flat) {
            self.board_out_of_view(now);
            return Ok(());
        }
        self.board_gone_since = None;
        self.last_search = None;
        if self.board_hidden {
            self.board_hidden = false;
            say!("The board is back in view.");
            self.publish();
        }
        let mut det = self.detector.detect(&flat, self.mask.as_deref());
        self.perf.read(started.elapsed());
        if self.relearn_allowed
            && self.mask.is_none()
            && could_be_start(&det)
            && !reads_as_start(&det, self.tracker.side())
            && detection::looks_like_start(&flat, &self.config.detection)
        {
            self.relearn_allowed = false;
            match self.learn_again(&flat) {
                Ok(()) => {
                    say!(
                        "The pieces look different at this board size; learned them again from the starting position."
                    );
                    det = self.detector.detect(&flat, None);
                }
                Err(e) => warning!("warning: could not learn the pieces again: {e:#}"),
            }
        }
        let before = self.tracker.position().clone();
        match self.tracker.update(&det, now) {
            Ok(event) => self.handle(event, &before),
            Err(e) => {
                say!("{e:#}. Fix the board view and resync again.");
                self.lost = true;
                self.analysis_id += 1;
                self.latest = None;
                self.stop_engine();
                self.publish();
            }
        }
        Ok(())
    }

    fn learn_again(&mut self, flat: &RgbImage) -> Result<()> {
        let dir = templates_dir()?;
        detection::learn(flat, self.tracker.side(), &self.config.detection, &dir)?;
        self.detector = Detector::new(
            detection::load_templates(&dir)?,
            self.config.detection.clone(),
        );
        Ok(())
    }

    fn board_out_of_view(&mut self, now: Instant) {
        let since = *self.board_gone_since.get_or_insert(now);
        let gone = now.duration_since(since);
        if gone >= HIDE_AFTER && !self.board_hidden {
            self.board_hidden = true;
            say!("The board is out of view; looking for it.");
            self.publish();
        }
        if gone < BOARD_GONE {
            return;
        }
        let every = if gone < SEARCH_SLOWER_AFTER {
            SEARCH_SOON
        } else {
            SEARCH_LATER
        };
        if self
            .last_search
            .is_some_and(|t| now.duration_since(t) < every)
        {
            return;
        }
        self.last_search = Some(now);
        match self.capturer.capture_screen() {
            Ok(screen) => {
                if let Some(corners) = calibration::find_board(&screen) {
                    self.follow_board(corners);
                }
            }
            Err(e) => {
                if !std::mem::replace(&mut self.search_error_shown, true) {
                    warning!("warning: cannot look for the board: {e:#}");
                }
            }
        }
    }

    fn follow_board(&mut self, corners: [[f64; 2]; 4]) {
        let old = self.config.corners;
        let width = |c: &[[f64; 2]; 4]| (c[1][0] - c[0][0]).hypot(c[1][1] - c[0][1]);
        let ratio = width(&corners) / width(&old);
        let shift = corners
            .iter()
            .zip(&old)
            .map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs()))
            .fold(0.0, f64::max);
        if shift < 3.0 || !(0.4..=2.5).contains(&ratio) {
            return;
        }
        if self.move_board(corners).is_ok() {
            let rounded = corners.map(|c| [c[0].round(), c[1].round()]);
            say!("The board moved; following it to {rounded:?}.");
        }
    }

    fn move_board(&mut self, corners: [[f64; 2]; 4]) -> Result<()> {
        calibration::validate_quad(&corners)?;
        let homography = Homography::unit_square_to(&corners)
            .ok_or_else(|| anyhow!("the board corners do not form a valid board shape"))?;
        self.config.corners = corners;
        self.homography = homography;
        self.flattener = None;
        self.relearn_allowed = true;
        match Config::load() {
            Ok(mut stored) => {
                stored.corners = corners;
                if let Err(e) = stored.save() {
                    warning!("warning: could not save the new board position: {e:#}");
                }
            }
            Err(e) => warning!("warning: could not save the new board position: {e:#}"),
        }
        if let Some(overlay) = &self.overlay {
            overlay.send(OverlayMsg::Board(corners)).ok();
        }
        Ok(())
    }

    fn calibrate_now(&mut self) {
        self.calibrate_at = None;
        let corners = match self.capturer.capture_screen() {
            Ok(screen) => calibration::find_board(&screen),
            Err(e) => {
                say!("Calibrating failed: {e:#}");
                self.set_notice("Calibrating failed: no screenshot");
                self.publish();
                return;
            }
        };
        let Some(corners) = corners else {
            self.set_notice("Could not find the board: drag a box around it");
            self.pick_board();
            return;
        };
        self.calibrate_with(corners);
    }

    fn pick_board(&mut self) {
        if self.picking {
            self.set_notice("Drag a box around the board first (Escape cancels)");
            self.publish();
            return;
        }
        self.picking = true;
        self.publish();
        let events = self.events.clone();
        thread::spawn(move || {
            let picked = calibration::pick_box().map_err(|e| e.to_string());
            events.send(Event::Picked(picked)).ok();
        });
    }

    fn picked(&mut self, picked: Result<[[f64; 2]; 4], String>) {
        self.picking = false;
        match picked {
            Ok(corners) => self.calibrate_with(corners),
            Err(e) => {
                self.set_notice(&format!("No board selected: {e}"));
                self.publish();
            }
        }
    }

    fn calibrate_with(&mut self, corners: [[f64; 2]; 4]) {
        if let Err(e) = self.move_board(corners) {
            say!("Calibrating failed: {e:#}");
            self.set_notice("Could not use the board that was found");
            self.publish();
            return;
        }
        let learned = self
            .capturer
            .capture(self.config.board_rect())
            .map(|frame| Flattener::new(&frame, &self.homography).flatten(&frame))
            .and_then(|flat| self.learn_again(&flat));
        match learned {
            Ok(()) => self.set_notice("Calibrated: board found, pieces learned"),
            Err(e) => {
                say!("Found the board, but could not learn the pieces: {e:#}");
                self.set_notice("Board found; show the start position to learn pieces");
            }
        }
        self.tracker.request_resync();
        self.publish();
    }

    fn set_notice(&mut self, text: &str) {
        say!("{text}");
        self.notice = Some((text.to_string(), Instant::now()));
    }

    fn expire_notice(&mut self) {
        if self
            .notice
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= NOTICE_FOR)
        {
            self.notice = None;
        }
    }

    fn setting(&mut self, setting: Setting) {
        let restart = matches!(
            setting,
            Setting::Threads(_) | Setting::HashMb(_) | Setting::Elo(_)
        );
        let replan = matches!(setting, Setting::Lines(_) | Setting::ThinkMs(_));
        let panel = &mut self.config.panel;
        let widget = |panel: &mut crate::config::PanelConfig, widget: Widget| {
            panel
                .widgets
                .entry(widget.key().to_string())
                .or_default()
                .clone()
        };
        match setting {
            Setting::ThinkMs(ms) => self.config.engine.think_ms = ms,
            Setting::Threads(n) => self.config.engine.threads = n,
            Setting::HashMb(mb) => self.config.engine.hash_mb = mb,
            Setting::Elo(elo) => self.config.engine.elo = elo,
            Setting::Colors(colors) => {
                self.config.overlay.color = colors.hints;
                panel.background = colors.background;
                panel.buttons = colors.buttons;
                panel.highlight = colors.highlight;
                panel.text = colors.text;
            }
            Setting::Badge(badge) => self.config.overlay.badge = badge,
            Setting::StartFolded(folded) => panel.start_folded = folded,
            Setting::Lines(lines) => self.config.engine.lines = lines,
            Setting::Arrows(arrows) => self.config.overlay.arrows = arrows,
            Setting::SaveGames(save) => panel.save_games = save,
            Setting::Show(shown, show) => {
                let mut entry = widget(panel, shown);
                entry.show = show;
                panel.widgets.insert(shown.key().to_string(), entry);
                if shown == Widget::Music
                    && let Some(music) = &self.music
                {
                    music.set_active(show);
                }
            }
            Setting::Place(placed, at) => {
                let mut entry = widget(panel, placed);
                entry.at = at;
                panel.widgets.insert(placed.key().to_string(), entry);
            }
            Setting::ResetLayout => {
                for entry in panel.widgets.values_mut() {
                    entry.at = None;
                }
            }
            Setting::Locked(locked) => panel.locked = locked,
            Setting::CardOpacity(opacity) => panel.card_opacity = opacity,
            Setting::Scale(scale) => panel.scale = scale,
            Setting::ReadFps(fps) => self.config.detection.fps = fps.clamp(1, 30) as f64,
            Setting::Confirm(frames) => {
                self.config.detection.stable_frames = frames.clamp(1, 3);
                self.tracker.set_stable_frames(frames.clamp(1, 3));
            }
            Setting::OnePanel(one) => panel.one_panel = one,
        }
        if restart {
            self.set_notice("Restarting Stockfish with the new settings");
            self.publish();
        }
        match Config::load() {
            Ok(mut stored) => {
                stored.engine = self.config.engine.clone();
                stored.overlay = self.config.overlay.clone();
                stored.panel = self.config.panel.clone();
                stored.detection.fps = self.config.detection.fps;
                stored.detection.stable_frames = self.config.detection.stable_frames;
                if let Err(e) = stored.save() {
                    warning!("warning: could not save the settings: {e:#}");
                }
            }
            Err(e) => warning!("warning: could not save the settings: {e:#}"),
        }
        if restart {
            let tx = self.events.clone();
            self.engine.shutdown();
            self.searching = false;
            match Engine::start(&self.config.engine, move |e| {
                tx.send(Event::Engine(e)).ok();
            }) {
                Ok(engine) => {
                    self.engine = engine;
                    self.notice = None;
                    self.position_changed();
                }
                Err(e) => {
                    warning!("warning: could not restart Stockfish: {e:#}");
                    self.set_notice("Could not restart Stockfish; see the terminal");
                }
            }
        } else if replan {
            self.position_changed();
        }
        self.publish();
    }

    fn status(&self) -> PanelStatus {
        let (health, state) = if !self.watching {
            (Health::Off, "Stopped")
        } else if self.picking {
            (Health::Busy, "Selecting the board")
        } else if self.calibrate_at.is_some() {
            (Health::Busy, "Calibrating")
        } else if self.lost {
            (Health::Bad, "Lost sync")
        } else if self.board_hidden {
            (Health::Busy, "Looking for the board")
        } else if self.tracker.is_synced() {
            (Health::Good, "Watching · in sync")
        } else {
            (Health::Busy, "Waiting for the board")
        };
        let position = self.tracker.position();
        let user = self.tracker.side().color();
        let turn = position.turn();
        let my_turn = self.tracker.is_my_turn();
        let latest = self.latest.as_ref();
        let chosen = latest.and_then(|a| a.line.as_ref()).filter(|_| my_turn);
        let engine = &self.config.engine;
        let lines = latest.map_or(Vec::new(), |a| {
            a.lines
                .iter()
                .take(engine.lines.clamp(1, 3) as usize)
                .map(|l| TopLine {
                    score: for_color(l.score, turn, user).label(),
                    moves: san_line_numbered(position, &l.moves, LINE_PLIES),
                })
                .collect()
        });
        let wdl = latest
            .and_then(|a| a.stats.wdl)
            .map(|[w, d, l]| if turn == user { [w, d, l] } else { [l, d, w] });
        let mut graph = self.history.graph(user);
        if graph.len() > GRAPH_POINTS {
            graph.drain(..graph.len() - GRAPH_POINTS);
        }
        let opening = openings::name_of(self.history.positions());
        PanelStatus {
            health,
            state: state.to_string(),
            side: self.tracker.side(),
            my_turn,
            watching: self.watching,
            hints: self.visible,
            label: self.last_score.map(Score::label),
            eval: self.last_score.map(Score::win_fraction),
            best: chosen.map(|l| san_line(position, &l.moves, 1)),
            opening: opening.map(|o| o.name.to_string()),
            eco: opening.map(|o| o.eco.to_string()),
            move_number: position.fullmoves().get(),
            lines,
            wdl,
            graph,
            stats: latest.map(|a| a.stats),
            log: terminal::program_lines(LOG_LINES),
            engine_log: terminal::engine_lines(LOG_LINES),
            engine_name: self.engine.name().to_string(),
            thinking: self.searching && self.watching && !self.lost,
            moves: self.history.moves(MOVE_PAIRS),
            material: material(position, user),
            perf: self
                .perf
                .stats(self.config.detection.fps.round() as u32, self.watching),
            media: self.media.clone(),
            notice: self.notice.as_ref().map(|(text, _)| text.clone()),
        }
    }

    fn publish_status(&mut self) {
        if self.overlay.is_none() {
            return;
        }
        self.perf.sample(Some(self.engine.pid()), Instant::now());
        let Some(overlay) = &self.overlay else { return };
        let status = self.status();
        if self.status_sent.as_ref() != Some(&status) {
            overlay
                .send(OverlayMsg::Status(Box::new(status.clone())))
                .ok();
            self.status_sent = Some(status);
        }
    }

    fn handle(&mut self, event: TrackEvent, before: &Chess) {
        match event {
            TrackEvent::Nothing => return,
            TrackEvent::Moved(moves) => {
                self.history.moved(before, &moves);
                self.save_game();
                let mut pos = before.clone();
                let names: Vec<String> = moves
                    .iter()
                    .map(|m| {
                        let san = San::from_move(&pos, *m).to_string();
                        pos.play_unchecked(*m);
                        san
                    })
                    .collect();
                say!("Move: {}", names.join(" "));
            }
            TrackEvent::NewGame => {
                self.last_score = None;
                self.history.restart(self.tracker.position());
                self.game_file = None;
                say!("New game, you play {}", self.tracker.side().name());
                self.engine.new_game();
            }
            TrackEvent::SideChanged(side) => {
                self.last_score = None;
                self.history.restart(self.tracker.position());
                self.game_file = None;
                say!("New game, you play {}", side.name());
                self.engine.new_game();
                self.save_side(side);
            }
            TrackEvent::LostSync => {
                say!(
                    "Lost sync: the board cannot be read as a chess position. Clear the board view, or resync."
                );
                self.lost = true;
                self.analysis_id += 1;
                self.latest = None;
                self.stop_engine();
                self.publish();
                return;
            }
            TrackEvent::Recovered => {
                self.history.jumped(self.tracker.position());
                say!("Synced: {}", self.tracker.fen());
            }
            TrackEvent::Resynced => {
                self.history.jumped(self.tracker.position());
                say!(
                    "Missed a move; read the position from the board: {}",
                    self.tracker.fen()
                );
            }
        }
        self.lost = false;
        self.position_changed();
    }

    fn save_side(&mut self, side: Side) {
        self.config.side = side;
        match Config::load() {
            Ok(mut stored) => {
                stored.side = side;
                if let Err(e) = stored.save() {
                    warning!("warning: could not save the side: {e:#}");
                }
            }
            Err(e) => warning!("warning: could not save the side: {e:#}"),
        }
    }

    fn command(&mut self, command: Command) -> (bool, String) {
        let reply = match command {
            Command::Toggle => {
                self.visible = !self.visible;
                self.publish();
                if self.visible {
                    "hints shown"
                } else {
                    "hints hidden"
                }
                .to_string()
            }
            Command::Resync => {
                self.tracker.request_resync();
                self.relearn_allowed = true;
                "resyncing from the board".to_string()
            }
            Command::Flip => {
                self.last_score = None;
                self.tracker.flip();
                let side = self.tracker.side();
                self.save_side(side);
                self.analysis_id += 1;
                self.latest = None;
                self.stop_engine();
                self.publish();
                format!("you now play {}; resyncing", side.name())
            }
            Command::Status => format!(
                "{} | you play {} | {} | hints {}",
                self.tracker.fen(),
                self.tracker.side().name(),
                if !self.watching {
                    "stopped"
                } else if self.calibrate_at.is_some() {
                    "calibrating"
                } else if self.lost {
                    "LOST SYNC"
                } else if self.board_hidden {
                    "looking for the board"
                } else if self.tracker.is_synced() {
                    "in sync"
                } else {
                    "waiting for the board"
                },
                if self.visible { "shown" } else { "hidden" }
            ),
            Command::Start => {
                if !self.watching {
                    self.watching = true;
                    self.tracker.request_resync();
                    self.relearn_allowed = true;
                    self.publish();
                }
                "watching the board".to_string()
            }
            Command::Stop => {
                self.watching = false;
                self.calibrate_at = None;
                self.analysis_id += 1;
                self.latest = None;
                self.searching = false;
                self.stop_engine();
                self.publish();
                "stopped watching; press Start to watch again".to_string()
            }
            Command::Calibrate => {
                self.watching = true;
                self.calibrate_at = Some(Instant::now() + CALIBRATE_DELAY);
                self.notice = None;
                self.publish();
                "calibrating: finding the board and learning the pieces".to_string()
            }
            Command::CopyFen => self.copy_fen(),
            Command::Quit => return (false, "stopping".to_string()),
        };
        (true, reply)
    }

    fn pgn(&self) -> Option<String> {
        let game = self.history.game()?;
        Some(games::pgn(
            &game,
            self.tracker.side().color(),
            &games::now().date,
            openings::name_of(self.history.positions()),
        ))
    }

    fn save_game(&mut self) {
        if !self.config.panel.save_games {
            return;
        }
        let Some(text) = self.pgn() else { return };
        if self.game_saved != self.history.games {
            self.game_saved = self.history.games;
            self.game_file = None;
        }
        let dir = games::games_dir();
        let path = self
            .game_file
            .get_or_insert_with(|| dir.join(format!("{}.pgn", games::now().file)))
            .clone();
        let written = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, text));
        if let Err(e) = written {
            warning!(
                "warning: could not save the game to {}: {e}",
                path.display()
            );
            self.config.panel.save_games = false;
        }
    }

    fn action(&mut self, action: Action) {
        match action {
            Action::CopyPgn => match self.pgn() {
                Some(text) if games::copy(&text) => self.set_notice("Copied the game (PGN)"),
                Some(_) => self.set_notice("Could not copy: install wl-clipboard"),
                None => self.set_notice("No moves to copy yet"),
            },
            Action::OpenLichess => {
                let url = games::lichess_url(
                    self.history.game().as_ref(),
                    &self.tracker.fen(),
                    self.tracker.side().color(),
                );
                if games::open(&url) {
                    self.set_notice("Opened the game on lichess");
                } else {
                    self.set_notice("Could not open the browser (xdg-open)");
                }
            }
            Action::OpenGames => {
                let dir = games::games_dir();
                std::fs::create_dir_all(&dir).ok();
                if games::open(&dir.to_string_lossy()) {
                    self.set_notice("Opened the saved games folder");
                } else {
                    self.set_notice("Could not open the folder (xdg-open)");
                }
            }
            Action::SelectBoard => {
                self.watching = true;
                self.set_notice("Drag a box around the board");
                self.pick_board();
            }
            Action::Media(key) => match &self.music {
                _ if self.media.state == MediaState::Missing => {
                    self.set_notice("Install playerctl to control music")
                }
                Some(music) => music.press(key),
                None => {}
            },
        }
        self.publish();
    }

    fn media_changed(&mut self, media: Media) {
        if self.media != media {
            self.media = media;
            self.publish_status();
        }
    }

    fn copy_fen(&mut self) -> String {
        let fen = self.tracker.fen();
        let copied = games::copy(&fen);
        if copied && !self.tracker.is_synced() {
            self.set_notice("Copied the last known position; it is not in sync");
        } else if copied {
            self.set_notice("Copied the position (FEN)");
        } else {
            self.set_notice("Could not copy: install wl-clipboard");
        }
        self.publish();
        if copied {
            format!("copied {fen}")
        } else {
            format!("error: could not run wl-copy (install wl-clipboard); the FEN is {fen}")
        }
    }

    fn stop_engine(&mut self) {
        self.engine.stop();
        self.searching = false;
    }

    fn period(&self) -> Duration {
        Duration::from_secs_f64(1.0 / self.config.detection.fps.clamp(0.5, 30.0))
    }

    fn position_changed(&mut self) {
        self.analysis_id += 1;
        self.latest = None;
        let pos = self.tracker.position();
        if !self.tracker.is_synced() || pos.legal_moves().is_empty() {
            self.stop_engine();
            self.publish();
            return;
        }
        let engine = &self.config.engine;
        let think_ms = if engine.think_ms == 0 && engine.elo != 0 {
            ENDLESS_FALLBACK_MS
        } else {
            engine.think_ms
        };
        let my_turn = self.tracker.is_my_turn();
        let requests = vec![Request {
            id: self.analysis_id,
            purpose: if my_turn {
                Purpose::Hint
            } else {
                Purpose::Eval
            },
            position: self.tracker.uci_position(),
            think_ms,
            lines: engine.lines.clamp(1, 3),
        }];
        self.engine.plan(requests);
        self.searching = true;
        self.publish();
    }

    fn analysis(&mut self, analysis: Analysis) {
        if analysis.id != self.analysis_id {
            return;
        }
        if analysis.done {
            self.searching = false;
        }
        let position = self.tracker.position().clone();
        let user = self.tracker.side().color();
        let Some(best) = analysis.lines.first().or(analysis.line.as_ref()) else {
            return;
        };
        self.history.analysed(&position, best);
        self.last_score = Some(for_color(best.score, position.turn(), user));
        let first = |a: Option<&Analysis>| {
            a.and_then(|a| a.line.as_ref())
                .and_then(|l| l.moves.first().cloned())
        };
        let new_move = first(Some(&analysis)) != first(self.latest.as_ref());
        if analysis.purpose == Purpose::Hint
            && (analysis.done || new_move)
            && let Some(line) = &analysis.line
        {
            say!(
                "Best: {} ({}, depth {})",
                san_line(&position, &line.moves, 3),
                line.score.label(),
                line.depth
            );
        }
        self.latest = Some(analysis);
        self.publish();
    }

    fn scene(&self) -> Scene {
        let mut scene = Scene::empty(self.tracker.side());
        scene.visible = !self.board_hidden && self.watching && self.calibrate_at.is_none();
        scene.hints = self.visible;
        scene.lost_sync = self.lost;
        scene.arrows = self.config.overlay.arrows;
        if !self.lost
            && self.tracker.is_my_turn()
            && let Some(line) = self.latest.as_ref().and_then(|a| a.line.as_ref())
        {
            if let Some(Ok(UciMove::Normal { from, to, .. })) =
                line.moves.first().map(|m| m.parse::<UciMove>())
            {
                scene.best = Some((from, to));
            }
            scene.label = Some(line.score.label());
        }
        scene
    }

    fn publish(&mut self) {
        self.publish_status();
        let scene = self.scene();
        if self.scene.as_ref() == Some(&scene) {
            return;
        }
        self.track_shown_marks(&scene);
        if let Some(overlay) = &self.overlay {
            overlay.send(OverlayMsg::Scene(scene.clone())).ok();
        }
        self.scene = Some(scene);
    }

    fn track_shown_marks(&mut self, scene: &Scene) {
        let marks: Vec<Mark> = if self.overlay.is_some() {
            scene.marks()
        } else {
            Vec::new()
        };
        let unchanged = self
            .shown
            .iter()
            .any(|s| s.hidden_at.is_none() && s.marks == marks && s.side == scene.side);
        if unchanged || (marks.is_empty() && self.shown.iter().all(|s| s.hidden_at.is_some())) {
            return;
        }
        let now = Instant::now();
        for shown in &mut self.shown {
            shown.hidden_at.get_or_insert(now);
        }
        if !marks.is_empty() {
            self.shown.push(ShownMarks {
                marks,
                side: scene.side,
                hidden_at: None,
            });
        }
        self.rebuild_mask();
    }

    fn expire_mask(&mut self) {
        let now = Instant::now();
        let count = self.shown.len();
        self.shown.retain(|s| {
            s.hidden_at
                .is_none_or(|t| now.duration_since(t) < MASK_LINGER)
        });
        if self.shown.len() != count {
            self.rebuild_mask();
        }
    }

    fn rebuild_mask(&mut self) {
        if self.shown.is_empty() {
            self.mask = None;
            return;
        }
        let mut mask = vec![false; FEATURE_BOARD * FEATURE_BOARD];
        for shown in &self.shown {
            let part = overlay::marks_mask(&shown.marks, shown.side, FEATURE_BOARD as u32);
            for (m, p) in mask.iter_mut().zip(part) {
                *m |= p;
            }
        }
        self.mask = Some(mask);
    }
}

fn run_session(mut session: Session, rx: mpsc::Receiver<Event>) -> Result<()> {
    say!(
        "Watching the board as {}. Commands: t = toggle, r = resync, f = flip, s = status, q = quit.",
        session.tracker.side().name()
    );
    let engine = &session.config.engine;
    say!(
        "Stockfish: {} threads, {} MB, {} per move",
        engine.effective_threads(),
        engine.effective_hash_mb(),
        seconds_label(engine.think_ms)
    );
    let mut period = session.period();
    let mut next_tick = Instant::now();
    loop {
        let wait = next_tick.saturating_duration_since(Instant::now());
        match rx.recv_timeout(wait) {
            Ok(Event::Engine(EngineEvent::Analysis(a))) => session.analysis(a),
            Ok(Event::Engine(EngineEvent::Failed(message))) => return Err(anyhow!(message)),
            Ok(Event::Setting(setting)) => {
                session.setting(setting);
                period = session.period();
            }
            Ok(Event::Action(action)) => session.action(action),
            Ok(Event::Picked(picked)) => session.picked(picked),
            Ok(Event::Media(media)) => session.media_changed(media),
            Ok(Event::Command(command, reply)) => {
                let (keep_going, text) = session.command(command);
                match reply {
                    Some(reply) => {
                        reply.send(text).ok();
                    }
                    None => say!("{text}"),
                }
                if !keep_going {
                    return Ok(());
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                session.tick()?;
                session.publish_status();
                next_tick += period;
                let now = Instant::now();
                if next_tick < now {
                    next_tick = now + period;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}
