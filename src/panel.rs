use crate::coach::{Class, MoveReview};
use crate::config::{Config, EngineConfig, HintLevel, Side};
use crate::engine::Stats;
use crate::ipc::Command;
use crate::overlay::{load_font, rounded_rect, solid};
use ab_glyph::{Font, FontArc, GlyphId, PxScale, ScaleFont, point};
use tiny_skia::{FillRule, LineCap, LineJoin, PathBuilder, Pixmap, Stroke, Transform};

const GREEN: [u8; 3] = [80, 200, 120];
const ORANGE: [u8; 3] = [255, 170, 60];
const RED: [u8; 3] = [235, 80, 80];
const WHITE: [u8; 3] = [255, 255, 255];
const INK: [u8; 3] = [17, 17, 20];

const THINK_TIMES: [u64; 4] = [250, 500, 1000, 2000];

const THREAD_CHOICES: [u32; 4] = [0, 8, 4, 2];

const MEMORY_CHOICES: [u32; 4] = [2048, 1024, 512, 256];

const ELO_MIN: u32 = 600;

const ELO_MAX: u32 = 3000;

const ELO_STEP: u32 = 100;

const ELO_STEPS: usize = ((ELO_MAX - ELO_MIN) / ELO_STEP) as usize + 1;

const APPROXIMATE_BELOW: u32 = 1320;

const WIDTH: f32 = 380.0;

const STRIP: f32 = 44.0;

const FOLDED_HEIGHT: u32 = 224;

const SETTINGS_HEIGHT: u32 = 560;

const LINE_ROW: f32 = 40.0;

const MAX_LINES: u32 = 3;

const BAR_W: f32 = 14.0;

const BAR_LIGHT: [u8; 3] = [250, 250, 250];

const BAR_DARK: [u8; 3] = [64, 61, 57];

const BAR_SETTLED: f32 = 0.002;

pub const HOME_POSITION: [i32; 2] = [10, 10];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub background: [u8; 3],
    pub buttons: [u8; 3],
    pub highlight: [u8; 3],
    pub text: [u8; 3],
    pub hints: [u8; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Background,
    Buttons,
    Highlight,
    Text,
    Hints,
}

impl Colors {
    pub fn get(&self, part: Part) -> [u8; 3] {
        match part {
            Part::Background => self.background,
            Part::Buttons => self.buttons,
            Part::Highlight => self.highlight,
            Part::Text => self.text,
            Part::Hints => self.hints,
        }
    }

    pub fn with(mut self, part: Part, color: [u8; 3]) -> Colors {
        match part {
            Part::Background => self.background = color,
            Part::Buttons => self.buttons = color,
            Part::Highlight => self.highlight = color,
            Part::Text => self.text = color,
            Part::Hints => self.hints = color,
        }
        self
    }
}

const fn theme(
    background: [u8; 3],
    buttons: [u8; 3],
    highlight: [u8; 3],
    text: [u8; 3],
    hints: [u8; 3],
) -> Colors {
    Colors {
        background,
        buttons,
        highlight,
        text,
        hints,
    }
}

pub const THEMES: [(&str, Colors); 8] = [
    (
        "Dark",
        theme(
            [30, 31, 38],
            [42, 44, 54],
            [88, 166, 255],
            [232, 234, 240],
            [55, 57, 66],
        ),
    ),
    (
        "Light",
        theme(
            [246, 247, 250],
            [226, 230, 238],
            [37, 99, 235],
            [28, 31, 38],
            [55, 57, 66],
        ),
    ),
    (
        "Midnight",
        theme(
            [13, 20, 38],
            [27, 39, 64],
            [56, 189, 248],
            [224, 236, 255],
            [14, 116, 144],
        ),
    ),
    (
        "Forest",
        theme(
            [18, 30, 24],
            [32, 52, 41],
            [74, 222, 128],
            [220, 242, 228],
            [21, 128, 61],
        ),
    ),
    (
        "Rose",
        theme(
            [38, 20, 30],
            [64, 34, 50],
            [244, 114, 182],
            [253, 232, 243],
            [190, 24, 93],
        ),
    ),
    (
        "Sunset",
        theme(
            [36, 22, 16],
            [62, 38, 26],
            [251, 146, 60],
            [255, 237, 213],
            [194, 65, 12],
        ),
    ),
    (
        "Purple",
        theme(
            [26, 20, 40],
            [44, 34, 68],
            [167, 139, 250],
            [237, 233, 254],
            [109, 40, 217],
        ),
    ),
    (
        "Mono",
        theme(
            [20, 20, 20],
            [44, 44, 44],
            [230, 230, 230],
            [240, 240, 240],
            [40, 40, 40],
        ),
    ),
];

pub const PALETTE: [[u8; 3]; 32] = [
    [255, 255, 255],
    [228, 231, 236],
    [180, 185, 195],
    [120, 126, 138],
    [75, 80, 92],
    [42, 44, 54],
    [30, 31, 38],
    [10, 10, 12],
    [254, 202, 202],
    [248, 113, 113],
    [220, 38, 38],
    [127, 29, 29],
    [253, 186, 116],
    [249, 115, 22],
    [250, 204, 21],
    [133, 77, 14],
    [187, 247, 208],
    [74, 222, 128],
    [22, 163, 74],
    [20, 83, 45],
    [94, 234, 212],
    [13, 148, 136],
    [125, 211, 252],
    [14, 165, 233],
    [88, 166, 255],
    [37, 99, 235],
    [30, 58, 138],
    [199, 210, 254],
    [167, 139, 250],
    [124, 58, 237],
    [244, 114, 182],
    [190, 24, 93],
];

