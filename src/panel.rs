use crate::capture::Rect;
use crate::config::{Config, EngineConfig, Side};
use crate::engine::Stats;
use crate::ipc::Command;
use crate::media::{Media, MediaKey};
use crate::overlay::load_font;
use crate::perf::PerfStats;
use crate::terminal::LogLine;
use crate::ui::{Area, Colors, Part, Ui, shades};
use crate::widgets;
use ab_glyph::FontArc;
use std::time::Instant;
use tiny_skia::{Pixmap, PixmapPaint, Transform};

pub(crate) const THINK_STOPS: [u64; 17] = [
    100, 250, 500, 750, 1000, 1500, 2000, 3000, 4000, 5000, 7500, 10_000, 15_000, 20_000, 30_000,
    45_000, 60_000,
];

pub(crate) const MAX_THREADS: u32 = 16;

pub(crate) const MEMORY_STOPS: [u32; 11] =
    [256, 384, 512, 768, 1024, 1536, 2048, 3072, 4096, 6144, 8192];

pub(crate) const ENDLESS_FALLBACK_MS: u64 = 2000;

pub(crate) const UNLIMITED_OFF_MS: u64 = 1000;

pub(crate) const READ_SPEEDS: [u32; 5] = [2, 4, 8, 15, 30];

pub(crate) const CONFIRM_CHOICES: [(u32, &str); 3] = [(1, "Fast"), (2, "Normal"), (3, "Safe")];

pub(crate) const OPACITIES: [u32; 5] = [100, 90, 80, 70, 60];

pub(crate) const SCALES: [u32; 4] = [90, 100, 115, 130];

pub(crate) const ELO_MIN: u32 = 600;

pub(crate) const ELO_MAX: u32 = 3000;

pub(crate) const ELO_STEP: u32 = 100;

pub(crate) const ELO_STEPS: usize = ((ELO_MAX - ELO_MIN) / ELO_STEP) as usize + 1;

const APPROXIMATE_BELOW: u32 = 1320;

pub(crate) const MAX_LINES: u32 = 3;

const BAR_SETTLED: f32 = 0.002;

const MARGIN: i32 = 16;

const TOP_MARGIN: i32 = 56;

const GAP: i32 = 18;

pub(crate) const PART_W: f32 = 360.0;

pub(crate) const PART_GAP: f32 = 12.0;

pub(crate) const PANEL_PAD: f32 = 12.0;

pub(crate) const HEADER_H: f32 = 56.0;

pub(crate) const DOCK_ITEMS: usize = 9;

pub(crate) const DOCK_COLUMN: usize = 5;

const PANEL_COLUMNS: [usize; 4] = [2, 1, 3, 4];