const PARTS: [(Part, &str); 5] = [
    (Part::Background, "Panel"),
    (Part::Buttons, "Buttons"),
    (Part::Highlight, "Accent"),
    (Part::Text, "Text"),
    (Part::Hints, "Hints"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Engine,
    Colours,
    Panel,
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
pub enum ThreatInfo {
    Looking,
    Waiting,
    Nothing,
    Move(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelStatus {
    pub health: Health,
    pub state: String,
    pub side: Side,
    pub to_move: Side,
    pub my_turn: bool,
    pub watching: bool,
    pub hints: bool,
    pub label: Option<String>,
    pub eval: Option<f32>,
    pub best: Option<String>,
    pub depth: Option<u32>,
    pub opening: Option<String>,
    pub move_number: u32,
    pub lines: Vec<TopLine>,
    pub wdl: Option<[u32; 3]>,
    pub graph: Vec<f32>,
    pub stats: Option<Stats>,
    pub review: Option<MoveReview>,
    pub threat: ThreatInfo,
    pub show_threat: bool,
    pub accuracy: [Option<f32>; 2],
    pub board: Option<u32>,
    pub fps: Option<u32>,
    pub engine: String,
    pub notice: Option<String>,
}

impl PanelStatus {
    pub fn starting(side: Side) -> PanelStatus {
        PanelStatus {
            health: Health::Busy,
            state: "Starting".to_string(),
            side,
            to_move: Side::White,
            my_turn: false,
            watching: true,
            hints: true,
            label: None,
            eval: None,
            best: None,
            depth: None,
            opening: None,
            move_number: 1,
            lines: Vec::new(),
            wdl: None,
            graph: Vec::new(),
            stats: None,
            review: None,
            threat: ThreatInfo::Waiting,
            show_threat: false,
            accuracy: [None, None],
            board: None,
            fps: None,
            engine: String::new(),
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
    Hints(HintLevel),
    Place {
        position: [i32; 2],
        right: bool,
        bottom: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanelAction {
    Command(Command),
    Setting(Setting),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Folded,
    Open,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Play,
    Analysis,
    Coach,
}

const PAGES: [(Page, &str); 3] = [
    (Page::Play, "Rusty-chess"),
    (Page::Analysis, "Analysis"),
    (Page::Coach, "Coach"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Button,
    Slider,
    Handle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Open,
    Fold,
    ShowSettings,
    Back,
    Page(Page),
    Why,
    Tab(Tab),
    Part(Part),
    Slider,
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
    pub hint_level: HintLevel,
    pub position: [i32; 2],
    pub right: bool,
    pub bottom: bool,
}

impl PanelSettings {
    pub fn from_config(config: &Config) -> PanelSettings {
        let auto = EngineConfig {
            threads: 0,
            hash_mb: 0,
            ..config.engine.clone()
        };
        let panel = &config.panel;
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
            hint_level: match config.overlay.hints {
                HintLevel::Off => HintLevel::Full,
                level => level,
            },
            position: panel.position,
            right: panel.right,
            bottom: panel.bottom,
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

fn elo_index(elo: u32) -> usize {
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

fn page_height(lines: u32) -> u32 {
    550 + LINE_ROW as u32 * (lines.clamp(1, MAX_LINES) - 1)
}

fn class_color(class: Class) -> [u8; 3] {
    match class {
        Class::Best => [80, 200, 120],
        Class::Excellent => [96, 186, 140],
        Class::Good => [150, 182, 158],
        Class::Inaccuracy => [240, 184, 74],
        Class::Mistake => [255, 140, 60],
        Class::Blunder => [235, 80, 80],
    }
}

pub fn seconds_label(ms: u64) -> String {
    let s = ms as f64 / 1000.0;
    if (s * 10.0).fract() == 0.0 {
        format!("{s:.1} s")
    } else {
        format!("{s:.2} s")
    }
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    [0, 1, 2].map(|i| (a[i] as f32 * (1.0 - t) + b[i] as f32 * t).round() as u8)
}

fn luminance(c: [u8; 3]) -> f32 {
    (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) / 255.0
}

#[derive(Clone, Copy)]
struct Shades {
    bg: [u8; 3],
    strip: [u8; 3],
    card: [u8; 3],
    hover: [u8; 3],
    line: [u8; 3],
    text: [u8; 3],
    dim: [u8; 3],
    accent: [u8; 3],
    accent_hover: [u8; 3],
    on_accent: [u8; 3],
}

fn shades(c: &Colors) -> Shades {
    let light_accent = luminance(c.highlight) > 0.6;
    Shades {
        bg: c.background,
        strip: if luminance(c.background) > 0.5 {
            mix(c.background, c.text, 0.08)
        } else {
            mix(c.background, [0, 0, 0], 0.45)
        },
        card: c.buttons,
        hover: mix(c.buttons, c.text, 0.12),
        line: mix(c.background, c.text, 0.18),
        text: c.text,
        dim: mix(c.text, c.background, 0.38),
        accent: c.highlight,
        accent_hover: if light_accent {
            mix(c.highlight, INK, 0.12)
        } else {
            mix(c.highlight, WHITE, 0.16)
        },
        on_accent: if luminance(c.highlight) > 0.55 {
            INK
        } else {
            WHITE
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Area {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Area {
        Area { x, y, w, h }
    }

    fn contains(&self, x: f64, y: f64) -> bool {
        let (x, y) = (x as f32, y as f32);
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy)]
struct Style {
    px: f32,
    bold: bool,
    color: [u8; 3],
    align: Align,
}

impl Style {
    fn new(px: f32, bold: bool, color: [u8; 3]) -> Style {
        Style {
            px,
            bold,
            color,
            align: Align::Left,
        }
    }

    fn align(mut self, align: Align) -> Style {
        self.align = align;
        self
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Play,
    Stop,
    Eye,
    EyeOff,
    Resync,
    Flip,
    Target,
    Gear,
    Up,
    Down,
    Back,
    Lines,
    Copy,
    Arrow,
    Question,
    Warning,
    Check,
}

struct Ui<'a> {
    pixmap: Pixmap,
    scale: f32,
    bold: Option<&'a FontArc>,
    regular: Option<&'a FontArc>,
    hover: Option<Target>,
    targets: Vec<(Area, Target)>,
    c: Shades,
}

fn text_width(font: &FontArc, text: &str, px: f32) -> f32 {
    let scaled = font.as_scaled(PxScale::from(px));
    let mut last: Option<GlyphId> = None;
    let mut width = 0.0;
    for c in text.chars() {
        let id = scaled.glyph_id(c);
        if let Some(prev) = last {
            width += scaled.kern(prev, id);
        }
        width += scaled.h_advance(id);
        last = Some(id);
    }
    width
}

impl Ui<'_> {
    fn paint(color: [u8; 3]) -> tiny_skia::Paint<'static> {
        solid([color[0], color[1], color[2], 255])
    }

    fn path_fill(&mut self, pb: PathBuilder, color: [u8; 3]) {
        if let Some(path) = pb.finish() {
            self.pixmap.fill_path(
                &path,
                &Self::paint(color),
                FillRule::Winding,
                Transform::from_scale(self.scale, self.scale),
                None,
            );
        }
    }

    fn path_stroke(&mut self, pb: PathBuilder, color: [u8; 3], width: f32) {
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            self.pixmap.stroke_path(
                &path,
                &Self::paint(color),
                &stroke,
                Transform::from_scale(self.scale, self.scale),
                None,
            );
        }
    }

    fn fill(&mut self, a: Area, radius: f32, color: [u8; 3]) {
        if let Some(path) = rounded_rect(a.x, a.y, a.w, a.h, radius) {
            self.pixmap.fill_path(
                &path,
                &Self::paint(color),
                FillRule::Winding,
                Transform::from_scale(self.scale, self.scale),
                None,
            );
        }
    }

    fn frame(&mut self, a: Area, radius: f32, color: [u8; 3], width: f32) {
        if let Some(path) = rounded_rect(a.x, a.y, a.w, a.h, radius) {
            let stroke = Stroke {
                width,
                ..Stroke::default()
            };
            self.pixmap.stroke_path(
                &path,
                &Self::paint(color),
                &stroke,
                Transform::from_scale(self.scale, self.scale),
                None,
            );
        }
    }

    fn circle(&mut self, cx: f32, cy: f32, r: f32, color: [u8; 3]) {
        let mut pb = PathBuilder::new();
        pb.push_circle(cx, cy, r);
        self.path_fill(pb, color);
    }

    fn ring(&mut self, cx: f32, cy: f32, r: f32, color: [u8; 3], width: f32) {
        let mut pb = PathBuilder::new();
        pb.push_circle(cx, cy, r);
        self.path_stroke(pb, color, width);
    }

    fn line(&mut self, points: &[(f32, f32)], color: [u8; 3], width: f32) {
        let mut pb = PathBuilder::new();
        for (i, (x, y)) in points.iter().enumerate() {
            if i == 0 {
                pb.move_to(*x, *y);
            } else {
                pb.line_to(*x, *y);
            }
        }
        self.path_stroke(pb, color, width);
    }

    fn polygon(&mut self, points: &[(f32, f32)], color: [u8; 3]) {
        let mut pb = PathBuilder::new();
        for (i, (x, y)) in points.iter().enumerate() {
            if i == 0 {
                pb.move_to(*x, *y);
            } else {
                pb.line_to(*x, *y);
            }
        }
        pb.close();
        self.path_fill(pb, color);
    }

    fn font(&self, bold: bool) -> Option<&FontArc> {
        if bold {
            self.bold.or(self.regular)
        } else {
            self.regular.or(self.bold)
        }
    }

    fn width_of(&self, text: &str, style: Style) -> f32 {
        self.font(style.bold)
            .map_or(0.0, |f| text_width(f, text, style.px))
    }

    fn fit(&self, text: &str, style: Style, max: f32) -> String {
        if self.width_of(text, style) <= max {
            return text.to_string();
        }
        let mut chars: Vec<char> = text.chars().collect();
        while !chars.is_empty() {
            chars.pop();
            let candidate = format!("{}…", chars.iter().collect::<String>().trim_end());
            if self.width_of(&candidate, style) <= max {
                return candidate;
            }
        }
        "…".to_string()
    }

    fn wrap(&self, text: &str, style: Style, max: f32) -> (String, Option<String>) {
        if self.width_of(text, style) <= max {
            return (text.to_string(), None);
        }
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut first = String::new();
        let mut used = 0;
        for (i, word) in words.iter().enumerate() {
            let candidate = if first.is_empty() {
                word.to_string()
            } else {
                format!("{first} {word}")
            };
            if self.width_of(&candidate, style) > max && !first.is_empty() {
                break;
            }
            first = candidate;
            used = i + 1;
        }
        let rest = words[used..].join(" ");
        let first = self.fit(&first, style, max);
        if rest.is_empty() {
            (first, None)
        } else {
            (first, Some(self.fit(&rest, style, max)))
        }
    }

    fn text(&mut self, text: &str, x: f32, baseline: f32, style: Style) {
        let Some(font) = self.font(style.bold).cloned() else {
            return;
        };
        let width = text_width(&font, text, style.px);
        let x = match style.align {
            Align::Left => x,
            Align::Center => x - width / 2.0,
            Align::Right => x - width,
        };
        let s = self.scale;
        let px = style.px * s;
        let scaled = font.as_scaled(PxScale::from(px));
        let w = self.pixmap.width() as i32;
        let h = self.pixmap.height() as i32;
        let data = self.pixmap.data_mut();
        let mut caret = x * s;
        let mut last: Option<GlyphId> = None;
        for c in text.chars() {
            let id = scaled.glyph_id(c);
            if let Some(prev) = last {
                caret += scaled.kern(prev, id);
            }
            let glyph = id.with_scale_and_position(PxScale::from(px), point(caret, baseline * s));
            caret += scaled.h_advance(id);
            last = Some(id);
            let Some(outline) = font.outline_glyph(glyph) else {
                continue;
            };
            let bounds = outline.px_bounds();
            outline.draw(|gx, gy, coverage| {
                let px_x = bounds.min.x as i32 + gx as i32;
                let px_y = bounds.min.y as i32 + gy as i32;
                if px_x < 0 || px_y < 0 || px_x >= w || px_y >= h {
                    return;
                }
                let i = ((px_y * w + px_x) * 4) as usize;
                let a = coverage.clamp(0.0, 1.0);
                for (channel, value) in style.color.iter().enumerate() {
                    data[i + channel] =
                        (*value as f32 * a + data[i + channel] as f32 * (1.0 - a)).round() as u8;
                }
                data[i + 3] = (255.0 * a + data[i + 3] as f32 * (1.0 - a)).round() as u8;
            });
        }
    }

    fn hovered(&self, target: Target) -> bool {
        self.hover == Some(target)
    }

    fn icon(&mut self, icon: Icon, cx: f32, cy: f32, color: [u8; 3]) {
        let w = 2.2;
        match icon {
            Icon::Play => self.polygon(
                &[(cx - 5.0, cy - 7.0), (cx + 7.0, cy), (cx - 5.0, cy + 7.0)],
                color,
            ),
            Icon::Stop => self.fill(Area::new(cx - 6.0, cy - 6.0, 12.0, 12.0), 2.0, color),
            Icon::Eye | Icon::EyeOff => {
                let top: Vec<(f32, f32)> = (0..=12)
                    .map(|i| {
                        let t = i as f32 / 12.0;
                        (
                            cx - 9.0 + 18.0 * t,
                            cy - 6.0 * (std::f32::consts::PI * t).sin(),
                        )
                    })
                    .collect();
                let bottom: Vec<(f32, f32)> = top.iter().map(|(x, y)| (*x, 2.0 * cy - y)).collect();
                self.line(&top, color, w);
                self.line(&bottom, color, w);
                self.circle(cx, cy, 2.6, color);
                if let Icon::EyeOff = icon {
                    self.line(&[(cx - 8.0, cy + 8.0), (cx + 8.0, cy - 8.0)], color, w);
                }
            }
            Icon::Resync => {
                let points: Vec<(f32, f32)> = (0..=16)
                    .map(|i| {
                        let a = (40.0 + 280.0 * i as f32 / 16.0).to_radians();
                        (cx + 7.0 * a.cos(), cy - 7.0 * a.sin())
                    })
                    .collect();
                self.line(&points, color, w);
                let (ex, ey) = points[16];
                self.polygon(
                    &[
                        (ex - 1.0, ey - 5.0),
                        (ex + 5.0, ey + 1.0),
                        (ex - 3.0, ey + 2.5),
                    ],
                    color,
                );
            }
            Icon::Flip => {
                self.line(&[(cx - 4.0, cy + 7.0), (cx - 4.0, cy - 5.0)], color, w);
                self.polygon(
                    &[(cx - 8.0, cy - 3.0), (cx - 4.0, cy - 8.0), (cx, cy - 3.0)],
                    color,
                );
                self.line(&[(cx + 4.0, cy - 7.0), (cx + 4.0, cy + 5.0)], color, w);
                self.polygon(
                    &[(cx, cy + 3.0), (cx + 4.0, cy + 8.0), (cx + 8.0, cy + 3.0)],
                    color,
                );
            }
            Icon::Target => {
                self.ring(cx, cy, 6.0, color, w);
                for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    self.line(
                        &[
                            (cx + dx * 4.0, cy + dy * 4.0),
                            (cx + dx * 9.5, cy + dy * 9.5),
                        ],
                        color,
                        w,
                    );
                }
            }
            Icon::Gear => {
                self.ring(cx, cy, 5.0, color, 2.6);
                for k in 0..8 {
                    let a = (k as f32 * 45.0).to_radians();
                    self.line(
                        &[
                            (cx + 6.0 * a.cos(), cy + 6.0 * a.sin()),
                            (cx + 8.6 * a.cos(), cy + 8.6 * a.sin()),
                        ],
                        color,
                        2.8,
                    );
                }
            }
            Icon::Up => self.line(
                &[(cx - 6.0, cy + 3.0), (cx, cy - 3.0), (cx + 6.0, cy + 3.0)],
                color,
                w,
            ),
            Icon::Down => self.line(
                &[(cx - 6.0, cy - 3.0), (cx, cy + 3.0), (cx + 6.0, cy - 3.0)],
                color,
                w,
            ),
            Icon::Back => self.line(
                &[(cx + 3.0, cy - 7.0), (cx - 4.0, cy), (cx + 3.0, cy + 7.0)],
                color,
                w,
            ),
            Icon::Lines => {
                for (dy, len) in [(-6.0, 16.0), (0.0, 16.0), (6.0, 10.0)] {
                    self.line(&[(cx - 8.0, cy + dy), (cx - 8.0 + len, cy + dy)], color, w);
                }
            }
            Icon::Copy => {
                self.frame(Area::new(cx - 3.0, cy - 3.0, 10.0, 11.0), 2.5, color, w);
                self.line(
                    &[
                        (cx - 7.0, cy + 3.5),
                        (cx - 7.0, cy - 7.0),
                        (cx + 3.5, cy - 7.0),
                    ],
                    color,
                    w,
                );
            }
            Icon::Arrow => {
                self.line(&[(cx - 7.0, cy + 7.0), (cx + 6.0, cy - 6.0)], color, w);
                self.line(
                    &[
                        (cx - 1.0, cy - 7.0),
                        (cx + 7.0, cy - 7.0),
                        (cx + 7.0, cy + 1.0),
                    ],
                    color,
                    w,
                );
            }
            Icon::Question => {
                self.ring(cx, cy, 9.0, color, w);
                let mut pb = PathBuilder::new();
                pb.move_to(cx - 3.2, cy - 2.6);
                pb.quad_to(cx - 3.0, cy - 6.0, cx, cy - 6.0);
                pb.quad_to(cx + 3.4, cy - 6.0, cx + 3.4, cy - 3.0);
                pb.quad_to(cx + 3.4, cy - 0.8, cx + 0.8, cy + 0.4);
                pb.line_to(cx, cy + 1.0);
                pb.line_to(cx, cy + 2.4);
                self.path_stroke(pb, color, w);
                self.circle(cx, cy + 5.6, 1.4, color);
            }
            Icon::Warning => {
                let mut pb = PathBuilder::new();
                pb.move_to(cx, cy - 9.0);
                pb.line_to(cx + 10.0, cy + 8.0);
                pb.line_to(cx - 10.0, cy + 8.0);
                pb.close();
                self.path_stroke(pb, color, w);
                self.line(&[(cx, cy - 3.0), (cx, cy + 2.0)], color, w);
                self.circle(cx, cy + 5.2, 1.3, color);
            }
            Icon::Check => self.line(
                &[(cx - 7.0, cy), (cx - 2.0, cy + 5.0), (cx + 7.0, cy - 5.0)],
                color,
                w,
            ),
        }
    }

    fn king(&mut self, cx: f32, cy: f32, k: f32, color: [u8; 3]) {
        let p = |x: f32, y: f32| (cx + x * k, cy + y * k);
        let (x, y) = p(-1.1, -11.2);
        self.fill(Area::new(x, y, 2.2 * k, 6.2 * k), 0.8 * k, color);
        let (x, y) = p(-3.0, -9.5);
        self.fill(Area::new(x, y, 6.0 * k, 2.2 * k), 0.8 * k, color);
        let mut pb = PathBuilder::new();
        let (x, y) = p(-6.8, 0.2);
        pb.move_to(x, y);
        let (a, b) = p(-7.8, -6.6);
        let (x, y) = p(0.0, -4.8);
        pb.quad_to(a, b, x, y);
        let (a, b) = p(7.8, -6.6);
        let (x, y) = p(6.8, 0.2);
        pb.quad_to(a, b, x, y);
        let (x, y) = p(4.3, 5.0);
        pb.line_to(x, y);
        let (x, y) = p(-4.3, 5.0);
        pb.line_to(x, y);
        pb.close();
        self.path_fill(pb, color);
        let (x, y) = p(-7.4, 5.8);
        self.fill(Area::new(x, y, 14.8 * k, 3.4 * k), 1.6 * k, color);
    }

    fn logo(&mut self, cx: f32, cy: f32, r: f32) {
        let accent = self.c.accent;
        let on = self.c.on_accent;
        self.circle(cx, cy, r, accent);
        self.king(cx, cy + 0.6 * r / 14.0, r / 14.0, on);
    }

    fn caps(&mut self, text: &str, x: f32, baseline: f32) {
        let dim = self.c.dim;
        let mut caret = x;
        let style = Style::new(11.5, true, dim);
        for c in text.chars() {
            let letter = c.to_string();
            self.text(&letter, caret, baseline, style);
            caret += self.width_of(&letter, style) + 1.2;
        }
    }

    fn pill(&mut self, right: f32, cy: f32, text: &str, dot: [u8; 3]) -> f32 {
        let style = Style::new(13.0, true, self.c.text);
        let w = self.width_of(text, style) + 34.0;
        let area = Area::new(right - w, cy - 15.0, w, 30.0);
        let card = self.c.card;
        self.fill(area, 15.0, card);
        self.circle(area.x + 15.0, cy, 4.5, dot);
        self.text(text, area.x + 25.0, cy + 4.5, style);
        area.x
    }

    fn square_button(&mut self, area: Area, icon: Icon, target: Target, active: bool) {
        let hover = self.hovered(target);
        let c = self.c;
        let fill = match (active, hover) {
            (true, true) => c.accent_hover,
            (true, false) => c.accent,
            (false, true) => c.hover,
            (false, false) => c.card,
        };
        let ink = if active { c.on_accent } else { c.text };
        self.fill(area, 12.0, fill);
        self.icon(icon, area.x + area.w / 2.0, area.y + area.h / 2.0, ink);
        self.targets.push((area, target));
    }

    fn icon_button(&mut self, area: Area, icon: Icon, target: Target) {
        if self.hovered(target) {
            let hover = self.c.hover;
            self.fill(area, 10.0, hover);
        }
        let dim = self.c.dim;
        self.icon(icon, area.x + area.w / 2.0, area.y + area.h / 2.0, dim);
        self.targets.push((area, target));
    }

    fn button(&mut self, area: Area, label: &str, icon: Icon, target: Target, active: bool) {
        let hover = self.hovered(target);
        let c = self.c;
        let fill = match (active, hover) {
            (true, true) => c.accent_hover,
            (true, false) => c.accent,
            (false, true) => c.hover,
            (false, false) => c.card,
        };
        let ink = if active { c.on_accent } else { c.text };
        self.fill(area, 12.0, fill);
        self.icon(icon, area.x + 26.0, area.y + area.h / 2.0, ink);
        self.text(
            label,
            area.x + 46.0,
            area.y + area.h / 2.0 + 6.0,
            Style::new(15.5, true, ink),
        );
        self.targets.push((area, target));
    }

    fn segmented(&mut self, x: f32, y: f32, w: f32, options: &[(String, Target, bool)]) {
        let n = options.len().max(1) as f32;
        let sw = w / n;
        let c = self.c;
        for (i, (label, target, selected)) in options.iter().enumerate() {
            let area = Area::new(x + i as f32 * sw + 2.0, y, sw - 4.0, 32.0);
            let fill = match (*selected, self.hovered(*target)) {
                (true, _) => c.accent,
                (false, true) => c.hover,
                (false, false) => c.card,
            };
            let ink = if *selected { c.on_accent } else { c.text };
            self.fill(area, 9.0, fill);
            let style = Style::new(13.0, *selected, ink).align(Align::Center);
            let label = self.fit(label, style, area.w - 6.0);
            self.text(&label, area.x + area.w / 2.0, area.y + 21.0, style);
            self.targets.push((area, *target));
        }
    }

    fn toggle(&mut self, x: f32, y: f32, w: f32, label: &str, on: bool, target: Target) {
        let c = self.c;
        let row = Area::new(x, y, w, 30.0);
        if self.hovered(target) {
            self.fill(Area::new(x - 8.0, y - 3.0, w + 16.0, 36.0), 9.0, c.hover);
        }
        self.text(label, x, y + 20.0, Style::new(14.5, true, c.text));
        let tx = x + w - 52.0;
        self.fill(
            Area::new(tx, y + 1.0, 52.0, 28.0),
            14.0,
            if on { c.accent } else { c.line },
        );
        let knob = if on { tx + 38.0 } else { tx + 14.0 };
        self.circle(knob, y + 15.0, 11.0, WHITE);
        self.targets.push((row, target));
    }
}

pub struct Panel {
    pub view: View,
    pub page: Page,
    pub tab: Tab,
    pub part: Part,
    pub why: bool,
    pub status: PanelStatus,
    pub settings: PanelSettings,
    bold: Option<FontArc>,
    regular: Option<FontArc>,
    targets: Vec<(Area, Target)>,
    hover: Option<Target>,
    pressed: Option<Target>,
    slider: Option<Area>,
    sliding: Option<u32>,
    shown_eval: f32,
}

impl Panel {
    pub fn new(settings: PanelSettings, status: PanelStatus) -> Panel {
        Panel {
            view: if settings.start_folded {
                View::Folded
            } else {
                View::Open
            },
            page: Page::Play,
            tab: Tab::Engine,
            part: Part::Background,
            why: false,
            status,
            settings,
            bold: load_font("sans-serif:bold"),
            regular: load_font("sans-serif"),
            targets: Vec::new(),
            hover: None,
            pressed: None,
            slider: None,
            sliding: None,
            shown_eval: 0.5,
        }
    }

    fn target_eval(&self) -> f32 {
        self.status.eval.unwrap_or(0.5).clamp(0.0, 1.0)
    }

    pub fn animating(&self) -> bool {
        (self.shown_eval - self.target_eval()).abs() > BAR_SETTLED
    }

    pub fn animate(&mut self) -> bool {
        let target = self.target_eval();
        self.shown_eval += (target - self.shown_eval) * 0.22;
        if (self.shown_eval - target).abs() <= BAR_SETTLED {
            self.shown_eval = target;
            return false;
        }
        true
    }

    pub fn size(&self) -> (u32, u32) {
        match self.view {
            View::Folded => (WIDTH as u32, FOLDED_HEIGHT),
            View::Open => (WIDTH as u32, page_height(self.settings.lines)),
            View::Settings => (WIDTH as u32, SETTINGS_HEIGHT),
        }
    }

    pub fn set_status(&mut self, status: PanelStatus) -> bool {
        if self.status == status {
            return false;
        }
        self.status = status;
        true
    }

    fn target_at(&self, x: f64, y: f64) -> Option<Target> {
        self.targets
            .iter()
            .find(|(area, _)| area.contains(x, y))
            .map(|(_, target)| *target)
    }

    pub fn hover_at(&mut self, x: f64, y: f64) -> bool {
        let target = self.target_at(x, y);
        let changed = target != self.hover;
        self.hover = target;
        changed
    }

    pub fn over_target(&self) -> bool {
        self.hover.is_some_and(|t| t != Target::Open)
    }

    pub fn leave(&mut self) -> bool {
        self.hover.take().is_some()
    }

    pub fn press(&mut self, x: f64, y: f64) -> Press {
        let target = self.target_at(x, y);
        self.pressed = target;
        match target {
            None | Some(Target::Open) => Press::Handle,
            Some(Target::Slider) => {
                self.slide(x);
                Press::Slider
            }
            Some(_) => Press::Button,
        }
    }

    pub fn cancel_press(&mut self) {
        self.pressed = None;
        self.sliding = None;
    }

    pub fn slide(&mut self, x: f64) -> bool {
        let (Some(Target::Slider), Some(track)) = (self.pressed, self.slider) else {
            return false;
        };
        let t = ((x as f32 - track.x) / track.w).clamp(0.0, 1.0);
        let index = (t * ELO_STEPS as f32).round() as usize;
        let elo = index_elo(index);
        let changed = self.sliding != Some(elo);
        self.sliding = Some(elo);
        changed
    }

    pub fn release(&mut self, x: f64, y: f64) -> Option<PanelAction> {
        let pressed = self.pressed.take();
        if pressed == Some(Target::Slider) {
            let elo = self.sliding.take().unwrap_or(self.settings.elo);
            if elo == self.settings.elo {
                return None;
            }
            self.settings.elo = elo;
            return Some(PanelAction::Setting(Setting::Elo(elo)));
        }
        let target = self.target_at(x, y)?;
        if pressed != Some(target) {
            return None;
        }
        self.hover = None;
        match target {
            Target::Open | Target::Back => {
                self.view = View::Open;
                None
            }
            Target::Fold => {
                self.view = View::Folded;
                None
            }
            Target::ShowSettings => {
                self.view = View::Settings;
                None
            }
            Target::Page(page) => {
                self.page = page;
                self.view = View::Open;
                None
            }
            Target::Why => {
                self.why = !self.why;
                None
            }
            Target::Tab(tab) => {
                self.tab = tab;
                None
            }
            Target::Part(part) => {
                self.part = part;
                None
            }
            Target::Slider => None,
            Target::Act(action) => {
                if let PanelAction::Setting(setting) = action {
                    self.apply(setting);
                }
                Some(action)
            }
        }
    }

    pub fn apply(&mut self, setting: Setting) {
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
            Setting::Hints(HintLevel::Off) => {}
            Setting::Hints(level) => s.hint_level = level,
            Setting::Place {
                position,
                right,
                bottom,
            } => {
                s.position = position;
                s.right = right;
                s.bottom = bottom;
            }
        }
    }

    pub fn render(&mut self, scale: f32) -> Option<Pixmap> {
        let (w, h) = self.size();
        let pixmap = Pixmap::new(
            (w as f32 * scale).ceil() as u32,
            (h as f32 * scale).ceil() as u32,
        )?;
        let bold = self.bold.clone();
        let regular = self.regular.clone();
        let mut ui = Ui {
            pixmap,
            scale,
            bold: bold.as_ref(),
            regular: regular.as_ref(),
            hover: self.hover,
            targets: Vec::new(),
            c: shades(&self.settings.colors),
        };
        let full = Area::new(1.0, 1.0, w as f32 - 2.0, h as f32 - 2.0);
        let radius = 18.0;
        let (bg, line) = (ui.c.bg, ui.c.line);
        ui.fill(full, radius, bg);
        self.slider = None;
        match self.view {
            View::Folded => self.draw_folded(&mut ui),
            View::Open => {
                self.draw_strip(&mut ui, Some(self.page));
                match self.page {
                    Page::Play => self.draw_play(&mut ui),
                    Page::Analysis => self.draw_analysis(&mut ui, h as f32),
                    Page::Coach => self.draw_coach(&mut ui),
                }
            }
            View::Settings => {
                self.draw_strip(&mut ui, None);
                self.draw_settings(&mut ui);
            }
        }
        ui.frame(full, radius, line, 1.5);
        self.targets = ui.targets;
        Some(ui.pixmap)
    }

    fn health_color(&self, c: &Shades) -> [u8; 3] {
        match self.status.health {
            Health::Good => GREEN,
            Health::Busy => ORANGE,
            Health::Bad => RED,
            Health::Off => c.dim,
        }
    }

    fn short_state(&self) -> &'static str {
        match self.status.health {
            Health::Off => "Stopped",
            Health::Bad => "Lost sync",
            Health::Good => "In sync",
            Health::Busy if self.status.state.starts_with("Calibrating") => "Calibrating",
            Health::Busy if self.status.state.starts_with("Looking") => "Looking",
            Health::Busy if self.status.state.starts_with("Starting") => "Starting",
            Health::Busy => "Waiting",
        }
    }

    fn bar_colors(&self) -> ([u8; 3], [u8; 3]) {
        match self.status.side {
            Side::White => (BAR_LIGHT, BAR_DARK),
            Side::Black => (BAR_DARK, BAR_LIGHT),
        }
    }

    fn draw_folded(&self, ui: &mut Ui) {
        let w = WIDTH;
        let c = ui.c;
        ui.logo(36.0, 36.0, 17.0);
        ui.text("Rusty-chess", 62.0, 43.0, Style::new(19.0, true, c.text));
        ui.icon_button(
            Area::new(w - 50.0, 18.0, 36.0, 36.0),
            Icon::Down,
            Target::Open,
        );
        let pill_x = ui.pill(w - 58.0, 36.0, self.short_state(), self.health_color(&c));
        ui.targets
            .push((Area::new(0.0, 0.0, pill_x - 4.0, 66.0), Target::Open));
        let card = Area::new(16.0, 70.0, w - 32.0, 62.0);
        ui.fill(card, 14.0, c.card);
        let big = Style::new(28.0, true, c.text);
        let label = self.status.label.clone().unwrap_or_else(|| "-".to_string());
        ui.text(&label, card.x + 16.0, card.y + 42.0, big);
        let tx = card.x + 16.0 + ui.width_of(&label, big).max(56.0) + 18.0;
        let think = seconds_label(self.settings.think_ms);
        let small = Style::new(12.5, false, c.dim);
        let think_w = ui.width_of(&think, small);
        ui.text(
            &think,
            card.x + card.w - 16.0,
            card.y + 37.0,
            small.align(Align::Right),
        );
        let room = card.x + card.w - 16.0 - think_w - 12.0 - tx;
        let strong = Style::new(16.0, true, c.text);
        if let Some(notice) = &self.status.notice {
            let style = Style::new(13.0, true, c.accent);
            let (first, second) = ui.wrap(notice, style, room);
            ui.text(&first, tx, card.y + 27.0, style);
            if let Some(second) = second {
                ui.text(
                    &second,
                    tx,
                    card.y + 46.0,
                    Style::new(13.0, false, c.accent),
                );
            }
            return self.draw_folded_buttons(ui);
        }
        let first = match (&self.status.best, self.status.my_turn) {
            (Some(best), true) => format!("{}: {best}", self.best_word()),
            (_, true) => "Thinking...".to_string(),
            (_, false) if !self.status.watching => "Stopped".to_string(),
            (_, false) => "Their move".to_string(),
        };
        let first = ui.fit(&first, strong, room);
        ui.text(&first, tx, card.y + 27.0, strong);
        let mut second = Vec::new();
        if let Some(depth) = self.status.depth {
            second.push(format!("depth {depth}"));
        }
        second.push(format!("{} to move", self.status.to_move.name()));
        let second = ui.fit(&second.join(" · "), small, room);
        ui.text(&second, tx, card.y + 47.0, small);
        self.draw_folded_buttons(ui);
    }

    fn draw_folded_buttons(&self, ui: &mut Ui) {
        let w = WIDTH;
        let c = ui.c;
        let bar = Area::new(16.0, 144.0, w - 32.0, 8.0);
        let (mine, theirs) = self.bar_colors();
        ui.fill(bar, 4.0, theirs);
        let filled = bar.w * self.shown_eval.clamp(0.0, 1.0);
        if filled > 0.5 {
            ui.fill(Area::new(bar.x, bar.y, filled, bar.h), 4.0, mine);
        }
        ui.frame(bar, 4.0, c.line, 1.0);
        let bw = (w - 32.0 - 4.0 * 8.0) / 5.0;
        let area = |i: f32| Area::new(16.0 + i * (bw + 8.0), 164.0, bw, 46.0);
        if self.status.watching {
            ui.square_button(
                area(0.0),
                Icon::Stop,
                Target::Act(PanelAction::Command(Command::Stop)),
                true,
            );
        } else {
            ui.square_button(
                area(0.0),
                Icon::Play,
                Target::Act(PanelAction::Command(Command::Start)),
                false,
            );
        }
        ui.square_button(
            area(1.0),
            if self.status.hints {
                Icon::Eye
            } else {
                Icon::EyeOff
            },
            Target::Act(PanelAction::Command(Command::Toggle)),
            self.status.hints,
        );
        ui.square_button(
            area(2.0),
            Icon::Resync,
            Target::Act(PanelAction::Command(Command::Resync)),
            false,
        );
        ui.square_button(
            area(3.0),
            Icon::Flip,
            Target::Act(PanelAction::Command(Command::Flip)),
            false,
        );
        ui.square_button(area(4.0), Icon::Gear, Target::ShowSettings, false);
    }

    fn best_word(&self) -> &'static str {
        if self.settings.elo == 0 {
            "Best"
        } else {
            "Suggested"
        }
    }

    fn draw_strip(&self, ui: &mut Ui, active: Option<Page>) {
        let w = WIDTH;
        let c = ui.c;
        ui.fill(Area::new(1.0, 1.0, w - 2.0, STRIP + 20.0), 17.0, c.strip);
        ui.fill(Area::new(1.0, STRIP, w - 2.0, 22.0), 0.0, c.bg);
        let label_style = |on: bool| Style::new(13.0, true, if on { c.text } else { c.dim });
        let icon_w = 20.0;
        let text_ws: Vec<f32> = PAGES
            .iter()
            .map(|(_, name)| ui.width_of(name, label_style(true)))
            .collect();
        let room = w - 84.0 - 10.0 - 2.0 * (PAGES.len() as f32 - 1.0);
        let pad =
            ((room - icon_w - text_ws.iter().sum::<f32>()) / PAGES.len() as f32).clamp(10.0, 28.0);
        let mut x = 10.0;
        let mut previous_active = true;
        for ((page, name), text_w) in PAGES.iter().zip(&text_ws) {
            let (page, name) = (*page, *name);
            let on = active == Some(page);
            let style = label_style(on);
            let icon = page == Page::Play;
            let tw = text_w + pad + if icon { icon_w } else { 0.0 };
            let target = Target::Page(page);
            if on {
                let r = 9.0;
                ui.fill(Area::new(x, 7.0, tw, STRIP), 10.0, c.bg);
                ui.fill(Area::new(x - r, STRIP - r, r, r), 0.0, c.bg);
                ui.circle(x - r, STRIP - r, r, c.strip);
                ui.fill(Area::new(x + tw, STRIP - r, r, r), 0.0, c.bg);
                ui.circle(x + tw + r, STRIP - r, r, c.strip);
            } else {
                if ui.hovered(target) {
                    let hover = mix(c.strip, c.text, 0.1);
                    ui.fill(Area::new(x + 3.0, 11.0, tw - 6.0, 27.0), 8.0, hover);
                }
                if !previous_active {
                    let sep = mix(c.strip, c.text, 0.18);
                    ui.line(&[(x - 1.0, 17.0), (x - 1.0, 33.0)], sep, 1.0);
                }
            }
            previous_active = on;
            let mut tx = x + pad / 2.0;
            if icon {
                let ink = if on { c.text } else { c.dim };
                ui.king(tx + 7.0, 26.0, 0.72, ink);
                tx += icon_w;
            }
            ui.text(name, tx, 30.0, style);
            ui.targets
                .push((Area::new(x, 7.0, tw, STRIP - 7.0), target));
            x += tw + 2.0;
        }
        let settings_on = active.is_none();
        let gear = Area::new(w - 76.0, 7.0, 32.0, 32.0);
        if settings_on {
            ui.fill(gear, 10.0, c.bg);
        }
        ui.icon_button(gear, Icon::Gear, Target::ShowSettings);
        ui.icon_button(Area::new(w - 42.0, 7.0, 32.0, 32.0), Icon::Up, Target::Fold);
    }

    fn draw_lines(&self, ui: &mut Ui, y: f32) {
        let w = WIDTH;
        let c = ui.c;
        ui.caps("TOP LINES", 18.0, y);
        for i in 0..self.settings.lines.clamp(1, MAX_LINES) as usize {
            let row = Area::new(16.0, y + 10.0 + i as f32 * LINE_ROW, w - 32.0, 34.0);
            ui.fill(row, 10.0, c.card);
            match self.status.lines.get(i) {
                Some(line) => {
                    ui.text(
                        &line.score,
                        row.x + 14.0,
                        row.y + 22.5,
                        Style::new(14.0, true, c.text),
                    );
                    let style = Style::new(14.0, false, mix(c.text, c.dim, 0.35));
                    let moves = ui.fit(&line.moves, style, row.w - 84.0);
                    ui.text(&moves, row.x + 72.0, row.y + 22.5, style);
                }
                None => ui.text(
                    "-",
                    row.x + 14.0,
                    row.y + 22.5,
                    Style::new(14.0, false, c.dim),
                ),
            }
        }
    }

    fn draw_play(&self, ui: &mut Ui) {
        let w = WIDTH;
        let c = ui.c;
        let top = STRIP + 12.0;
        let card = Area::new(16.0, top, w - 32.0 - BAR_W - 8.0, 116.0);
        let bar = Area::new(w - 16.0 - BAR_W, top, BAR_W, 116.0);
        let (mine, theirs) = self.bar_colors();
        let filled = bar.h * self.shown_eval.clamp(0.0, 1.0);
        ui.fill(bar, 5.0, theirs);
        if filled > 0.5 {
            ui.fill(
                Area::new(bar.x, bar.y + bar.h - filled, bar.w, filled),
                5.0,
                mine,
            );
        }
        let middle = bar.y + bar.h / 2.0;
        ui.line(
            &[(bar.x + 2.0, middle), (bar.x + bar.w - 2.0, middle)],
            mix(BAR_LIGHT, BAR_DARK, 0.5),
            1.0,
        );
        ui.frame(bar, 5.0, c.line, 1.0);
        ui.fill(card, 14.0, c.card);
        ui.circle(34.0, top + 23.0, 6.0, self.health_color(&c));
        let state = ui.fit(
            &self.status.state,
            Style::new(15.0, true, c.text),
            card.w - 44.0,
        );
        ui.text(&state, 48.0, top + 29.0, Style::new(15.0, true, c.text));
        let big = Style::new(30.0, true, c.text).align(Align::Right);
        let label = self.status.label.clone();
        let label_w = label.as_ref().map_or(0.0, |l| ui.width_of(l, big));
        let max_line = card.w - 32.0 - if label.is_some() { label_w + 14.0 } else { 0.0 };
        let small = Style::new(13.0, false, c.dim);
        if let Some(notice) = &self.status.notice {
            let style = Style::new(13.0, false, c.accent);
            let (first, second) = ui.wrap(notice, style, max_line);
            ui.text(&first, 32.0, top + 54.0, style);
            if let Some(second) = second {
                ui.text(&second, 32.0, top + 76.0, style);
            }
        } else {
            let you = if !self.status.watching {
                "Press Start to watch the board".to_string()
            } else {
                format!(
                    "You play {} · {}",
                    self.status.side.name(),
                    if self.status.my_turn {
                        "your move"
                    } else {
                        "their move"
                    }
                )
            };
            let you = ui.fit(&you, small, max_line);
            ui.text(&you, 32.0, top + 54.0, small);
            let best = match (&self.status.best, self.status.depth) {
                (Some(best), Some(depth)) if self.status.my_turn => {
                    Some(format!("{}: {best} (depth {depth})", self.best_word()))
                }
                (Some(best), None) if self.status.my_turn => {
                    Some(format!("{}: {best}", self.best_word()))
                }
                _ if self.status.watching && !self.status.my_turn => {
                    Some(match self.status.lines.first() {
                        Some(line) => format!(
                            "Their best: {}",
                            line.moves.split_whitespace().next().unwrap_or("-")
                        ),
                        None => "Waiting for their move".to_string(),
                    })
                }
                _ => None,
            };
            if let Some(best) = best {
                let best = ui.fit(&best, small, max_line);
                ui.text(&best, 32.0, top + 76.0, small);
            }
        }
        if let Some(opening) = &self.status.opening {
            let opening = ui.fit(&format!("Opening: {opening}"), small, max_line);
            ui.text(&opening, 32.0, top + 98.0, small);
        }
        if let Some(label) = &label {
            ui.text(label, card.x + card.w - 16.0, top + 82.0, big);
        }
        let lines_y = top + 116.0 + 28.0;
        self.draw_lines(ui, lines_y);
        let n = self.settings.lines.clamp(1, MAX_LINES) as f32;
        let bw = (w - 32.0 - 10.0) / 2.0;
        let bh = 48.0;
        let x0 = 16.0;
        let x1 = 16.0 + bw + 10.0;
        let first_row = lines_y + 10.0 + n * LINE_ROW + 6.0;
        let row = |r: f32| first_row + r * (bh + 8.0);
        if self.status.watching {
            ui.button(
                Area::new(x0, row(0.0), bw, bh),
                "Stop",
                Icon::Stop,
                Target::Act(PanelAction::Command(Command::Stop)),
                true,
            );
        } else {
            ui.button(
                Area::new(x0, row(0.0), bw, bh),
                "Start",
                Icon::Play,
                Target::Act(PanelAction::Command(Command::Start)),
                false,
            );
        }
        ui.button(
            Area::new(x1, row(0.0), bw, bh),
            if self.status.hints {
                "Hints on"
            } else {
                "Hints off"
            },
            if self.status.hints {
                Icon::Eye
            } else {
                Icon::EyeOff
            },
            Target::Act(PanelAction::Command(Command::Toggle)),
            self.status.hints,
        );
        ui.button(
            Area::new(x0, row(1.0), bw, bh),
            "Resync",
            Icon::Resync,
            Target::Act(PanelAction::Command(Command::Resync)),
            false,
        );
        ui.button(
            Area::new(x1, row(1.0), bw, bh),
            "Flip side",
            Icon::Flip,
            Target::Act(PanelAction::Command(Command::Flip)),
            false,
        );
        ui.button(
            Area::new(x0, row(2.0), bw, bh),
            "Calibrate",
            Icon::Target,
            Target::Act(PanelAction::Command(Command::Calibrate)),
            false,
        );
        let lines = self.settings.lines.clamp(1, MAX_LINES);
        ui.button(
            Area::new(x1, row(2.0), bw, bh),
            &format!("Lines: {lines}"),
            Icon::Lines,
            Target::Act(PanelAction::Setting(Setting::Lines(lines % MAX_LINES + 1))),
            false,
        );
        ui.button(
            Area::new(x0, row(3.0), bw, bh),
            "Copy FEN",
            Icon::Copy,
            Target::Act(PanelAction::Command(Command::CopyFen)),
            false,
        );
        ui.button(
            Area::new(x1, row(3.0), bw, bh),
            "Arrows",
            Icon::Arrow,
            Target::Act(PanelAction::Setting(Setting::Arrows(!self.settings.arrows))),
            self.settings.arrows,
        );
        let footer = row(4.0) + 12.0;
        let small = Style::new(12.5, false, c.dim);
        let mut board = match self.status.board {
            Some(px) => format!("Board: {px} px"),
            None => "Board: not found yet".to_string(),
        };
        if let Some(fps) = self.status.fps {
            board.push_str(&format!(" · {fps} fps capture"));
        }
        ui.text(&board, 18.0, footer, small);
        let engine = ui.fit(
            &format!(
                "Stockfish: {} · {}",
                elo_label(self.settings.elo),
                self.status.engine
            ),
            small,
            w - 36.0,
        );
        ui.text(&engine, 18.0, footer + 20.0, small);
    }

    fn live_word(&self) -> &'static str {
        match self.status.health {
            Health::Good => "Live",
            _ => self.short_state(),
        }
    }

    fn draw_analysis(&self, ui: &mut Ui, height: f32) {
        let w = WIDTH;
        let c = ui.c;
        let top = STRIP + 12.0;
        let card = Area::new(16.0, top, w - 32.0, 112.0);
        ui.fill(card, 14.0, c.card);
        let big = Style::new(34.0, true, c.text);
        let label = self.status.label.clone().unwrap_or_else(|| "-".to_string());
        ui.text(&label, card.x + 18.0, card.y + 46.0, big);
        let label_w = ui.width_of(&label, big);
        let small = Style::new(13.0, false, c.dim);
        let mut about = Vec::new();
        if let Some(opening) = &self.status.opening {
            about.push(opening.clone());
        }
        about.push(format!("move {}", self.status.move_number));
        let about = ui.fit(&about.join(" · "), small, card.w - label_w - 52.0);
        ui.text(
            &about,
            card.x + card.w - 18.0,
            card.y + 42.0,
            small.align(Align::Right),
        );
        let wdl_bar = Area::new(card.x + 18.0, card.y + 60.0, card.w - 36.0, 10.0);
        match self.status.wdl {
            Some([win, draw, loss]) => {
                let total = (win + draw + loss).max(1) as f32;
                let (mine, theirs) = self.bar_colors();
                let draw_color = mix(BAR_LIGHT, BAR_DARK, 0.55);
                ui.fill(wdl_bar, 5.0, theirs);
                let win_w = wdl_bar.w * win as f32 / total;
                let draw_w = wdl_bar.w * draw as f32 / total;
                if win_w + draw_w > 0.5 {
                    ui.fill(
                        Area::new(wdl_bar.x, wdl_bar.y, win_w + draw_w, wdl_bar.h),
                        5.0,
                        draw_color,
                    );
                }
                if win_w > 0.5 {
                    ui.fill(Area::new(wdl_bar.x, wdl_bar.y, win_w, wdl_bar.h), 5.0, mine);
                }
                let pct = |v: u32| format!("{:.0}%", v as f32 * 100.0 / total);
                let y = card.y + 94.0;
                ui.text(&format!("Win {}", pct(win)), wdl_bar.x, y, small);
                ui.text(
                    &format!("Draw {}", pct(draw)),
                    wdl_bar.x + wdl_bar.w / 2.0,
                    y,
                    small.align(Align::Center),
                );
                ui.text(
                    &format!("Loss {}", pct(loss)),
                    wdl_bar.x + wdl_bar.w,
                    y,
                    small.align(Align::Right),
                );
            }
            None => {
                ui.fill(wdl_bar, 5.0, c.line);
                ui.text(
                    "Win, draw and loss chances show after the first search",
                    wdl_bar.x,
                    card.y + 94.0,
                    Style::new(12.0, false, c.dim),
                );
            }
        }
        let graph_label = card.y + card.h + 26.0;
        ui.caps("EVAL GRAPH", 18.0, graph_label);
        let live = self.live_word();
        let live_style = Style::new(12.5, true, c.text).align(Align::Right);
        ui.text(live, w - 18.0, graph_label, live_style);
        let live_w = ui.width_of(live, live_style);
        ui.circle(
            w - 18.0 - live_w - 9.0,
            graph_label - 4.0,
            4.0,
            self.health_color(&c),
        );
        let n = self.settings.lines.clamp(1, MAX_LINES) as f32;
        let graph_h =
            height - (graph_label + 10.0) - 12.0 - 64.0 - 26.0 - 10.0 - n * LINE_ROW - 12.0;
        let graph = Area::new(16.0, graph_label + 10.0, w - 32.0, graph_h.max(60.0));
        self.draw_graph(ui, graph);
        let tiles_y = graph.y + graph.h + 12.0;
        let tw = (w - 32.0 - 3.0 * 8.0) / 4.0;
        let stats = self.status.stats;
        let values = [
            (
                "Depth",
                stats.map(|s| format!("{}/{}", s.depth, s.seldepth.max(s.depth))),
            ),
            ("Nodes", stats.map(|s| count_label(s.nodes))),
            ("Speed", stats.map(|s| format!("{}/s", count_label(s.nps)))),
            ("Hash", stats.map(|s| hash_label(s.hashfull))),
        ];
        for (i, (name, value)) in values.iter().enumerate() {
            let tile = Area::new(16.0 + i as f32 * (tw + 8.0), tiles_y, tw, 64.0);
            ui.fill(tile, 12.0, c.card);
            ui.text(
                name,
                tile.x + 12.0,
                tile.y + 24.0,
                Style::new(12.0, false, c.dim),
            );
            let style = Style::new(17.0, true, c.text);
            let value = ui.fit(value.as_deref().unwrap_or("-"), style, tile.w - 18.0);
            ui.text(&value, tile.x + 12.0, tile.y + 50.0, style);
        }
        self.draw_lines(ui, tiles_y + 64.0 + 26.0);
    }

    fn draw_graph(&self, ui: &mut Ui, area: Area) {
        let c = ui.c;
        ui.fill(area, 14.0, c.card);
        let mid = area.y + area.h / 2.0;
        ui.line(
            &[(area.x + 8.0, mid), (area.x + area.w - 8.0, mid)],
            c.line,
            1.0,
        );
        let points = &self.status.graph;
        if points.len() < 2 {
            ui.text(
                "The graph fills in as the game goes on",
                area.x + area.w / 2.0,
                mid - 10.0,
                Style::new(12.5, false, c.dim).align(Align::Center),
            );
            return;
        }
        let x0 = area.x + 10.0;
        let span = area.w - 20.0;
        let half = area.h / 2.0 - 12.0;
        let step = span / (points.len() - 1) as f32;
        let curve: Vec<(f32, f32)> = points
            .iter()
            .enumerate()
            .map(|(i, v)| {
                (
                    x0 + i as f32 * step,
                    mid - (v.clamp(0.0, 1.0) - 0.5) * 2.0 * half,
                )
            })
            .collect();
        let mut shape = vec![(x0, mid)];
        shape.extend(curve.iter().copied());
        shape.push((x0 + span, mid));
        ui.polygon(&shape, mix(c.card, c.text, 0.16));
        ui.line(&curve, c.text, 2.0);
        if let Some((x, y)) = curve.last() {
            ui.circle(*x, *y, 5.0, self.health_color(&c));
        }
    }

    fn draw_coach(&self, ui: &mut Ui) {
        let w = WIDTH;
        let c = ui.c;
        let top = STRIP + 12.0;
        let review = self.status.review.as_ref();
        let extra = review.filter(|_| self.why).map_or(0.0, |r| {
            [r.best_line.is_some(), r.played_line.is_some()]
                .iter()
                .filter(|b| **b)
                .count() as f32
                * 22.0
                + 8.0
        });
        let card = Area::new(16.0, top, w - 32.0, 116.0 + extra);
        ui.fill(card, 14.0, c.card);
        ui.caps("YOUR LAST MOVE", card.x + 18.0, card.y + 26.0);
        ui.pill(
            card.x + card.w - 12.0,
            card.y + 21.0,
            self.short_state(),
            self.health_color(&c),
        );
        let small = Style::new(13.0, false, c.dim);
        match review {
            Some(review) => {
                let big = Style::new(24.0, true, c.text);
                ui.text(&review.text, card.x + 18.0, card.y + 64.0, big);
                if let Some(class) = review.class {
                    let x = card.x + 18.0 + ui.width_of(&review.text, big) + 12.0;
                    let style = Style::new(13.0, true, INK);
                    let bw = ui.width_of(class.name(), style) + 24.0;
                    ui.fill(
                        Area::new(x, card.y + 42.0, bw, 28.0),
                        14.0,
                        class_color(class),
                    );
                    ui.text(class.name(), x + 12.0, card.y + 61.0, style);
                }
                let summary = match &review.eval {
                    Some(eval) => format!("{eval} · {}", review.summary),
                    None => review.summary.clone(),
                };
                let (first, second) = ui.wrap(&summary, small, card.w - 36.0);
                ui.text(&first, card.x + 18.0, card.y + 92.0, small);
                if let Some(second) = second
                    && !self.why
                {
                    ui.text(&second, card.x + 18.0, card.y + 109.0, small);
                }
                if self.why {
                    let mut y = card.y + 118.0;
                    let label = Style::new(12.5, true, c.text);
                    let text = Style::new(12.5, false, c.text);
                    for (name, line) in
                        [("Best", &review.best_line), ("Yours", &review.played_line)]
                    {
                        if let Some(line) = line {
                            ui.text(name, card.x + 18.0, y, label);
                            let line = ui.fit(line, text, card.w - 90.0);
                            ui.text(&line, card.x + 72.0, y, text);
                            y += 22.0;
                        }
                    }
                }
            }
            None => {
                ui.text(
                    "No move to review yet",
                    card.x + 18.0,
                    card.y + 64.0,
                    Style::new(20.0, true, c.text),
                );
                ui.text(
                    "Play a move and the coach rates it here.",
                    card.x + 18.0,
                    card.y + 92.0,
                    small,
                );
            }
        }
        let label = Style::new(14.5, true, c.text);
        let y = card.y + card.h + 30.0;
        ui.text("Hint level", 18.0, y, label);
        let current = if self.status.hints {
            self.settings.hint_level
        } else {
            HintLevel::Off
        };
        let levels: Vec<(String, Target, bool)> = [
            (HintLevel::Off, "Off"),
            (HintLevel::Piece, "Piece"),
            (HintLevel::Square, "Square"),
            (HintLevel::Full, "Full move"),
        ]
        .iter()
        .map(|(level, name)| {
            (
                name.to_string(),
                Target::Act(PanelAction::Setting(Setting::Hints(*level))),
                current == *level,
            )
        })
        .collect();
        ui.segmented(16.0, y + 10.0, w - 32.0, &levels);
        let banner = Area::new(16.0, y + 56.0, w - 32.0, 46.0);
        let (fill, icon, color, text) = match &self.status.threat {
            ThreatInfo::Move(m) => (
                mix(c.bg, ORANGE, 0.16),
                Icon::Warning,
                ORANGE,
                format!("Opponent threatens {m}"),
            ),
            ThreatInfo::Nothing => (
                c.card,
                Icon::Check,
                GREEN,
                "No threats right now".to_string(),
            ),
            ThreatInfo::Looking => (
                c.card,
                Icon::Warning,
                c.dim,
                "Looking for threats...".to_string(),
            ),
            ThreatInfo::Waiting => (
                c.card,
                Icon::Warning,
                c.dim,
                "Threats show on your move".to_string(),
            ),
        };
        ui.fill(banner, 12.0, fill);
        ui.icon(icon, banner.x + 26.0, banner.y + banner.h / 2.0, color);
        let style = Style::new(14.5, true, color);
        let text = ui.fit(&text, style, banner.w - 62.0);
        ui.text(&text, banner.x + 50.0, banner.y + 29.0, style);
        let y = banner.y + banner.h + 32.0;
        ui.text("Accuracy", 18.0, y, label);
        for (i, (name, value, ink)) in [
            ("You", self.status.accuracy[0], c.text),
            ("Opponent", self.status.accuracy[1], c.dim),
        ]
        .iter()
        .enumerate()
        {
            let row = y + 26.0 + i as f32 * 26.0;
            ui.text(name, 18.0, row, Style::new(14.0, false, c.dim));
            let track = Area::new(112.0, row - 8.0, w - 112.0 - 72.0, 8.0);
            ui.fill(track, 4.0, c.line);
            if let Some(v) = value {
                let filled = track.w * (v / 100.0).clamp(0.0, 1.0);
                if filled > 0.5 {
                    ui.fill(Area::new(track.x, track.y, filled, track.h), 4.0, *ink);
                }
            }
            let shown = value.map_or("-".to_string(), |v| format!("{v:.0}%"));
            ui.text(
                &shown,
                w - 18.0,
                row,
                Style::new(14.0, true, c.text).align(Align::Right),
            );
        }
        let by = y + 26.0 + 2.0 * 26.0 + 6.0;
        let bw = (w - 32.0 - 10.0) / 2.0;
        ui.button(
            Area::new(16.0, by, bw, 48.0),
            "Why?",
            Icon::Question,
            Target::Why,
            self.why,
        );
        ui.button(
            Area::new(16.0 + bw + 10.0, by, bw, 48.0),
            "Show threat",
            Icon::Warning,
            Target::Act(PanelAction::Command(Command::Threat)),
            self.status.show_threat,
        );
    }

    fn draw_settings(&mut self, ui: &mut Ui) {
        let w = WIDTH;
        let c = ui.c;
        let top = STRIP + 8.0;
        ui.icon_button(Area::new(12.0, top, 36.0, 36.0), Icon::Back, Target::Back);
        ui.text("Settings", 56.0, top + 24.5, Style::new(19.0, true, c.text));
        let tabs = vec![
            (
                "Engine".to_string(),
                Target::Tab(Tab::Engine),
                self.tab == Tab::Engine,
            ),
            (
                "Colours".to_string(),
                Target::Tab(Tab::Colours),
                self.tab == Tab::Colours,
            ),
            (
                "Panel".to_string(),
                Target::Tab(Tab::Panel),
                self.tab == Tab::Panel,
            ),
        ];
        ui.segmented(20.0, top + 48.0, w - 40.0, &tabs);
        let dy = top + 48.0 - 62.0;
        match self.tab {
            Tab::Engine => self.draw_engine_tab(ui, dy),
            Tab::Colours => self.draw_colours_tab(ui, dy),
            Tab::Panel => self.draw_panel_tab(ui, dy),
        }
    }

    fn draw_engine_tab(&mut self, ui: &mut Ui, dy: f32) {
        let w = WIDTH;
        let c = ui.c;
        let x = 20.0;
        let cw = w - 40.0;
        let label = Style::new(14.5, true, c.text);
        let s = self.settings.clone();
        let elo = self.sliding.unwrap_or(s.elo);
        ui.text("Strength", x, 128.0 + dy, label);
        ui.text(
            &elo_label(elo),
            x + cw,
            128.0 + dy,
            Style::new(14.5, true, c.accent).align(Align::Right),
        );
        let track = Area::new(x + 10.0, 140.0 + dy, cw - 20.0, 30.0);
        let t = elo_index(elo) as f32 / ELO_STEPS as f32;
        let ty = track.y + track.h / 2.0;
        ui.fill(Area::new(track.x, ty - 3.0, track.w, 6.0), 3.0, c.line);
        ui.fill(
            Area::new(track.x, ty - 3.0, track.w * t, 6.0),
            3.0,
            c.accent,
        );
        let knob = track.x + track.w * t;
        if ui.hovered(Target::Slider) || self.sliding.is_some() {
            ui.circle(knob, ty, 14.0, c.hover);
        }
        ui.circle(knob, ty, 10.0, WHITE);
        ui.ring(knob, ty, 10.0, c.accent, 2.0);
        ui.targets.push((
            Area::new(track.x - 12.0, track.y, track.w + 24.0, track.h),
            Target::Slider,
        ));
        self.slider = Some(track);
        let tiny = Style::new(11.5, false, c.dim);
        ui.text("600", track.x, 186.0 + dy, tiny.align(Align::Center));
        ui.text(
            "1320",
            track.x + track.w * (7.2 / ELO_STEPS as f32),
            186.0 + dy,
            tiny.align(Align::Center),
        );
        ui.text(
            "2000",
            track.x + track.w * (14.0 / ELO_STEPS as f32),
            186.0 + dy,
            tiny.align(Align::Center),
        );
        ui.text(
            "Max",
            track.x + track.w,
            186.0 + dy,
            tiny.align(Align::Center),
        );
        ui.text("Think time", x, 220.0 + dy, label);
        let think: Vec<(String, Target, bool)> = THINK_TIMES
            .iter()
            .map(|&ms| {
                (
                    seconds_label(ms),
                    Target::Act(PanelAction::Setting(Setting::ThinkMs(ms))),
                    s.think_ms == ms,
                )
            })
            .collect();
        ui.segmented(x, 230.0 + dy, cw, &think);
        ui.text("Stockfish threads", x, 288.0 + dy, label);
        let threads: Vec<(String, Target, bool)> = THREAD_CHOICES
            .iter()
            .filter(|&&t| t == 0 || t <= s.cpus)
            .map(|&t| {
                (
                    if t == 0 {
                        format!("Auto ({})", s.auto_threads)
                    } else {
                        t.to_string()
                    },
                    Target::Act(PanelAction::Setting(Setting::Threads(t))),
                    s.threads == t,
                )
            })
            .collect();
        ui.segmented(x, 298.0 + dy, cw, &threads);
        ui.text("Stockfish memory", x, 356.0 + dy, label);
        let memory_now = if s.hash_mb == 0 {
            s.auto_hash_mb
        } else {
            s.hash_mb
        };
        let memory: Vec<(String, Target, bool)> = MEMORY_CHOICES
            .iter()
            .map(|&m| {
                (
                    memory_label(m),
                    Target::Act(PanelAction::Setting(Setting::HashMb(m))),
                    memory_now == m,
                )
            })
            .collect();
        ui.segmented(x, 366.0 + dy, cw, &memory);
        let note = Style::new(12.0, false, c.dim);
        ui.text(
            "Below 1320 Elo the level is approximate: weaker",
            x,
            430.0 + dy,
            note,
        );
        ui.text(
            "levels pick a worse move more often on purpose.",
            x,
            448.0 + dy,
            note,
        );
    }

    fn draw_colours_tab(&self, ui: &mut Ui, dy: f32) {
        let w = WIDTH;
        let c = ui.c;
        let x = 20.0;
        let cw = w - 40.0;
        let label = Style::new(14.5, true, c.text);
        let current = self.settings.colors;
        ui.text("Themes", x, 128.0 + dy, label);
        let chip_w = (cw - 3.0 * 8.0) / 4.0;
        for (i, (name, colors)) in THEMES.iter().enumerate() {
            let (col, row) = (i % 4, i / 4);
            let area = Area::new(
                x + col as f32 * (chip_w + 8.0),
                138.0 + dy + row as f32 * 54.0,
                chip_w,
                46.0,
            );
            let target = Target::Act(PanelAction::Setting(Setting::Colors(*colors)));
            ui.fill(area, 10.0, colors.background);
            ui.fill(
                Area::new(area.x + 6.0, area.y + 6.0, area.w - 12.0, 12.0),
                4.0,
                colors.buttons,
            );
            ui.circle(area.x + area.w - 14.0, area.y + 12.0, 4.5, colors.highlight);
            ui.text(
                name,
                area.x + 7.0,
                area.y + 38.0,
                Style::new(11.5, true, colors.text),
            );
            if current == *colors {
                ui.frame(area, 10.0, c.accent, 2.5);
            } else if ui.hovered(target) {
                ui.frame(area, 10.0, c.dim, 1.5);
            } else {
                ui.frame(area, 10.0, c.line, 1.0);
            }
            ui.targets.push((area, target));
        }
        ui.text("Change one part", x, 268.0 + dy, label);
        let parts: Vec<(String, Target, bool)> = PARTS
            .iter()
            .map(|(part, name)| (name.to_string(), Target::Part(*part), self.part == *part))
            .collect();
        ui.segmented(x, 278.0 + dy, cw, &parts);
        let swatch = 30.0;
        let gap = (cw - 8.0 * swatch) / 7.0;
        let chosen = current.get(self.part);
        for (i, color) in PALETTE.iter().enumerate() {
            let (col, row) = (i % 8, i / 8);
            let sx = x + col as f32 * (swatch + gap);
            let sy = 326.0 + dy + row as f32 * 40.0;
            let area = Area::new(sx, sy, swatch, swatch);
            let target = Target::Act(PanelAction::Setting(Setting::Colors(
                current.with(self.part, *color),
            )));
            ui.fill(area, 8.0, *color);
            if chosen == *color {
                ui.frame(
                    Area::new(sx - 3.5, sy - 3.5, swatch + 7.0, swatch + 7.0),
                    10.0,
                    c.text,
                    2.5,
                );
            } else if ui.hovered(target) {
                ui.frame(
                    Area::new(sx - 3.0, sy - 3.0, swatch + 6.0, swatch + 6.0),
                    10.0,
                    c.dim,
                    1.5,
                );
            } else {
                ui.frame(area, 8.0, c.line, 1.0);
            }
            ui.targets.push((area, target));
        }
        ui.text(
            "Pick a theme, then change any part you like.",
            x,
            500.0 + dy,
            Style::new(12.0, false, c.dim),
        );
    }

    fn draw_panel_tab(&self, ui: &mut Ui, dy: f32) {
        let w = WIDTH;
        let c = ui.c;
        let x = 20.0;
        let cw = w - 40.0;
        let s = &self.settings;
        ui.toggle(
            x,
            122.0 + dy,
            cw,
            "Show the score badge",
            s.badge,
            Target::Act(PanelAction::Setting(Setting::Badge(!s.badge))),
        );
        ui.toggle(
            x,
            164.0 + dy,
            cw,
            "Start folded",
            s.start_folded,
            Target::Act(PanelAction::Setting(Setting::StartFolded(!s.start_folded))),
        );
        let home = Area::new(x, 214.0 + dy, cw, 40.0);
        let target = Target::Act(PanelAction::Setting(Setting::Place {
            position: HOME_POSITION,
            right: true,
            bottom: false,
        }));
        ui.fill(
            home,
            11.0,
            if ui.hovered(target) { c.hover } else { c.card },
        );
        ui.text(
            "Put the panel back in the top right",
            home.x + home.w / 2.0,
            home.y + 26.0,
            Style::new(14.0, true, c.text).align(Align::Center),
        );
        ui.targets.push((home, target));
        let note = Style::new(12.5, false, c.dim);
        ui.text("To move the panel, hold an empty spot", x, 284.0 + dy, note);
        ui.text(
            "(or the folded button) and drag it anywhere.",
            x,
            302.0 + dy,
            note,
        );
        let quit = Area::new(x, 420.0 + dy, cw, 40.0);
        let target = Target::Act(PanelAction::Command(Command::Quit));
        ui.fill(
            quit,
            11.0,
            if ui.hovered(target) { c.hover } else { c.card },
        );
        ui.frame(quit, 11.0, RED, 1.5);
        ui.text(
            "Quit chess-helper",
            quit.x + quit.w / 2.0,
            quit.y + 26.0,
            Style::new(14.5, true, RED).align(Align::Center),
        );
        ui.targets.push((quit, target));
        ui.text(
            "Saved in ~/.config/chess-helper/config.toml",
            w / 2.0,
            500.0 + dy,
            Style::new(11.5, false, c.dim).align(Align::Center),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            start_folded: true,
            lines: 1,
            arrows: false,
            hint_level: HintLevel::Full,
            position: HOME_POSITION,
            right: true,
            bottom: false,
        }
    }

    fn center_of(panel: &Panel, target: Target) -> (f64, f64) {
        let (area, _) = panel
            .targets
            .iter()
            .find(|(_, t)| *t == target)
            .unwrap_or_else(|| panic!("no {target:?} on the {:?} view", panel.view));
        (
            (area.x + area.w / 2.0) as f64,
            (area.y + area.h / 2.0) as f64,
        )
    }

    fn click(panel: &mut Panel, target: Target) -> Option<PanelAction> {
        panel.render(1.0);
        let (x, y) = center_of(panel, target);
        panel.press(x, y);
        panel.release(x, y)
    }

    fn settings_panel(tab: Tab) -> Panel {
        let mut panel = Panel::new(settings(), PanelStatus::starting(Side::White));
        panel.view = View::Settings;
        panel.tab = tab;
        panel
    }

    #[test]
    fn opens_and_folds() {
        let mut panel = Panel::new(settings(), PanelStatus::starting(Side::White));
        assert_eq!(panel.view, View::Folded);
        assert_eq!(click(&mut panel, Target::Open), None);
        assert_eq!(panel.view, View::Open);
        assert_eq!(panel.size(), (380, 550));
        assert_eq!(click(&mut panel, Target::Fold), None);
        assert_eq!(panel.view, View::Folded);
        assert_eq!(panel.size(), (380, 224));
    }

    #[test]
    fn tabs_switch_pages_like_a_browser() {
        let mut panel = Panel::new(settings(), PanelStatus::starting(Side::White));
        panel.view = View::Open;
        for page in [Page::Analysis, Page::Coach, Page::Play] {
            assert_eq!(click(&mut panel, Target::Page(page)), None);
            assert_eq!(panel.page, page);
            assert_eq!(panel.size(), (380, 550));
        }
        click(&mut panel, Target::ShowSettings);
        assert_eq!(panel.view, View::Settings);
        click(&mut panel, Target::Page(Page::Coach));
        assert_eq!(panel.view, View::Open);
        assert_eq!(panel.page, Page::Coach);
    }

    #[test]
    fn play_page_has_lines_copy_and_arrows() {
        let mut panel = Panel::new(settings(), PanelStatus::starting(Side::White));
        panel.view = View::Open;
        let lines = Target::Act(PanelAction::Setting(Setting::Lines(2)));
        assert_eq!(
            click(&mut panel, lines),
            Some(PanelAction::Setting(Setting::Lines(2)))
        );
        assert_eq!(panel.settings.lines, 2);
        assert_eq!(panel.size(), (380, 590));
        let copy = Target::Act(PanelAction::Command(Command::CopyFen));
        assert_eq!(
            click(&mut panel, copy),
            Some(PanelAction::Command(Command::CopyFen))
        );
        let arrows = Target::Act(PanelAction::Setting(Setting::Arrows(true)));
        assert_eq!(
            click(&mut panel, arrows),
            Some(PanelAction::Setting(Setting::Arrows(true)))
        );
        assert!(panel.settings.arrows);
        panel.settings.lines = 3;
        let back_to_one = Target::Act(PanelAction::Setting(Setting::Lines(1)));
        assert_eq!(
            click(&mut panel, back_to_one),
            Some(PanelAction::Setting(Setting::Lines(1)))
        );
    }

    #[test]
    fn coach_page_sets_hint_level_and_threats() {
        let mut panel = Panel::new(settings(), PanelStatus::starting(Side::White));
        panel.view = View::Open;
        panel.page = Page::Coach;
        let square = Target::Act(PanelAction::Setting(Setting::Hints(HintLevel::Square)));
        assert_eq!(
            click(&mut panel, square),
            Some(PanelAction::Setting(Setting::Hints(HintLevel::Square)))
        );
        assert_eq!(panel.settings.hint_level, HintLevel::Square);
        let off = Target::Act(PanelAction::Setting(Setting::Hints(HintLevel::Off)));
        click(&mut panel, off);
        assert_eq!(panel.settings.hint_level, HintLevel::Square);
        let threat = Target::Act(PanelAction::Command(Command::Threat));
        assert_eq!(
            click(&mut panel, threat),
            Some(PanelAction::Command(Command::Threat))
        );
        assert_eq!(click(&mut panel, Target::Why), None);
        assert!(panel.why);
    }

    #[test]
    fn folded_view_has_the_main_buttons() {
        let mut panel = Panel::new(settings(), PanelStatus::starting(Side::White));
        for command in [
            Command::Stop,
            Command::Toggle,
            Command::Resync,
            Command::Flip,
        ] {
            let target = Target::Act(PanelAction::Command(command));
            assert_eq!(
                click(&mut panel, target),
                Some(PanelAction::Command(command))
            );
            assert_eq!(panel.view, View::Folded);
        }
        click(&mut panel, Target::ShowSettings);
        assert_eq!(panel.view, View::Settings);
        assert_eq!(count_label(12_400_000), "12.4M");
        assert_eq!(count_label(512_000), "512k");
        assert_eq!(count_label(950), "950");
        assert_eq!(hash_label(3), "0.3%");
        assert_eq!(hash_label(340), "34%");
    }

    #[test]
    fn buttons_send_commands() {
        let mut panel = Panel::new(settings(), PanelStatus::starting(Side::White));
        panel.view = View::Open;
        for command in [
            Command::Stop,
            Command::Toggle,
            Command::Resync,
            Command::Flip,
            Command::Calibrate,
        ] {
            let target = Target::Act(PanelAction::Command(command));
            assert_eq!(
                click(&mut panel, target),
                Some(PanelAction::Command(command))
            );
        }
        let mut stopped = PanelStatus::starting(Side::White);
        stopped.watching = false;
        panel.set_status(stopped);
        let start = Target::Act(PanelAction::Command(Command::Start));
        assert_eq!(
            click(&mut panel, start),
            Some(PanelAction::Command(Command::Start))
        );
    }

    #[test]
    fn empty_spots_and_the_folded_button_can_be_dragged() {
        let mut panel = Panel::new(settings(), PanelStatus::starting(Side::White));
        panel.render(1.0);
        assert_eq!(panel.press(30.0, 24.0), Press::Handle);
        panel.cancel_press();
        panel.view = View::Open;
        panel.render(1.0);
        assert_eq!(panel.press(200.0, 186.0), Press::Handle);
        panel.cancel_press();
        assert_eq!(panel.press(320.0 - 40.0, 2.0), Press::Handle);
        panel.cancel_press();
        let (x, y) = center_of(&panel, Target::Act(PanelAction::Command(Command::Resync)));
        assert_eq!(panel.press(x, y), Press::Button);
    }

    #[test]
    fn engine_tab_sets_strength_with_the_slider() {
        let mut panel = settings_panel(Tab::Engine);
        panel.render(1.0);
        let track = panel.slider.expect("slider");
        let y = (track.y + track.h / 2.0) as f64;
        assert_eq!(panel.press(track.x as f64, y), Press::Slider);
        assert!(panel.slide((track.x + track.w * (9.0 / ELO_STEPS as f32)) as f64));
        assert_eq!(
            panel.release(0.0, 0.0),
            Some(PanelAction::Setting(Setting::Elo(1500)))
        );
        assert_eq!(panel.settings.elo, 1500);
        panel.press((track.x + track.w) as f64, y);
        assert_eq!(
            panel.release(0.0, 0.0),
            Some(PanelAction::Setting(Setting::Elo(0)))
        );
        assert_eq!(elo_label(0), "Max");
        assert_eq!(elo_label(800), "~800 Elo");
        assert_eq!(elo_label(2000), "2000 Elo");
        let four = Target::Act(PanelAction::Setting(Setting::Threads(4)));
        assert_eq!(
            click(&mut panel, four),
            Some(PanelAction::Setting(Setting::Threads(4)))
        );
        assert_eq!(panel.settings.threads, 4);
    }

    #[test]
    fn colours_tab_applies_themes_and_single_parts() {
        let mut panel = settings_panel(Tab::Colours);
        let rose = THEMES[4].1;
        let target = Target::Act(PanelAction::Setting(Setting::Colors(rose)));
        assert_eq!(
            click(&mut panel, target),
            Some(PanelAction::Setting(Setting::Colors(rose)))
        );
        assert_eq!(panel.settings.colors, rose);
        click(&mut panel, Target::Part(Part::Hints));
        assert_eq!(panel.part, Part::Hints);
        let green = PALETTE[17];
        let target = Target::Act(PanelAction::Setting(Setting::Colors(
            rose.with(Part::Hints, green),
        )));
        click(&mut panel, target);
        assert_eq!(panel.settings.colors.hints, green);
        assert_eq!(panel.settings.colors.background, rose.background);
    }

    #[test]
    fn panel_tab_toggles_and_goes_home() {
        let mut panel = settings_panel(Tab::Panel);
        panel.settings.right = false;
        panel.settings.position = [400, 300];
        let badge = Target::Act(PanelAction::Setting(Setting::Badge(false)));
        assert_eq!(
            click(&mut panel, badge),
            Some(PanelAction::Setting(Setting::Badge(false)))
        );
        assert!(!panel.settings.badge);
        let home = Target::Act(PanelAction::Setting(Setting::Place {
            position: HOME_POSITION,
            right: true,
            bottom: false,
        }));
        click(&mut panel, home);
        assert_eq!(panel.settings.position, HOME_POSITION);
        assert!(panel.settings.right);
        click(&mut panel, Target::Tab(Tab::Engine));
        assert_eq!(panel.tab, Tab::Engine);
        click(&mut panel, Target::Back);
        assert_eq!(panel.view, View::Open);
    }

    #[test]
    fn a_drag_off_a_button_does_not_click() {
        let mut panel = Panel::new(settings(), PanelStatus::starting(Side::White));
        panel.view = View::Open;
        panel.render(1.0);
        let (x, y) = center_of(&panel, Target::Act(PanelAction::Command(Command::Resync)));
        panel.press(x, y);
        assert_eq!(panel.release(x, y + 60.0), None);
    }

    #[test]
    fn memory_choices_and_default_colours() {
        let mut panel = settings_panel(Tab::Engine);
        panel.render(1.0);
        let one_gb = Target::Act(PanelAction::Setting(Setting::HashMb(1024)));
        let two_gb = Target::Act(PanelAction::Setting(Setting::HashMb(2048)));
        assert!(panel.targets.iter().any(|(_, t)| *t == one_gb));
        assert_eq!(
            click(&mut panel, two_gb),
            Some(PanelAction::Setting(Setting::HashMb(2048)))
        );
        assert_eq!(memory_label(2048), "2 GB");
        let defaults = crate::config::PanelConfig::default();
        let mono = THEMES
            .iter()
            .find(|(name, _)| *name == "Mono")
            .expect("mono")
            .1;
        assert_eq!(defaults.background, mono.background);
        assert_eq!(defaults.buttons, mono.buttons);
        assert_eq!(defaults.highlight, mono.highlight);
        assert_eq!(defaults.text, mono.text);
        assert_eq!(crate::config::OverlayConfig::default().color, mono.hints);
    }

    #[test]
    fn eval_bar_slides_to_the_new_score() {
        let mut panel = Panel::new(settings(), PanelStatus::starting(Side::White));
        assert!(!panel.animating());
        let mut status = PanelStatus::starting(Side::White);
        status.eval = Some(0.9);
        panel.set_status(status);
        assert!(panel.animating());
        let mut frames = 0;
        while panel.animate() {
            frames += 1;
            assert!(frames < 100);
        }
        assert_eq!(panel.shown_eval, 0.9);
        assert!(frames > 5);
        panel.view = View::Open;
        assert!(panel.render(1.0).is_some());
    }

    #[test]
    fn readable_text_on_any_accent() {
        let light = shades(&THEMES[7].1);
        assert_eq!(light.on_accent, INK);
        let dark = shades(&THEMES[2].1.with(Part::Highlight, [30, 58, 138]));
        assert_eq!(dark.on_accent, WHITE);
    }

    #[test]
    fn long_messages_are_wrapped_and_shortened() {
        let mut status = PanelStatus::starting(Side::White);
        status.notice = Some(
            "Board found; show the start position to learn pieces, then press Calibrate again because this message is far too long".to_string(),
        );
        status.label = Some("+0.4".to_string());
        status.my_turn = true;
        let mut panel = Panel::new(settings(), status);
        panel.view = View::Open;
        assert!(panel.render(1.0).is_some());
        let ui = Ui {
            pixmap: Pixmap::new(10, 10).expect("pixmap"),
            scale: 1.0,
            bold: panel.bold.as_ref(),
            regular: panel.regular.as_ref(),
            hover: None,
            targets: Vec::new(),
            c: shades(&THEMES[0].1),
        };
        let style = Style::new(13.0, false, WHITE);
        let (first, second) = ui.wrap(
            "one two three four five six seven eight nine ten",
            style,
            60.0,
        );
        if ui.regular.is_some() {
            assert!(ui.width_of(&first, style) <= 60.0);
            let second = second.expect("a second line");
            assert!(ui.width_of(&second, style) <= 60.0);
            assert_eq!(ui.fit("abcdefghijklmnopqrstuvwxyz", style, 1.0), "…");
        }
    }

    fn busy_status() -> PanelStatus {
        let mut status = PanelStatus::starting(Side::Black);
        status.label = Some("+1.35".to_string());
        status.best = Some("Nf3".to_string());
        status.depth = Some(18);
        status.my_turn = true;
        status.opening = Some("Ruy Lopez: Berlin Defense, C65".to_string());
        status.lines = vec![
            TopLine {
                score: "+1.4".to_string(),
                moves: "Re1 Nd6 Bf1 Kc8 h3".to_string(),
            };
            3
        ];
        status.wdl = Some([460, 410, 130]);
        status.graph = vec![0.5, 0.55, 0.48, 0.6, 0.72];
        status.stats = Some(Stats {
            depth: 24,
            seldepth: 31,
            nodes: 12_400_000,
            nps: 1_800_000,
            hashfull: 340,
            wdl: None,
        });
        status.review = Some(MoveReview {
            text: "14. Bxe5?!".to_string(),
            class: Some(Class::Inaccuracy),
            eval: Some("-0.8".to_string()),
            summary: "Better was Nd4, keeping the bishop pair".to_string(),
            best_line: Some("Nd4 Bd7 c3 (+0.1)".to_string()),
            played_line: Some("Bxe5 Nxe5 Nxe5 (-0.8)".to_string()),
        });
        status.threat = ThreatInfo::Move("Qxf7+".to_string());
        status.accuracy = [Some(87.0), Some(79.0)];
        status
    }

    #[test]
    fn renders_every_view_and_tab_at_any_scale() {
        for status in [PanelStatus::starting(Side::Black), busy_status()] {
            let mut panel = Panel::new(settings(), status);
            panel.why = true;
            render_all(&mut panel);
        }
    }

    fn render_all(panel: &mut Panel) {
        for (view, page, tab) in [
            (View::Folded, Page::Play, Tab::Engine),
            (View::Open, Page::Play, Tab::Engine),
            (View::Open, Page::Analysis, Tab::Engine),
            (View::Open, Page::Coach, Tab::Engine),
            (View::Settings, Page::Play, Tab::Engine),
            (View::Settings, Page::Play, Tab::Colours),
            (View::Settings, Page::Play, Tab::Panel),
        ] {
            panel.view = view;
            panel.page = page;
            panel.tab = tab;
            for (_, colors) in THEMES {
                panel.settings.colors = colors;
                for scale in [1.0, 2.0] {
                    let pixmap = panel.render(scale).expect("pixmap");
                    let (w, h) = panel.size();
                    assert_eq!(pixmap.width(), (w as f32 * scale) as u32);
                    assert_eq!(pixmap.height(), (h as f32 * scale) as u32);
                    assert!(pixmap.pixels().iter().any(|p| p.alpha() == 255));
                }
            }
        }
    }
}