const PANEL_ORDER: [Widget; 7] = [
    Widget::Position,
    Widget::Lines,
    Widget::Engine,
    Widget::Game,
    Widget::Performance,
    Widget::Music,
    Widget::Terminal,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Widget {
    Bar,
    Dock,
    Position,
    Lines,
    Engine,
    Game,
    Performance,
    Terminal,
    Music,
    Toast,
    Settings,
    Panel,
}

impl Widget {
    pub const COUNT: usize = 12;

    pub const OPTIONAL: [Widget; 8] = [
        Widget::Position,
        Widget::Lines,
        Widget::Engine,
        Widget::Game,
        Widget::Performance,
        Widget::Terminal,
        Widget::Music,
        Widget::Dock,
    ];

    const ORDER: [Widget; 12] = [
        Widget::Panel,
        Widget::Bar,
        Widget::Dock,
        Widget::Position,
        Widget::Lines,
        Widget::Performance,
        Widget::Engine,
        Widget::Music,
        Widget::Game,
        Widget::Terminal,
        Widget::Settings,
        Widget::Toast,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn key(self) -> &'static str {
        match self {
            Widget::Bar => "bar",
            Widget::Dock => "dock",
            Widget::Position => "position",
            Widget::Lines => "lines",
            Widget::Engine => "engine",
            Widget::Game => "game",
            Widget::Performance => "performance",
            Widget::Terminal => "terminal",
            Widget::Music => "music",
            Widget::Toast => "toast",
            Widget::Settings => "settings",
            Widget::Panel => "panel",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Widget::Bar => "Top bar",
            Widget::Dock => "Controls",
            Widget::Position => "Position",
            Widget::Lines => "Engine lines",
            Widget::Engine => "Engine",
            Widget::Game => "Game",
            Widget::Performance => "Performance",
            Widget::Terminal => "Terminal",
            Widget::Music => "Music",
            Widget::Toast => "Notices",
            Widget::Settings => "Settings",
            Widget::Panel => "One panel",
        }
    }

    fn left_side(self) -> bool {
        matches!(
            self,
            Widget::Position | Widget::Performance | Widget::Music | Widget::Terminal
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Good,
    Busy,
    Bad,
    Off,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TopLine {
    pub score: String,
    pub moves: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelStatus {
    pub health: Health,
    pub state: String,
    pub side: Side,
    pub my_turn: bool,
    pub watching: bool,
    pub hints: bool,
    pub label: Option<String>,
    pub eval: Option<f32>,
    pub best: Option<String>,
    pub opening: Option<String>,
    pub eco: Option<String>,
    pub move_number: u32,
    pub lines: Vec<TopLine>,
    pub wdl: Option<[u32; 3]>,
    pub graph: Vec<f32>,
    pub stats: Option<Stats>,
    pub log: Vec<LogLine>,
    pub engine_log: Vec<LogLine>,
    pub engine_name: String,
    pub thinking: bool,
    pub moves: Vec<String>,
    pub material: i32,
    pub perf: PerfStats,
    pub media: Media,
    pub notice: Option<String>,
}

impl PanelStatus {
    pub fn starting(side: Side) -> PanelStatus {
        PanelStatus {
            health: Health::Busy,
            state: "Starting".to_string(),
            side,
            my_turn: false,
            watching: true,
            hints: true,
            label: None,
            eval: None,
            best: None,
            opening: None,
            eco: None,
            move_number: 1,
            lines: Vec::new(),
            wdl: None,
            graph: Vec::new(),
            stats: None,
            log: Vec::new(),
            engine_log: Vec::new(),
            engine_name: "Stockfish".to_string(),
            thinking: false,
            moves: Vec::new(),
            material: 0,
            perf: PerfStats::default(),
            media: Media::default(),
            notice: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Setting {
    ThinkMs(u64),
    Threads(u32),
    HashMb(u32),
    Elo(u32),
    Colors(Colors),
    Badge(bool),
    StartFolded(bool),
    Lines(u32),
    Arrows(bool),
    SaveGames(bool),
    Show(Widget, bool),
    Place(Widget, Option<[i32; 2]>),
    ResetLayout,
    Locked(bool),
    CardOpacity(u32),
    Scale(u32),
    ReadFps(u32),
    Confirm(u32),
    OnePanel(bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanelAction {
    Command(Command),
    Setting(Setting),
    Do(Action),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    CopyPgn,
    OpenLichess,
    OpenGames,
    SelectBoard,
    Media(MediaKey),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Engine,
    Board,
    Widgets,
    Look,
    Games,
}

pub(crate) const SECTIONS: [(Section, &str); 5] = [
    (Section::Engine, "Engine"),
    (Section::Board, "Board"),
    (Section::Widgets, "Widgets"),
    (Section::Look, "Look"),
    (Section::Games, "Games"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knob {
    Strength,
    Think,
    Threads,
    Memory,
}

fn nearest<T: Copy + Into<u64>>(stops: &[T], value: u64) -> usize {
    stops
        .iter()
        .enumerate()
        .min_by_key(|(_, stop)| Into::<u64>::into(**stop).abs_diff(value))
        .map_or(0, |(i, _)| i)
}

impl Knob {
    pub(crate) fn stops(self) -> usize {
        match self {
            Knob::Strength => ELO_STEPS + 1,
            Knob::Think => THINK_STOPS.len(),
            Knob::Threads => MAX_THREADS as usize,
            Knob::Memory => MEMORY_STOPS.len(),
        }
    }

    pub(crate) fn setting(self, index: usize) -> Setting {
        let i = index.min(self.stops() - 1);
        match self {
            Knob::Strength => Setting::Elo(index_elo(i)),
            Knob::Think => Setting::ThinkMs(THINK_STOPS[i]),
            Knob::Threads => Setting::Threads(i as u32 + 1),
            Knob::Memory => Setting::HashMb(MEMORY_STOPS[i]),
        }
    }

    pub(crate) fn current(self, s: &PanelSettings) -> Setting {
        match self {
            Knob::Strength => Setting::Elo(s.elo),
            Knob::Think => Setting::ThinkMs(s.think_ms),
            Knob::Threads => Setting::Threads(s.threads),
            Knob::Memory => Setting::HashMb(s.hash_mb),
        }
    }

    pub(crate) fn index(self, s: &PanelSettings) -> usize {
        match self {
            Knob::Strength => elo_index(s.elo),
            Knob::Think if s.think_ms == 0 => THINK_STOPS.len() - 1,
            Knob::Think => nearest(&THINK_STOPS, s.think_ms),
            Knob::Threads => (s.effective_threads().clamp(1, MAX_THREADS) - 1) as usize,
            Knob::Memory => nearest(&MEMORY_STOPS, s.effective_hash_mb() as u64),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Button,
    Slider,
    Handle,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Target {
    Minimize,
    OpenSettings,
    CloseSettings,
    Section(Section),
    Part(Part),
    Slider(Knob),
    Act(PanelAction),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelSettings {
    pub think_ms: u64,
    pub threads: u32,
    pub hash_mb: u32,
    pub elo: u32,
    pub auto_threads: u32,
    pub auto_hash_mb: u32,
    pub cpus: u32,
    pub colors: Colors,
    pub badge: bool,
    pub start_folded: bool,
    pub lines: u32,
    pub arrows: bool,
    pub save_games: bool,
    pub locked: bool,
    pub card_opacity: u32,
    pub scale: u32,
    pub read_fps: u32,
    pub confirm: u32,
    pub one_panel: bool,
    pub shown: [bool; Widget::COUNT],
    pub at: [Option<[i32; 2]>; Widget::COUNT],
}

impl PanelSettings {
    pub fn from_config(config: &Config) -> PanelSettings {
        let auto = EngineConfig {
            threads: 0,
            hash_mb: 0,
            ..config.engine.clone()
        };
        let panel = &config.panel;
        let mut shown = [true; Widget::COUNT];
        let mut at = [None; Widget::COUNT];
        for widget in Widget::OPTIONAL {
            let saved = panel.widgets.get(widget.key());
            shown[widget.index()] = saved.is_none_or(|w| w.show);
        }
        for widget in Widget::ORDER {
            at[widget.index()] = panel.widgets.get(widget.key()).and_then(|w| w.at);
        }
        PanelSettings {
            think_ms: config.engine.think_ms,
            threads: config.engine.threads,
            hash_mb: config.engine.hash_mb,
            elo: config.engine.elo,
            auto_threads: auto.effective_threads(),
            auto_hash_mb: auto.effective_hash_mb(),
            cpus: std::thread::available_parallelism()
                .map(|n| n.get() as u32)
                .unwrap_or(2),
            colors: Colors {
                background: panel.background,
                buttons: panel.buttons,
                highlight: panel.highlight,
                text: panel.text,
                hints: config.overlay.color,
            },
            badge: config.overlay.badge,
            start_folded: panel.start_folded,
            lines: config.engine.lines.clamp(1, MAX_LINES),
            arrows: config.overlay.arrows,
            save_games: panel.save_games,
            locked: panel.locked,
            card_opacity: panel.card_opacity.clamp(40, 100),
            scale: panel.scale.clamp(80, 150),
            read_fps: (config.detection.fps.round() as u32).clamp(1, 30),
            confirm: config.detection.stable_frames.clamp(1, 3),
            one_panel: panel.one_panel,
            shown,
            at,
        }
    }

    pub fn shows(&self, widget: Widget) -> bool {
        self.shown[widget.index()]
    }

    pub fn effective_threads(&self) -> u32 {
        if self.threads == 0 {
            self.auto_threads
        } else {
            self.threads
        }
    }

    pub fn effective_hash_mb(&self) -> u32 {
        if self.hash_mb == 0 {
            self.auto_hash_mb
        } else {
            self.hash_mb
        }
    }
}

pub fn elo_label(elo: u32) -> String {
    match elo {
        0 => "Max".to_string(),
        e if e < APPROXIMATE_BELOW => format!("~{e} Elo"),
        e => format!("{e} Elo"),
    }
}

pub(crate) fn elo_index(elo: u32) -> usize {
    if elo == 0 {
        ELO_STEPS
    } else {
        ((elo.clamp(ELO_MIN, ELO_MAX) - ELO_MIN) / ELO_STEP) as usize
    }
}

fn index_elo(index: usize) -> u32 {
    if index >= ELO_STEPS {
        0
    } else {
        ELO_MIN + ELO_STEP * index as u32
    }
}

pub fn memory_label(mb: u32) -> String {
    if mb >= 1024 && mb.is_multiple_of(1024) {
        format!("{} GB", mb / 1024)
    } else if mb >= 1024 {
        format!("{:.1} GB", mb as f32 / 1024.0)
    } else {
        format!("{mb} MB")
    }
}

pub fn count_label(n: u64) -> String {
    let n = n as f64;
    if n >= 1e9 {
        format!("{:.1}B", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.1}M", n / 1e6)
    } else if n >= 1e3 {
        format!("{:.0}k", n / 1e3)
    } else {
        format!("{n:.0}")
    }
}

pub fn hash_label(permille: u32) -> String {
    if permille < 100 {
        format!("{:.1}%", permille as f32 / 10.0)
    } else {
        format!("{:.0}%", permille as f32 / 10.0)
    }
}

pub fn seconds_label(ms: u64) -> String {
    if ms == 0 {
        return "No limit".to_string();
    }
    if ms >= 60_000 && ms.is_multiple_of(60_000) {
        return format!("{} min", ms / 60_000);
    }
    if ms >= 10_000 && ms.is_multiple_of(1000) {
        return format!("{} s", ms / 1000);
    }
    let s = ms as f64 / 1000.0;
    if (s * 10.0).fract() == 0.0 {
        format!("{s:.1} s")
    } else {
        format!("{s:.2} s")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spot {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Spot {
    fn overlaps(&self, other: &Spot) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }

    fn inside(&self, screen: (i32, i32)) -> bool {
        self.x >= MARGIN
            && self.y >= MARGIN
            && self.x + self.w <= screen.0 - MARGIN
            && self.y + self.h <= screen.1 - MARGIN
    }

    fn clamped(mut self, screen: (i32, i32)) -> Spot {
        self.x = self.x.clamp(0, (screen.0 - self.w).max(0));
        self.y = self.y.clamp(0, (screen.1 - self.h).max(0));
        self
    }
}

fn free(spot: Spot, placed: &[Spot], screen: (i32, i32)) -> bool {
    spot.inside(screen) && !placed.iter().any(|p| p.overlaps(&spot))
}

#[derive(Default)]
struct Input {
    targets: Vec<(Area, Target)>,
    hover: Option<Target>,
    pressed: Option<Target>,
}

#[derive(Clone)]
pub(crate) struct Fonts {
    pub(crate) bold: Option<FontArc>,
    pub(crate) regular: Option<FontArc>,
    pub(crate) mono: Option<FontArc>,
}

pub struct Panel {
    pub settings: PanelSettings,
    pub status: PanelStatus,
    pub minimized: bool,
    pub settings_open: bool,
    pub section: Section,
    pub part: Part,
    pub display_hz: Option<u32>,
    pub(crate) dock_columns: usize,
    pub(crate) panel_columns: usize,
    pub(crate) fonts: Fonts,
    input: Vec<Input>,
    hover_part: Option<Widget>,
    pressed_part: Option<Widget>,
    cache: Vec<Option<(f32, Pixmap)>>,
    pub(crate) sliders: Vec<(Knob, Area)>,
    pub(crate) sliding: Option<(Knob, usize)>,
    pub(crate) shown_eval: f32,
    pub(crate) thinking_since: Option<Instant>,
}

impl Panel {
    pub fn new(settings: PanelSettings, status: PanelStatus) -> Panel {
        Panel {
            minimized: settings.start_folded,
            settings,
            status,
            settings_open: false,
            section: Section::Engine,
            part: Part::Background,
            display_hz: None,
            dock_columns: DOCK_ITEMS,
            panel_columns: 2,
            fonts: Fonts {
                bold: load_font("sans-serif:bold"),
                regular: load_font("sans-serif"),
                mono: load_font("monospace"),
            },
            input: (0..Widget::COUNT).map(|_| Input::default()).collect(),
            hover_part: None,
            pressed_part: None,
            cache: (0..Widget::COUNT).map(|_| None).collect(),
            sliders: Vec::new(),
            sliding: None,
            shown_eval: 0.5,
            thinking_since: None,
        }
    }

    pub fn zoom(&self) -> f32 {
        self.settings.scale.clamp(80, 150) as f32 / 100.0
    }

    pub fn visible(&self) -> Vec<Widget> {
        let mut out = Vec::new();
        if self.minimized {
            out.push(Widget::Bar);
        } else if self.settings.one_panel {
            out.push(Widget::Panel);
        } else {
            out.push(Widget::Bar);
            out.extend(
                Widget::OPTIONAL
                    .into_iter()
                    .filter(|w| self.settings.shows(*w)),
            );
        }
        if self.settings_open {
            out.push(Widget::Settings);
        }
        if self.status.notice.is_some() {
            out.push(Widget::Toast);
        }
        out
    }

    pub fn size(&self, widget: Widget) -> (u32, u32) {
        let (w, h) = widgets::base_size(self, widget);
        let zoom = self.zoom();
        ((w * zoom).ceil() as u32, (h * zoom).ceil() as u32)
    }

    pub(crate) fn in_panel(&self, widget: Widget) -> bool {
        self.settings.one_panel
            && !self.minimized
            && (widget == Widget::Bar || widget == Widget::Dock || PANEL_ORDER.contains(&widget))
    }

    pub(crate) fn content_width(&self) -> f32 {
        let n = self.panel_columns.max(1) as f32;
        n * PART_W + (n - 1.0) * PART_GAP
    }

    pub(crate) fn arrange(&mut self, columns: usize) {
        let before = (self.panel_columns, self.dock_columns);
        self.panel_columns = columns.max(1);
        self.dock_columns = widgets::dock_fit(self.content_width());
        if before != (self.panel_columns, self.dock_columns) {
            self.forget_all();
        }
    }

    pub(crate) fn parts(&self) -> Vec<(Widget, Area)> {
        let n = self.panel_columns.max(1);
        let content = self.content_width();
        let mut parts = vec![(
            Widget::Bar,
            Area::new(PANEL_PAD, PANEL_PAD, content, HEADER_H),
        )];
        let top = PANEL_PAD + HEADER_H + PART_GAP;
        let mut heights = vec![top; n];
        for widget in PANEL_ORDER {
            if !self.settings.shows(widget) {
                continue;
            }
            let (_, h) = widgets::base_size(self, widget);
            let column = (0..n)
                .min_by(|a, b| heights[*a].total_cmp(&heights[*b]))
                .unwrap_or(0);
            parts.push((
                widget,
                Area::new(
                    PANEL_PAD + column as f32 * (PART_W + PART_GAP),
                    heights[column],
                    PART_W,
                    h,
                ),
            ));
            heights[column] += h + PART_GAP;
        }
        let bottom = heights.iter().copied().fold(top, f32::max);
        if self.settings.shows(Widget::Dock) {
            let (w, h) = widgets::base_size(self, Widget::Dock);
            parts.push((
                Widget::Dock,
                Area::new(PANEL_PAD + ((content - w) / 2.0).max(0.0), bottom, w, h),
            ));
        }
        parts
    }

    pub(crate) fn panel_size(&self) -> (f32, f32) {
        let bottom = self
            .parts()
            .iter()
            .map(|(_, a)| a.y + a.h)
            .fold(0.0, f32::max);
        (self.content_width() + 2.0 * PANEL_PAD, bottom + PANEL_PAD)
    }

    fn forget(&mut self, widget: Widget) {
        self.cache[widget.index()] = None;
    }

    fn forget_all(&mut self) {
        for slot in &mut self.cache {
            *slot = None;
        }
    }

    pub fn set_display_hz(&mut self, hz: Option<u32>) -> bool {
        if self.display_hz == hz {
            return false;
        }
        self.display_hz = hz;
        self.forget(Widget::Performance);
        true
    }

    pub fn set_status(&mut self, status: PanelStatus) -> bool {
        if self.status == status {
            return false;
        }
        for widget in PANEL_ORDER.into_iter().chain([Widget::Bar, Widget::Dock]) {
            if widgets::changed(widget, &self.status, &status) {
                self.forget(widget);
            }
        }
        self.thinking_since = if status.thinking {
            self.thinking_since.or_else(|| Some(Instant::now()))
        } else {
            None
        };
        self.status = status;
        true
    }

    fn target_eval(&self) -> f32 {
        self.status.eval.unwrap_or(0.5).clamp(0.0, 1.0)
    }

    pub(crate) fn shows_thinking(&self) -> bool {
        self.status.thinking
    }

    pub fn eval_moving(&self) -> bool {
        (self.shown_eval - self.target_eval()).abs() > BAR_SETTLED
    }

    pub fn animating(&self) -> bool {
        self.eval_moving() || self.shows_thinking()
    }

    pub fn animate(&mut self) -> bool {
        if self.eval_moving() {
            self.forget(Widget::Position);
        }
        if self.shows_thinking() {
            self.forget(Widget::Engine);
        }
        let target = self.target_eval();
        self.shown_eval += (target - self.shown_eval) * 0.22;
        if (self.shown_eval - target).abs() <= BAR_SETTLED {
            self.shown_eval = target;
            return self.shows_thinking();
        }
        true
    }

    pub fn render(&mut self, widget: Widget, scale: f32) -> Option<Pixmap> {
        if widget != Widget::Panel {
            return self.render_one(widget, scale);
        }
        let mut base = self.render_one(Widget::Panel, scale)?;
        let zoom = self.zoom();
        for (part, area) in self.parts() {
            let (w, h) = self.size(part);
            let expected = (
                (w as f32 * scale).round().max(1.0) as u32,
                (h as f32 * scale).round().max(1.0) as u32,
            );
            let fresh = self.cache[part.index()]
                .as_ref()
                .is_some_and(|(s, p)| *s == scale && (p.width(), p.height()) == expected);
            if !fresh {
                let pixmap = self.render_one(part, scale)?;
                self.cache[part.index()] = Some((scale, pixmap));
            }
            let (_, pixmap) = self.cache[part.index()].as_ref()?;
            base.draw_pixmap(
                (area.x * zoom * scale).round() as i32,
                (area.y * zoom * scale).round() as i32,
                pixmap.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
        Some(base)
    }

    fn render_one(&mut self, widget: Widget, scale: f32) -> Option<Pixmap> {
        let (w, h) = self.size(widget);
        let pixmap = Pixmap::new(
            (w as f32 * scale).round().max(1.0) as u32,
            (h as f32 * scale).round().max(1.0) as u32,
        )?;
        let fonts = self.fonts.clone();
        let alpha = match widget {
            Widget::Settings | Widget::Toast => self.settings.card_opacity.max(97),
            _ => self.settings.card_opacity,
        } as f32
            / 100.0;
        let mut ui = Ui {
            pixmap,
            scale: scale * self.zoom(),
            bold: fonts.bold.as_ref(),
            regular: fonts.regular.as_ref(),
            mono: fonts.mono.as_ref(),
            hover: self.input[widget.index()].hover,
            targets: Vec::new(),
            c: shades(&self.settings.colors, alpha),
        };
        let mut sliders = Vec::new();
        widgets::draw(self, widget, &mut ui, &mut sliders);
        if widget == Widget::Settings {
            self.sliders = sliders;
        }
        self.input[widget.index()].targets = ui.targets;
        Some(ui.pixmap)
    }

    fn target_at(&self, widget: Widget, x: f64, y: f64) -> Option<Target> {
        let zoom = self.zoom() as f64;
        let (x, y) = (x / zoom, y / zoom);
        self.input[widget.index()]
            .targets
            .iter()
            .find(|(area, _)| area.contains(x, y))
            .map(|(_, target)| *target)
    }

    fn locate(&self, x: f64, y: f64) -> Option<(Widget, f64, f64)> {
        let zoom = self.zoom() as f64;
        self.parts()
            .into_iter()
            .find(|(_, a)| a.contains(x / zoom, y / zoom))
            .map(|(part, a)| (part, x - a.x as f64 * zoom, y - a.y as f64 * zoom))
    }

    fn offset_of(&self, part: Widget) -> (f64, f64) {
        let zoom = self.zoom() as f64;
        self.parts()
            .into_iter()
            .find(|(w, _)| *w == part)
            .map_or((0.0, 0.0), |(_, a)| (a.x as f64 * zoom, a.y as f64 * zoom))
    }

    pub fn hover_at(&mut self, widget: Widget, x: f64, y: f64) -> bool {
        if widget != Widget::Panel {
            return self.hover_one(widget, x, y);
        }
        let found = self.locate(x, y);
        let part = found.map(|(p, _, _)| p);
        let mut changed = false;
        if self.hover_part != part {
            if let Some(old) = self.hover_part
                && self.leave_one(old)
            {
                self.forget(old);
                changed = true;
            }
            self.hover_part = part;
        }
        if let Some((part, px, py)) = found
            && self.hover_one(part, px, py)
        {
            self.forget(part);
            changed = true;
        }
        changed
    }

    fn hover_one(&mut self, widget: Widget, x: f64, y: f64) -> bool {
        let target = self.target_at(widget, x, y);
        let input = &mut self.input[widget.index()];
        let changed = target != input.hover;
        input.hover = target;
        changed
    }

    pub fn over_target(&self, widget: Widget) -> bool {
        if widget == Widget::Panel {
            return self.hover_part.is_some_and(|p| self.over_target(p));
        }
        self.input[widget.index()]
            .hover
            .is_some_and(|t| !(self.minimized && t == Target::Minimize))
    }

    pub fn leave(&mut self, widget: Widget) -> bool {
        if widget != Widget::Panel {
            return self.leave_one(widget);
        }
        let Some(part) = self.hover_part.take() else {
            return false;
        };
        let changed = self.leave_one(part);
        if changed {
            self.forget(part);
        }
        changed
    }

    fn leave_one(&mut self, widget: Widget) -> bool {
        self.input[widget.index()].hover.take().is_some()
    }

    pub fn press(&mut self, widget: Widget, x: f64, y: f64) -> Press {
        if widget != Widget::Panel {
            return self.press_one(widget, x, y);
        }
        match self.locate(x, y) {
            Some((part, px, py)) => {
                self.pressed_part = Some(part);
                self.press_one(part, px, py)
            }
            None if self.settings.locked => Press::Nothing,
            None => Press::Handle,
        }
    }

    fn press_one(&mut self, widget: Widget, x: f64, y: f64) -> Press {
        let target = self.target_at(widget, x, y);
        self.input[widget.index()].pressed = target;
        match target {
            None if self.settings.locked => Press::Nothing,
            None => Press::Handle,
            Some(Target::Minimize) if self.minimized && !self.settings.locked => Press::Handle,
            Some(Target::Slider(_)) => {
                self.slide(widget, x);
                Press::Slider
            }
            Some(_) => Press::Button,
        }
    }

    pub fn cancel_press(&mut self, widget: Widget) {
        let widget = if widget == Widget::Panel {
            match self.pressed_part.take() {
                Some(part) => part,
                None => return,
            }
        } else {
            widget
        };
        self.input[widget.index()].pressed = None;
        self.sliding = None;
    }

    pub fn slide(&mut self, widget: Widget, x: f64) -> bool {
        let Some(Target::Slider(knob)) = self.input[widget.index()].pressed else {
            return false;
        };
        let Some(track) = self
            .sliders
            .iter()
            .find(|(k, _)| *k == knob)
            .map(|(_, area)| *area)
        else {
            return false;
        };
        let x = (x / self.zoom() as f64) as f32;
        let t = ((x - track.x) / track.w).clamp(0.0, 1.0);
        let index = (t * (knob.stops() - 1) as f32).round() as usize;
        let changed = self.sliding != Some((knob, index));
        self.sliding = Some((knob, index));
        changed
    }

    pub fn release(&mut self, widget: Widget, x: f64, y: f64) -> Option<PanelAction> {
        if widget != Widget::Panel {
            return self.release_one(widget, x, y);
        }
        let part = self.pressed_part.take()?;
        let (ox, oy) = self.offset_of(part);
        let action = self.release_one(part, x - ox, y - oy);
        self.forget_all();
        action
    }

    fn release_one(&mut self, widget: Widget, x: f64, y: f64) -> Option<PanelAction> {
        let pressed = self.input[widget.index()].pressed.take();
        if let Some(Target::Slider(knob)) = pressed {
            let (_, index) = self.sliding.take()?;
            let setting = knob.setting(index);
            if setting == knob.current(&self.settings) {
                return None;
            }
            self.apply(setting);
            return Some(PanelAction::Setting(setting));
        }
        let target = self.target_at(widget, x, y)?;
        if pressed != Some(target) {
            return None;
        }
        self.input[widget.index()].hover = None;
        match target {
            Target::Minimize => {
                self.minimized = !self.minimized;
                if self.minimized {
                    self.settings_open = false;
                }
                None
            }
            Target::OpenSettings => {
                self.settings_open = !self.settings_open;
                None
            }
            Target::CloseSettings => {
                self.settings_open = false;
                None
            }
            Target::Section(section) => {
                self.section = section;
                None
            }
            Target::Part(part) => {
                self.part = part;
                None
            }
            Target::Slider(_) => None,
            Target::Act(action) => {
                if let PanelAction::Setting(setting) = action {
                    self.apply(setting);
                }
                Some(action)
            }
        }
    }

    pub fn apply(&mut self, setting: Setting) {
        self.forget_all();
        let s = &mut self.settings;
        match setting {
            Setting::ThinkMs(v) => s.think_ms = v,
            Setting::Threads(v) => s.threads = v,
            Setting::HashMb(v) => s.hash_mb = v,
            Setting::Elo(v) => s.elo = v,
            Setting::Colors(v) => s.colors = v,
            Setting::Badge(v) => s.badge = v,
            Setting::StartFolded(v) => s.start_folded = v,
            Setting::Lines(v) => s.lines = v.clamp(1, MAX_LINES),
            Setting::Arrows(v) => s.arrows = v,
            Setting::SaveGames(v) => s.save_games = v,
            Setting::Show(widget, v) => s.shown[widget.index()] = v,
            Setting::Place(widget, at) => s.at[widget.index()] = at,
            Setting::ResetLayout => s.at = [None; Widget::COUNT],
            Setting::Locked(v) => s.locked = v,
            Setting::CardOpacity(v) => s.card_opacity = v.clamp(40, 100),
            Setting::Scale(v) => s.scale = v.clamp(80, 150),
            Setting::ReadFps(v) => s.read_fps = v.clamp(1, 30),
            Setting::Confirm(v) => s.confirm = v.clamp(1, 3),
            Setting::OnePanel(v) => s.one_panel = v,
        }
    }

    pub fn layout(&mut self, screen: (i32, i32), board: Rect) -> Vec<(Widget, [i32; 2])> {
        let visible = self.visible();
        let board = Spot {
            x: board.x,
            y: board.y,
            w: board.w as i32,
            h: board.h as i32,
        };
        if !visible.contains(&Widget::Panel) && self.settings.at[Widget::Dock.index()].is_none() {
            self.dock_columns = DOCK_ITEMS;
        }
        let mut placed = vec![board];
        let mut spots: Vec<(Widget, Spot)> = Vec::new();
        if visible.contains(&Widget::Panel) {
            let spot = self.panel_spot(screen, board);
            placed.push(spot);
            spots.push((Widget::Panel, spot));
        }
        for widget in Widget::ORDER {
            if widget == Widget::Panel {
                continue;
            }
            let Some([x, y]) = self.settings.at[widget.index()] else {
                continue;
            };
            if !visible.contains(&widget) {
                continue;
            }
            if widget == Widget::Dock
                && self.dock_columns == DOCK_ITEMS
                && x + self.size(widget).0 as i32 > screen.0
            {
                self.dock_columns = DOCK_COLUMN;
            }
            let spot = self.sized(widget, x, y).clamped(screen);
            if !floating(widget) {
                placed.push(spot);
            }
            spots.push((widget, spot));
        }
        let mut later = Vec::new();
        for widget in Widget::ORDER {
            if !visible.contains(&widget) || spots.iter().any(|(w, _)| *w == widget) {
                continue;
            }
            let spot = match widget {
                Widget::Settings => self.settings_spot(screen, board, &placed),
                Widget::Toast => self.toast_spot(screen, board, &placed, &spots),
                Widget::Bar | Widget::Dock => {
                    let (w, h) = self.size(widget);
                    let (w, h) = (w as i32, h as i32);
                    let x = board.x + board.w / 2 - w / 2;
                    let above = self.sized(widget, x, board.y - GAP - h);
                    let below = self.sized(widget, x, board.y + board.h + GAP);
                    let bottom = self.sized(widget, x, screen.1 - MARGIN - h);
                    let wishes = if widget == Widget::Bar {
                        vec![above, below]
                    } else {
                        vec![below, bottom]
                    };
                    match wishes.into_iter().find(|s| free(*s, &placed, screen)) {
                        Some(spot) => spot,
                        None if widget == Widget::Dock => {
                            later.push(widget);
                            continue;
                        }
                        None => self.column_spot(widget, screen, board, &placed),
                    }
                }
                _ => self.column_spot(widget, screen, board, &placed),
            };
            if !floating(widget) {
                placed.push(spot);
            }
            spots.push((widget, spot));
        }
        for widget in later {
            self.dock_columns = DOCK_COLUMN;
            let spot = self.column_spot(widget, screen, board, &placed);
            placed.push(spot);
            spots.push((widget, spot));
        }
        let covers: Vec<Spot> = spots
            .iter()
            .filter(|(w, _)| floating(*w))
            .map(|(_, spot)| *spot)
            .collect();
        spots.retain(|(w, spot)| floating(*w) || !covers.iter().any(|c| c.overlaps(spot)));
        let layout: Vec<(Widget, [i32; 2])> = visible
            .into_iter()
            .filter_map(|w| {
                spots
                    .iter()
                    .find(|(s, _)| *s == w)
                    .map(|(_, spot)| (w, [spot.x, spot.y]))
            })
            .collect();
        for widget in Widget::ORDER {
            if !layout.iter().any(|(w, _)| *w == widget) {
                self.input[widget.index()].hover = None;
            }
        }
        layout
    }

    fn panel_spot(&mut self, screen: (i32, i32), board: Spot) -> Spot {
        let fits = |panel: &Self| {
            let (w, h) = panel.size(Widget::Panel);
            w as i32 <= screen.0 - 2 * MARGIN && h as i32 <= screen.1 - 2 * MARGIN
        };
        let columns = PANEL_COLUMNS
            .into_iter()
            .find(|n| {
                self.arrange(*n);
                fits(self)
            })
            .unwrap_or(4);
        if let Some([x, y]) = self.settings.at[Widget::Panel.index()] {
            self.arrange(columns);
            return self.sized(Widget::Panel, x, y).clamped(screen);
        }
        for n in PANEL_COLUMNS {
            self.arrange(n);
            if !fits(self) {
                continue;
            }
            let spot = self.column_spot(Widget::Panel, screen, board, &[board]);
            if free(spot, &[board], screen) {
                return spot;
            }
        }
        self.arrange(columns);
        let (w, h) = self.size(Widget::Panel);
        scan(w as i32, h as i32, screen, &[board])
    }

    pub fn settle(
        &self,
        widget: Widget,
        at: [i32; 2],
        screen: (i32, i32),
        board: Rect,
    ) -> [i32; 2] {
        let spot = self.sized(widget, at[0], at[1]).clamped(screen);
        let board = Spot {
            x: board.x,
            y: board.y,
            w: board.w as i32,
            h: board.h as i32,
        };
        if !spot.overlaps(&board) {
            return [spot.x, spot.y];
        }
        [
            Spot {
                x: board.x - spot.w,
                ..spot
            },
            Spot {
                x: board.x + board.w,
                ..spot
            },
            Spot {
                y: board.y - spot.h,
                ..spot
            },
            Spot {
                y: board.y + board.h,
                ..spot
            },
        ]
        .into_iter()
        .filter(|s| s.x >= 0 && s.y >= 0 && s.x + s.w <= screen.0 && s.y + s.h <= screen.1)
        .min_by_key(|s| (s.x - spot.x).abs() + (s.y - spot.y).abs())
        .map_or([spot.x, spot.y], |s| [s.x, s.y])
    }

    fn sized(&self, widget: Widget, x: i32, y: i32) -> Spot {
        let (w, h) = self.size(widget);
        Spot {
            x,
            y,
            w: w as i32,
            h: h as i32,
        }
    }

    fn settings_spot(&self, screen: (i32, i32), board: Spot, placed: &[Spot]) -> Spot {
        let (w, h) = self.size(Widget::Settings);
        let (w, h) = (w as i32, h as i32);
        let y = (board.y + (board.h - h) / 2).clamp(MARGIN, (screen.1 - MARGIN - h).max(MARGIN));
        let covered = |spot: &Spot| placed[1..].iter().filter(|p| p.overlaps(spot)).count();
        [board.x - GAP - w, board.x + board.w + GAP]
            .into_iter()
            .map(|x| Spot { x, y, w, h })
            .filter(|s| free(*s, &[board], screen))
            .min_by_key(covered)
            .unwrap_or_else(|| {
                Spot {
                    x: (screen.0 - w) / 2,
                    y: (screen.1 - h) / 2,
                    w,
                    h,
                }
                .clamped(screen)
            })
    }

    fn toast_spot(
        &self,
        screen: (i32, i32),
        board: Spot,
        placed: &[Spot],
        spots: &[(Widget, Spot)],
    ) -> Spot {
        let (w, h) = self.size(Widget::Toast);
        let (w, h) = (w as i32, h as i32);
        let mut avoid = placed.to_vec();
        avoid.extend(spots.iter().filter(|(w, _)| floating(*w)).map(|(_, s)| *s));
        let corners: Vec<Spot> = [
            (screen.0 - MARGIN - w, MARGIN),
            (MARGIN, MARGIN),
            (screen.0 - MARGIN - w, screen.1 - MARGIN - h),
            (MARGIN, screen.1 - MARGIN - h),
        ]
        .into_iter()
        .map(|(x, y)| Spot { x, y, w, h })
        .collect();
        if let Some(spot) = corners.iter().find(|s| free(**s, &avoid, screen)) {
            return *spot;
        }
        let spot = scan(w, h, screen, &avoid);
        if free(spot, &avoid, screen) {
            return spot;
        }
        corners
            .into_iter()
            .find(|s| free(*s, &[board], screen))
            .unwrap_or_else(|| scan(w, h, screen, &[board]))
    }

    fn column_spot(
        &self,
        widget: Widget,
        screen: (i32, i32),
        board: Spot,
        placed: &[Spot],
    ) -> Spot {
        let (w, h) = self.size(widget);
        let (w, h) = (w as i32, h as i32);
        let mut lefts = vec![board.x - GAP - w];
        let mut rights = vec![board.x + board.w + GAP];
        for p in placed.iter().skip(1) {
            if p.x + p.w <= board.x {
                lefts.push(p.x - GAP - w);
            }
            if p.x >= board.x + board.w {
                rights.push(p.x + p.w + GAP);
            }
        }
        lefts.sort_unstable_by(|a, b| b.cmp(a));
        lefts.dedup();
        rights.sort_unstable();
        rights.dedup();
        let (first, second) = if widget.left_side() {
            (lefts, rights)
        } else {
            (rights, lefts)
        };
        let mut xs = Vec::new();
        for i in 0..first.len().max(second.len()) {
            xs.extend(first.get(i));
            xs.extend(second.get(i));
        }
        let mut ys: Vec<i32> = vec![board.y, TOP_MARGIN, MARGIN];
        for p in placed {
            ys.push(p.y);
            ys.push(p.y + p.h + GAP);
        }
        ys.sort_unstable();
        ys.dedup();
        let (below, above): (Vec<i32>, Vec<i32>) = ys.into_iter().partition(|y| *y >= board.y);
        let ys: Vec<i32> = below.into_iter().chain(above.into_iter().rev()).collect();
        for x in xs {
            for y in &ys {
                let spot = Spot { x, y: *y, w, h };
                if free(spot, placed, screen) {
                    return spot;
                }
            }
        }
        let spot = scan(w, h, screen, placed);
        if free(spot, placed, screen) {
            return spot;
        }
        scan(w, h, screen, &placed[..1])
    }
}

fn floating(widget: Widget) -> bool {
    matches!(widget, Widget::Toast | Widget::Settings)
}

fn scan(w: i32, h: i32, screen: (i32, i32), avoid: &[Spot]) -> Spot {
    let step = 16;
    let xs = (MARGIN..=(screen.0 - MARGIN - w)).step_by(step);
    for y in (MARGIN..=(screen.1 - MARGIN - h)).step_by(step) {
        for x in xs.clone() {
            let spot = Spot { x, y, w, h };
            if free(spot, avoid, screen) {
                return spot;
            }
        }
    }
    Spot {
        x: MARGIN,
        y: TOP_MARGIN,
        w,
        h,
    }
    .clamped(screen)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::THEMES;

    fn settings() -> PanelSettings {
        PanelSettings {
            think_ms: 500,
            threads: 0,
            hash_mb: 0,
            elo: 0,
            auto_threads: 14,
            auto_hash_mb: 1024,
            cpus: 16,
            colors: THEMES[0].1,
            badge: true,
            start_folded: false,
            lines: 3,
            arrows: false,
            save_games: true,
            locked: false,
            card_opacity: 80,
            scale: 100,
            read_fps: 4,
            confirm: 2,
            one_panel: false,
            shown: [true; Widget::COUNT],
            at: [None; Widget::COUNT],
        }
    }

    fn panel() -> Panel {
        Panel::new(settings(), PanelStatus::starting(Side::White))
    }

    fn center_of(panel: &Panel, widget: Widget, target: Target) -> (f64, f64) {
        let (area, _) = panel.input[widget.index()]
            .targets
            .iter()
            .find(|(_, t)| *t == target)
            .unwrap_or_else(|| panic!("no {target:?} on {widget:?}"));
        let zoom = panel.zoom() as f64;
        (
            (area.x + area.w / 2.0) as f64 * zoom,
            (area.y + area.h / 2.0) as f64 * zoom,
        )
    }

    fn click(panel: &mut Panel, widget: Widget, target: Target) -> Option<PanelAction> {
        panel.render(widget, 1.0);
        let (x, y) = center_of(panel, widget, target);
        assert_eq!(panel.press(widget, x, y), Press::Button);
        panel.release(widget, x, y)
    }

    fn board() -> Rect {
        Rect {
            x: 780,
            y: 210,
            w: 1000,
            h: 1000,
        }
    }

    #[test]
    fn widgets_show_hide_and_minimize() {
        let mut panel = panel();
        let all = panel.visible();
        assert_eq!(all[0], Widget::Bar);
        assert!(all.contains(&Widget::Terminal) && all.contains(&Widget::Music));
        assert!(!all.contains(&Widget::Settings));
        panel.settings_open = true;
        assert_eq!(click(&mut panel, Widget::Bar, Target::Minimize), None);
        assert_eq!(panel.visible(), vec![Widget::Bar]);
        assert!(!panel.settings_open);
        panel.render(Widget::Bar, 1.0);
        let (x, y) = center_of(&panel, Widget::Bar, Target::Minimize);
        assert_eq!(panel.press(Widget::Bar, x, y), Press::Handle);
        assert_eq!(panel.release(Widget::Bar, x, y), None);
        assert!(!panel.minimized);
        let hide = Target::Act(PanelAction::Setting(Setting::Show(Widget::Engine, false)));
        panel.settings_open = true;
        panel.section = Section::Widgets;
        assert_eq!(
            click(&mut panel, Widget::Settings, hide),
            Some(PanelAction::Setting(Setting::Show(Widget::Engine, false)))
        );
        assert!(!panel.visible().contains(&Widget::Engine));
        assert!(panel.visible().contains(&Widget::Settings));
        click(&mut panel, Widget::Settings, Target::CloseSettings);
        assert!(!panel.settings_open);
        panel.status.notice = Some("Copied".to_string());
        assert!(panel.visible().contains(&Widget::Toast));
    }

    #[test]
    fn the_layout_keeps_widgets_off_the_board_and_each_other() {
        let mut panel = panel();
        let screen = (2560, 1440);
        let layout = panel.layout(screen, board());
        let area = Spot {
            x: 780,
            y: 210,
            w: 1000,
            h: 1000,
        };
        let spots: Vec<(Widget, Spot)> = layout
            .iter()
            .map(|(w, [x, y])| {
                let (sw, sh) = panel.size(*w);
                (
                    *w,
                    Spot {
                        x: *x,
                        y: *y,
                        w: sw as i32,
                        h: sh as i32,
                    },
                )
            })
            .collect();
        assert_eq!(spots.len(), panel.visible().len());
        for (i, (w, a)) in spots.iter().enumerate() {
            assert!(!a.overlaps(&area), "{w:?} covers the board at {a:?}");
            assert!(a.x >= 0 && a.y >= 0 && a.x + a.w <= 2560 && a.y + a.h <= 1440);
            for (v, b) in &spots[i + 1..] {
                assert!(!a.overlaps(b), "{w:?} overlaps {v:?}");
            }
        }
        let bar = spots.iter().find(|(w, _)| *w == Widget::Bar).unwrap().1;
        assert!(bar.y + bar.h <= 210);
        let position = spots
            .iter()
            .find(|(w, _)| *w == Widget::Position)
            .unwrap()
            .1;
        assert!(position.x + position.w <= 780);
        let lines = spots.iter().find(|(w, _)| *w == Widget::Lines).unwrap().1;
        assert!(lines.x >= 1780);
        assert_eq!(
            panel.settle(Widget::Lines, [1700, 400], screen, board()),
            [1780, 400]
        );
        assert_eq!(
            panel.settle(Widget::Lines, [400, 400], screen, board()),
            [400, 400]
        );
        assert_eq!(
            panel.settle(Widget::Lines, [500, 400], screen, board()),
            [420, 400]
        );
        assert_eq!(
            panel.settle(Widget::Position, [450, 500], screen, board()),
            [440, 500]
        );
        panel.apply(Setting::Place(Widget::Lines, Some([100, 900])));
        let moved = panel.layout(screen, board());
        assert!(moved.contains(&(Widget::Lines, [100, 900])));
        panel.apply(Setting::ResetLayout);
        assert!(
            !panel
                .layout(screen, board())
                .contains(&(Widget::Lines, [100, 900]))
        );
        panel.settings_open = true;
        panel.status.notice = Some("Copied".to_string());
        let open: Vec<(Widget, Spot)> = panel
            .layout(screen, board())
            .into_iter()
            .map(|(widget, [x, y])| {
                let (w, h) = panel.size(widget);
                (
                    widget,
                    Spot {
                        x,
                        y,
                        w: w as i32,
                        h: h as i32,
                    },
                )
            })
            .collect();
        assert!(open.iter().any(|(w, _)| *w == Widget::Settings));
        assert!(open.iter().any(|(w, _)| *w == Widget::Toast));
        for (widget, spot) in &open {
            assert!(!spot.overlaps(&area), "{widget:?} covers the board");
            for (other, them) in &open {
                if other != widget && floating(*widget) {
                    assert!(!spot.overlaps(them), "{widget:?} covers {other:?}");
                }
            }
        }
    }

    fn center_in_panel(panel: &Panel, part: Widget, target: Target) -> (f64, f64) {
        let (x, y) = center_of(panel, part, target);
        let zoom = panel.zoom() as f64;
        let (_, area) = panel
            .parts()
            .into_iter()
            .find(|(w, _)| *w == part)
            .expect("part");
        (x + area.x as f64 * zoom, y + area.y as f64 * zoom)
    }

    #[test]
    fn one_panel_holds_every_widget_and_passes_clicks_on() {
        let mut panel = panel();
        panel.apply(Setting::OnePanel(true));
        assert_eq!(panel.visible(), vec![Widget::Panel]);
        let layout = panel.layout((2560, 1440), board());
        assert_eq!(layout.len(), 1);
        let (_, [x, y]) = layout[0];
        let (w, h) = panel.size(Widget::Panel);
        let spot = Spot {
            x,
            y,
            w: w as i32,
            h: h as i32,
        };
        let area = Spot {
            x: 780,
            y: 210,
            w: 1000,
            h: 1000,
        };
        assert!(!spot.overlaps(&area), "{spot:?}");
        assert!(spot.x >= 0 && spot.x + spot.w <= 2560 && spot.y + spot.h <= 1440);
        let parts = panel.parts();
        assert_eq!(parts.len(), 9);
        for (i, (a, ra)) in parts.iter().enumerate() {
            for (b, rb) in &parts[i + 1..] {
                let apart = ra.x + ra.w <= rb.x
                    || rb.x + rb.w <= ra.x
                    || ra.y + ra.h <= rb.y
                    || rb.y + rb.h <= ra.y;
                assert!(apart, "{a:?} overlaps {b:?}");
            }
        }
        let pixmap = panel.render(Widget::Panel, 1.0).expect("pixmap");
        assert_eq!((pixmap.width(), pixmap.height()), (w, h));
        let resync = Target::Act(PanelAction::Command(Command::Resync));
        let (px, py) = center_in_panel(&panel, Widget::Dock, resync);
        assert!(panel.hover_at(Widget::Panel, px, py));
        assert!(panel.over_target(Widget::Panel));
        assert_eq!(panel.press(Widget::Panel, px, py), Press::Button);
        assert_eq!(
            panel.release(Widget::Panel, px, py),
            Some(PanelAction::Command(Command::Resync))
        );
        assert!(panel.leave(Widget::Panel) || !panel.over_target(Widget::Panel));
        assert_eq!(panel.press(Widget::Panel, 4.0, 4.0), Press::Handle);
        panel.cancel_press(Widget::Panel);
        panel.render(Widget::Panel, 2.0);
        let (mx, my) = center_in_panel(&panel, Widget::Bar, Target::Minimize);
        assert_eq!(panel.press(Widget::Panel, mx, my), Press::Button);
        assert_eq!(panel.release(Widget::Panel, mx, my), None);
        assert_eq!(panel.visible(), vec![Widget::Bar]);
        panel.minimized = false;
        let short = Rect {
            x: 1500,
            y: 100,
            w: 800,
            h: 800,
        };
        let layout = panel.layout((3840, 1000), short);
        assert!(panel.panel_columns >= 3, "{}", panel.panel_columns);
        let (_, [x, y]) = layout[0];
        let (w, h) = panel.size(Widget::Panel);
        let spot = Spot {
            x,
            y,
            w: w as i32,
            h: h as i32,
        };
        let board = Spot {
            x: 1500,
            y: 100,
            w: 800,
            h: 800,
        };
        assert!(
            y >= 0 && y + h as i32 <= 1000 && !spot.overlaps(&board),
            "{spot:?}"
        );
        panel.apply(Setting::OnePanel(false));
        assert!(panel.visible().contains(&Widget::Terminal));
    }

    #[test]
    fn one_panel_keeps_unchanged_sections_cached() {
        let mut panel = panel();
        panel.apply(Setting::OnePanel(true));
        panel.layout((2560, 1440), board());
        panel.render(Widget::Panel, 1.0);
        assert!(panel.cache[Widget::Terminal.index()].is_some());
        panel.layout((2560, 1440), board());
        assert!(panel.cache[Widget::Terminal.index()].is_some());
        let mut status = panel.status.clone();
        status.media.title = "Night Drive".to_string();
        panel.set_status(status);
        assert!(panel.cache[Widget::Music.index()].is_none());
        assert!(panel.cache[Widget::Terminal.index()].is_some());
    }

    #[test]
    fn small_screens_still_get_every_widget() {
        let mut panel = panel();
        let layout = panel.layout(
            (1920, 1080),
            Rect {
                x: 300,
                y: 120,
                w: 900,
                h: 900,
            },
        );
        assert_eq!(layout.len(), panel.visible().len());
        for (w, [x, y]) in layout {
            let (sw, sh) = panel.size(w);
            assert!(x >= 0 && y >= 0, "{w:?}");
            assert!(x + sw as i32 <= 1920 && y + sh as i32 <= 1080, "{w:?}");
        }
    }

    #[test]
    fn dock_buttons_send_commands() {
        let mut panel = panel();
        for command in [
            Command::Stop,
            Command::Toggle,
            Command::Resync,
            Command::Flip,
            Command::Calibrate,
            Command::CopyFen,
        ] {
            let target = Target::Act(PanelAction::Command(command));
            assert_eq!(
                click(&mut panel, Widget::Dock, target),
                Some(PanelAction::Command(command))
            );
        }
        let arrows = Target::Act(PanelAction::Setting(Setting::Arrows(true)));
        click(&mut panel, Widget::Dock, arrows);
        assert!(panel.settings.arrows);
        click(&mut panel, Widget::Dock, Target::OpenSettings);
        assert!(panel.settings_open);
        click(&mut panel, Widget::Dock, Target::Minimize);
        assert!(panel.minimized);
        let mut stopped = PanelStatus::starting(Side::White);
        stopped.watching = false;
        panel.set_status(stopped);
        let start = Target::Act(PanelAction::Command(Command::Start));
        panel.minimized = false;
        assert_eq!(
            click(&mut panel, Widget::Dock, start),
            Some(PanelAction::Command(Command::Start))
        );
    }

    #[test]
    fn bar_cycles_lines_and_opens_settings() {
        let mut panel = panel();
        let next = Target::Act(PanelAction::Setting(Setting::Lines(1)));
        assert_eq!(
            click(&mut panel, Widget::Bar, next),
            Some(PanelAction::Setting(Setting::Lines(1)))
        );
        assert_eq!(panel.settings.lines, 1);
        click(&mut panel, Widget::Bar, Target::OpenSettings);
        assert!(panel.settings_open);
    }

    #[test]
    fn game_and_music_buttons() {
        let mut panel = panel();
        for action in [Action::CopyPgn, Action::OpenLichess] {
            let target = Target::Act(PanelAction::Do(action));
            assert_eq!(
                click(&mut panel, Widget::Game, target),
                Some(PanelAction::Do(action))
            );
        }
        panel.status.media = Media {
            state: crate::media::MediaState::Playing,
            title: "Night Drive".to_string(),
            artist: "Lo-fi".to_string(),
            position_s: Some(84),
            length_s: Some(221),
            player: "spotify".to_string(),
        };
        for key in [MediaKey::Previous, MediaKey::PlayPause, MediaKey::Next] {
            let target = Target::Act(PanelAction::Do(Action::Media(key)));
            assert_eq!(
                click(&mut panel, Widget::Music, target),
                Some(PanelAction::Do(Action::Media(key)))
            );
        }
    }

    #[test]
    fn settings_sections_change_everything() {
        let mut panel = panel();
        panel.settings_open = true;
        for (section, _) in SECTIONS {
            click(&mut panel, Widget::Settings, Target::Section(section));
            assert_eq!(panel.section, section);
        }
        click(
            &mut panel,
            Widget::Settings,
            Target::Section(Section::Board),
        );
        let fast = Target::Act(PanelAction::Setting(Setting::ReadFps(15)));
        click(&mut panel, Widget::Settings, fast);
        assert_eq!(panel.settings.read_fps, 15);
        let safe = Target::Act(PanelAction::Setting(Setting::Confirm(3)));
        click(&mut panel, Widget::Settings, safe);
        assert_eq!(panel.settings.confirm, 3);
        let pick = Target::Act(PanelAction::Do(Action::SelectBoard));
        assert_eq!(
            click(&mut panel, Widget::Settings, pick),
            Some(PanelAction::Do(Action::SelectBoard))
        );
        click(&mut panel, Widget::Settings, Target::Section(Section::Look));
        let faint = Target::Act(PanelAction::Setting(Setting::CardOpacity(60)));
        click(&mut panel, Widget::Settings, faint);
        assert_eq!(panel.settings.card_opacity, 60);
        let big = Target::Act(PanelAction::Setting(Setting::Scale(130)));
        click(&mut panel, Widget::Settings, big);
        assert_eq!(panel.settings.scale, 130);
        assert_eq!(
            panel.size(Widget::Bar).0,
            (widgets::base_size(&panel, Widget::Bar).0 * 1.3).ceil() as u32
        );
        let rose = THEMES[4].1;
        let theme = Target::Act(PanelAction::Setting(Setting::Colors(rose)));
        click(&mut panel, Widget::Settings, theme);
        assert_eq!(panel.settings.colors, rose);
        click(
            &mut panel,
            Widget::Settings,
            Target::Section(Section::Widgets),
        );
        let lock = Target::Act(PanelAction::Setting(Setting::Locked(true)));
        click(&mut panel, Widget::Settings, lock);
        assert!(panel.settings.locked);
        panel.render(Widget::Position, 1.0);
        assert_eq!(panel.press(Widget::Position, 5.0, 5.0), Press::Nothing);
        click(
            &mut panel,
            Widget::Settings,
            Target::Section(Section::Engine),
        );
        assert_eq!(
            drag_slider(&mut panel, Knob::Strength, 9.0 / ELO_STEPS as f32),
            Some(PanelAction::Setting(Setting::Elo(1500)))
        );
        assert_eq!(
            drag_slider(&mut panel, Knob::Think, 1.0),
            Some(PanelAction::Setting(Setting::ThinkMs(60_000)))
        );
        assert_eq!(seconds_label(panel.settings.think_ms), "1 min");
        assert_eq!(
            drag_slider(&mut panel, Knob::Threads, 0.0),
            Some(PanelAction::Setting(Setting::Threads(1)))
        );
        assert_eq!(
            drag_slider(&mut panel, Knob::Threads, 1.0),
            Some(PanelAction::Setting(Setting::Threads(16)))
        );
        assert_eq!(
            drag_slider(&mut panel, Knob::Memory, 0.0),
            Some(PanelAction::Setting(Setting::HashMb(256)))
        );
        assert_eq!(
            drag_slider(&mut panel, Knob::Memory, 1.0),
            Some(PanelAction::Setting(Setting::HashMb(8192)))
        );
        assert_eq!(drag_slider(&mut panel, Knob::Memory, 0.99), None);
        let endless = Target::Act(PanelAction::Setting(Setting::ThinkMs(0)));
        click(&mut panel, Widget::Settings, endless);
        assert_eq!(panel.settings.think_ms, 0);
        let timed = Target::Act(PanelAction::Setting(Setting::ThinkMs(UNLIMITED_OFF_MS)));
        click(&mut panel, Widget::Settings, timed);
        assert_eq!(panel.settings.think_ms, UNLIMITED_OFF_MS);
        let auto = Target::Act(PanelAction::Setting(Setting::Threads(0)));
        click(&mut panel, Widget::Settings, auto);
        assert_eq!(panel.settings.effective_threads(), 14);
        let auto = Target::Act(PanelAction::Setting(Setting::HashMb(0)));
        click(&mut panel, Widget::Settings, auto);
        assert_eq!(panel.settings.effective_hash_mb(), 1024);
    }

    fn drag_slider(panel: &mut Panel, knob: Knob, t: f32) -> Option<PanelAction> {
        panel.render(Widget::Settings, 1.0);
        let (_, track) = *panel
            .sliders
            .iter()
            .find(|(k, _)| *k == knob)
            .unwrap_or_else(|| panic!("no {knob:?} slider"));
        let zoom = panel.zoom();
        let y = ((track.y + track.h / 2.0) * zoom) as f64;
        let start = ((track.x + track.w * 0.5) * zoom) as f64;
        assert_eq!(panel.press(Widget::Settings, start, y), Press::Slider);
        panel.slide(Widget::Settings, ((track.x + track.w * t) * zoom) as f64);
        panel.release(Widget::Settings, 0.0, 0.0)
    }

    #[test]
    fn sliders_stop_at_the_right_values() {
        let mut s = settings();
        assert_eq!(Knob::Think.stops(), 17);
        assert_eq!(Knob::Think.setting(99), Setting::ThinkMs(60_000));
        assert_eq!(Knob::Threads.setting(0), Setting::Threads(1));
        assert_eq!(Knob::Memory.setting(0), Setting::HashMb(256));
        assert_eq!(Knob::Strength.setting(ELO_STEPS), Setting::Elo(0));
        s.think_ms = 0;
        assert_eq!(Knob::Think.index(&s), 16);
        s.think_ms = 1200;
        assert_eq!(Knob::Think.index(&s), 4);
        s.hash_mb = 0;
        s.auto_hash_mb = 64;
        assert_eq!(Knob::Memory.index(&s), 0);
        s.threads = 40;
        assert_eq!(Knob::Threads.index(&s), 15);
        assert_eq!(memory_label(1536), "1.5 GB");
        assert_eq!(memory_label(384), "384 MB");
        assert_eq!(seconds_label(45_000), "45 s");
        assert_eq!(seconds_label(7500), "7.5 s");
        assert_eq!(seconds_label(100), "0.1 s");
    }

    #[test]
    fn empty_spots_drag_and_a_drag_off_a_button_does_not_click() {
        let mut panel = panel();
        panel.render(Widget::Position, 1.0);
        assert_eq!(panel.press(Widget::Position, 5.0, 5.0), Press::Handle);
        panel.cancel_press(Widget::Position);
        panel.minimized = true;
        panel.render(Widget::Bar, 1.0);
        assert_eq!(panel.press(Widget::Bar, 20.0, 20.0), Press::Handle);
        assert!(!panel.over_target(Widget::Bar));
        panel.cancel_press(Widget::Bar);
        panel.minimized = false;
        panel.render(Widget::Dock, 1.0);
        let resync = Target::Act(PanelAction::Command(Command::Resync));
        let (x, y) = center_of(&panel, Widget::Dock, resync);
        panel.press(Widget::Dock, x, y);
        assert_eq!(panel.release(Widget::Dock, x + 300.0, y), None);
    }

    #[test]
    fn eval_bar_slides_and_labels() {
        let mut panel = panel();
        assert!(!panel.animating());
        let mut status = PanelStatus::starting(Side::White);
        status.eval = Some(0.9);
        panel.set_status(status);
        let mut frames = 0;
        while panel.animate() {
            frames += 1;
            assert!(frames < 100);
        }
        assert_eq!(panel.shown_eval, 0.9);
        assert_eq!(elo_label(0), "Max");
        assert_eq!(elo_label(800), "~800 Elo");
        assert_eq!(memory_label(2048), "2 GB");
        assert_eq!(count_label(12_400_000), "12.4M");
        assert_eq!(hash_label(3), "0.3%");
        assert_eq!(seconds_label(0), "No limit");
        assert_eq!(seconds_label(250), "0.25 s");
    }

    fn busy_status() -> PanelStatus {
        let mut status = PanelStatus::starting(Side::Black);
        status.health = Health::Good;
        status.label = Some("+0.5".to_string());
        status.best = Some("d4".to_string());
        status.my_turn = true;
        status.opening = Some("Italian Game: Giuoco Piano".to_string());
        status.eco = Some("C53".to_string());
        status.lines = vec![
            TopLine {
                score: "+0.5".to_string(),
                moves: "5. d4 exd4 6. cxd4 Bb4+ 7. Bd2 Bxd2+ 8. Nbxd2".to_string(),
            };
            3
        ];
        status.wdl = Some([460, 410, 130]);
        status.graph = vec![0.5, 0.55, 0.48, 0.6, 0.72];
        status.stats = Some(Stats {
            depth: 24,
            seldepth: 30,
            nodes: 12_400_000,
            nps: 2_100_000,
            hashfull: 340,
            wdl: None,
        });
        status.thinking = true;
        status.moves = (1..30).map(|n| format!("{n}. e4 e5")).collect();
        status.material = 2;
        status.perf = PerfStats {
            fps: Some(4),
            target_fps: 4,
            read_ms: Some(38.0),
            reads: (0..48).map(|i| 30.0 + (i % 7) as f32 * 4.0).collect(),
            cpu_self: Some(12.0),
            cpu_engine: Some(85.0),
            ram_self_mb: Some(180),
            ram_engine_mb: Some(1100),
            ram_total_mb: Some(32000),
        };
        status.notice =
            Some("Copied the game (PGN) and this notice is long enough to wrap".to_string());
        status
    }

    #[test]
    fn every_widget_renders_in_every_theme_and_scale() {
        for status in [PanelStatus::starting(Side::White), busy_status()] {
            let mut panel = Panel::new(settings(), status);
            panel.settings_open = true;
            for (i, (_, colors)) in THEMES.iter().enumerate() {
                panel.settings.colors = *colors;
                panel.section = SECTIONS[i % SECTIONS.len()].0;
                for widget in panel.visible() {
                    let scale = if i % 3 == 0 { 2.0 } else { 1.0 };
                    let pixmap = panel.render(widget, scale).expect("pixmap");
                    let (w, h) = panel.size(widget);
                    assert_eq!(pixmap.width(), (w as f32 * scale) as u32);
                    assert_eq!(pixmap.height(), (h as f32 * scale) as u32);
                    assert!(pixmap.pixels().iter().any(|p| p.alpha() > 0));
                }
            }
            panel.dock_columns = DOCK_COLUMN;
            panel.settings.scale = 130;
            assert!(panel.render(Widget::Dock, 1.0).is_some());
            panel.minimized = true;
            assert!(panel.render(Widget::Bar, 2.0).is_some());
        }
    }

    #[test]
    fn cards_are_see_through_but_text_is_not() {
        let mut panel = panel();
        panel.settings.card_opacity = 60;
        let pixmap = panel.render(Widget::Position, 1.0).expect("pixmap");
        let (w, h) = panel.size(Widget::Position);
        let alphas: Vec<u8> = pixmap.pixels().iter().map(|p| p.alpha()).collect();
        let middle = alphas[(h as usize / 2) * w as usize + w as usize - 12];
        assert!(middle > 130 && middle < 175, "{middle}");
        assert!(alphas.contains(&255));
    }
}
