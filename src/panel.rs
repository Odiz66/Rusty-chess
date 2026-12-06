use crate::config::{Config, Corner, EngineConfig, Side};
use crate::ipc::Command;
use crate::overlay::{load_font, rounded_rect, solid};
use ab_glyph::{Font, FontArc, GlyphId, PxScale, ScaleFont, point};
use tiny_skia::{FillRule, LineCap, LineJoin, PathBuilder, Pixmap, Stroke, Transform};

const BG: [u8; 3] = [30, 31, 38];
const CARD: [u8; 3] = [42, 44, 54];
const HOVER: [u8; 3] = [54, 57, 70];
const LINE: [u8; 3] = [60, 63, 76];
const TEXT: [u8; 3] = [232, 234, 240];
const DIM: [u8; 3] = [150, 154, 170];
const ACCENT: [u8; 3] = [88, 166, 255];
const ACCENT_HOVER: [u8; 3] = [116, 182, 255];
const GREEN: [u8; 3] = [80, 200, 120];
const ORANGE: [u8; 3] = [255, 170, 60];
const RED: [u8; 3] = [235, 80, 80];

pub const HINT_COLORS: [[u8; 3]; 5] = [
    [55, 57, 66],
    [88, 166, 255],
    [80, 200, 120],
    [255, 170, 60],
    [235, 80, 80],
];

const THINK_TIMES: [u64; 4] = [250, 500, 1000, 2000];

const THREAD_CHOICES: [u32; 4] = [0, 8, 4, 2];

const MEMORY_CHOICES: [u32; 3] = [0, 512, 256];

const WIDTH: f32 = 360.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Good,
    Busy,
    Bad,
    Off,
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
    pub best: Option<String>,
    pub board: Option<u32>,
    pub engine: String,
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
            best: None,
            board: None,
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
    Color([u8; 3]),
    Corner(Corner),
    Badge(bool),
    StartFolded(bool),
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

#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Open,
    Fold,
    ShowSettings,
    Back,
    Act(PanelAction),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelSettings {
    pub think_ms: u64,
    pub threads: u32,
    pub hash_mb: u32,
    pub auto_threads: u32,
    pub auto_hash_mb: u32,
    pub cpus: u32,
    pub color: [u8; 3],
    pub corner: Corner,
    pub badge: bool,
    pub start_folded: bool,
}

impl PanelSettings {
    pub fn from_config(config: &Config) -> PanelSettings {
        let auto = EngineConfig {
            threads: 0,
            hash_mb: 0,
            ..config.engine.clone()
        };
        PanelSettings {
            think_ms: config.engine.think_ms,
            threads: config.engine.threads,
            hash_mb: config.engine.hash_mb,
            auto_threads: auto.effective_threads(),
            auto_hash_mb: auto.effective_hash_mb(),
            cpus: std::thread::available_parallelism()
                .map(|n| n.get() as u32)
                .unwrap_or(2),
            color: config.overlay.color,
            corner: config.panel.corner,
            badge: config.overlay.badge,
            start_folded: config.panel.start_folded,
        }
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
}

struct Ui<'a> {
    pixmap: Pixmap,
    scale: f32,
    bold: Option<&'a FontArc>,
    regular: Option<&'a FontArc>,
    hover: Option<Target>,
    targets: Vec<(Area, Target)>,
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
    fn path_fill(&mut self, pb: PathBuilder, color: [u8; 3]) {
        if let Some(path) = pb.finish() {
            self.pixmap.fill_path(
                &path,
                &solid([color[0], color[1], color[2], 255]),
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
                &solid([color[0], color[1], color[2], 255]),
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
                &solid([color[0], color[1], color[2], 255]),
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
                &solid([color[0], color[1], color[2], 255]),
                &stroke,
                Transform::from_scale(self.scale, self.scale),
                None,
            );
        }
    }

    fn circle(&mut self, cx: f32, cy: f32, r: f32, color: [u8; 3]) {
        if let Some(pb) = PathBuilder::from_circle(cx, cy, r).map(|p| {
            let mut b = PathBuilder::new();
            b.push_path(&p);
            b
        }) {
            self.path_fill(pb, color);
        }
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

    fn width_of(&self, text: &str, style: Style) -> f32 {
        let font = if style.bold { self.bold } else { self.regular };
        font.or(self.bold)
            .map_or(0.0, |f| text_width(f, text, style.px))
    }

    fn text(&mut self, text: &str, x: f32, baseline: f32, style: Style) {
        let Some(font) = (if style.bold { self.bold } else { self.regular }).or(self.bold) else {
            return;
        };
        let width = text_width(font, text, style.px);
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
        }
    }

    fn logo(&mut self, cx: f32, cy: f32) {
        self.circle(cx, cy, 14.0, ACCENT);
        let knight = self.bold.is_some_and(|f| {
            f.glyph_id('♞').0 != 0 && f.outline_glyph(f.glyph_id('♞').with_scale(18.0)).is_some()
        });
        let (text, px) = if knight { ("♞", 19.0) } else { ("R", 16.0) };
        self.text(
            text,
            cx,
            cy + px * 0.36,
            Style::new(px, true, TEXT).align(Align::Center),
        );
    }

    fn icon_button(&mut self, area: Area, icon: Icon, target: Target) {
        if self.hovered(target) {
            self.fill(area, 10.0, HOVER);
        }
        self.icon(icon, area.x + area.w / 2.0, area.y + area.h / 2.0, DIM);
        self.targets.push((area, target));
    }

    fn button(&mut self, area: Area, label: &str, icon: Icon, target: Target, active: bool) {
        let hover = self.hovered(target);
        let fill = match (active, hover) {
            (true, true) => ACCENT_HOVER,
            (true, false) => ACCENT,
            (false, true) => HOVER,
            (false, false) => CARD,
        };
        self.fill(area, 12.0, fill);
        self.icon(icon, area.x + 26.0, area.y + area.h / 2.0, TEXT);
        self.text(
            label,
            area.x + 46.0,
            area.y + area.h / 2.0 + 6.0,
            Style::new(15.5, true, TEXT),
        );
        self.targets.push((area, target));
    }

    fn segmented(&mut self, x: f32, y: f32, w: f32, options: &[(String, Target, bool)]) {
        let n = options.len().max(1) as f32;
        let sw = w / n;
        for (i, (label, target, selected)) in options.iter().enumerate() {
            let area = Area::new(x + i as f32 * sw + 2.0, y, sw - 4.0, 32.0);
            let fill = match (*selected, self.hovered(*target)) {
                (true, _) => ACCENT,
                (false, true) => HOVER,
                (false, false) => CARD,
            };
            self.fill(area, 9.0, fill);
            self.text(
                label,
                area.x + area.w / 2.0,
                area.y + 21.0,
                Style::new(13.0, *selected, TEXT).align(Align::Center),
            );
            self.targets.push((area, *target));
        }
    }

    fn toggle(&mut self, x: f32, y: f32, w: f32, label: &str, on: bool, target: Target) {
        let row = Area::new(x, y, w, 30.0);
        if self.hovered(target) {
            self.fill(Area::new(x - 8.0, y - 3.0, w + 16.0, 36.0), 9.0, HOVER);
        }
        self.text(label, x, y + 20.0, Style::new(14.5, true, TEXT));
        let tx = x + w - 52.0;
        self.fill(
            Area::new(tx, y + 1.0, 52.0, 28.0),
            14.0,
            if on { ACCENT } else { LINE },
        );
        let knob = if on { tx + 38.0 } else { tx + 14.0 };
        self.circle(knob, y + 15.0, 11.0, TEXT);
        self.targets.push((row, target));
    }
}

pub struct Panel {
    pub view: View,
    pub status: PanelStatus,
    pub settings: PanelSettings,
    bold: Option<FontArc>,
    regular: Option<FontArc>,
    targets: Vec<(Area, Target)>,
    hover: Option<Target>,
    pressed: Option<Target>,
}

pub fn memory_label(mb: u32) -> String {
    if mb >= 1024 && mb.is_multiple_of(1024) {
        format!("{} GB", mb / 1024)
    } else {
        format!("{mb} MB")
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

impl Panel {
    pub fn new(settings: PanelSettings, status: PanelStatus) -> Panel {
        Panel {
            view: if settings.start_folded {
                View::Folded
            } else {
                View::Open
            },
            status,
            settings,
            bold: load_font("sans-serif:bold"),
            regular: load_font("sans-serif"),
            targets: Vec::new(),
            hover: None,
            pressed: None,
        }
    }

    pub fn size(&self) -> (u32, u32) {
        match self.view {
            View::Folded => (172, 48),
            View::Open => (WIDTH as u32, 430),
            View::Settings => (WIDTH as u32, 578),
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
        self.hover.is_some()
    }

    pub fn leave(&mut self) -> bool {
        self.pressed = None;
        self.hover.take().is_some()
    }

    pub fn press(&mut self, x: f64, y: f64) {
        self.pressed = self.target_at(x, y);
    }

    pub fn release(&mut self, x: f64, y: f64) -> Option<PanelAction> {
        let pressed = self.pressed.take();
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
            Target::Act(action) => {
                if let PanelAction::Setting(setting) = action {
                    self.apply(setting);
                }
                Some(action)
            }
        }
    }

    fn apply(&mut self, setting: Setting) {
        let s = &mut self.settings;
        match setting {
            Setting::ThinkMs(v) => s.think_ms = v,
            Setting::Threads(v) => s.threads = v,
            Setting::HashMb(v) => s.hash_mb = v,
            Setting::Color(v) => s.color = v,
            Setting::Corner(v) => s.corner = v,
            Setting::Badge(v) => s.badge = v,
            Setting::StartFolded(v) => s.start_folded = v,
        }
    }

    pub fn render(&mut self, scale: f32) -> Option<Pixmap> {
        let (w, h) = self.size();
        let pixmap = Pixmap::new(
            (w as f32 * scale).ceil() as u32,
            (h as f32 * scale).ceil() as u32,
        )?;
        let mut ui = Ui {
            pixmap,
            scale,
            bold: self.bold.as_ref(),
            regular: self.regular.as_ref(),
            hover: self.hover,
            targets: Vec::new(),
        };
        let full = Area::new(1.0, 1.0, w as f32 - 2.0, h as f32 - 2.0);
        let radius = if self.view == View::Folded {
            23.0
        } else {
            18.0
        };
        ui.fill(full, radius, BG);
        ui.frame(full, radius, LINE, 1.5);
        match self.view {
            View::Folded => self.draw_folded(&mut ui, w as f32),
            View::Open => self.draw_open(&mut ui),
            View::Settings => self.draw_settings(&mut ui),
        }
        self.targets = ui.targets;
        Some(ui.pixmap)
    }

    fn health_color(&self) -> [u8; 3] {
        match self.status.health {
            Health::Good => GREEN,
            Health::Busy => ORANGE,
            Health::Bad => RED,
            Health::Off => DIM,
        }
    }

    fn draw_folded(&self, ui: &mut Ui, w: f32) {
        let all = Area::new(0.0, 0.0, w, 48.0);
        if ui.hovered(Target::Open) {
            ui.fill(Area::new(1.0, 1.0, w - 2.0, 46.0), 23.0, HOVER);
        }
        ui.logo(25.0, 24.0);
        ui.circle(53.0, 24.0, 5.0, self.health_color());
        let short = match (&self.status.label, self.status.health) {
            (Some(label), _) if self.status.my_turn => label.clone(),
            (_, Health::Off) => "Stopped".to_string(),
            (_, Health::Bad) => "Lost sync".to_string(),
            (_, Health::Busy) => "Looking".to_string(),
            (_, Health::Good) => "Ready".to_string(),
        };
        ui.text(&short, 65.0, 30.5, Style::new(17.0, true, TEXT));
        ui.icon(Icon::Down, w - 24.0, 24.0, DIM);
        ui.targets.push((all, Target::Open));
    }

    fn header(&self, ui: &mut Ui, title: &str) {
        ui.logo(32.0, 32.0);
        ui.text(title, 56.0, 38.5, Style::new(19.0, true, TEXT));
    }

    fn draw_open(&self, ui: &mut Ui) {
        let w = WIDTH;
        self.header(ui, "Rusty-chess");
        ui.icon_button(
            Area::new(w - 88.0, 14.0, 36.0, 36.0),
            Icon::Gear,
            Target::ShowSettings,
        );
        ui.icon_button(
            Area::new(w - 48.0, 14.0, 36.0, 36.0),
            Icon::Up,
            Target::Fold,
        );
        let card = Area::new(16.0, 62.0, w - 32.0, 92.0);
        ui.fill(card, 14.0, CARD);
        ui.circle(34.0, 83.0, 6.0, self.health_color());
        ui.text(&self.status.state, 48.0, 89.0, Style::new(15.0, true, TEXT));
        let shows_score = self.status.label.is_some() && self.status.my_turn;
        let max_line = if shows_score { w - 140.0 } else { w - 64.0 };
        let small = Style::new(13.0, false, DIM);
        if let Some(notice) = &self.status.notice {
            let style = Style::new(13.0, false, ACCENT);
            let (first, second) = ui.wrap(notice, style, max_line);
            ui.text(&first, 32.0, 114.0, style);
            if let Some(second) = second {
                ui.text(&second, 32.0, 138.0, style);
            }
        } else {
            let line = if !self.status.watching {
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
            let line = ui.fit(&line, small, max_line);
            ui.text(&line, 32.0, 114.0, small);
            if let Some(best) = &self.status.best
                && self.status.my_turn
            {
                let best = ui.fit(&format!("Best: {best}"), small, max_line);
                ui.text(&best, 32.0, 138.0, small);
            }
        }
        if let Some(label) = &self.status.label
            && shows_score
        {
            ui.text(
                label,
                w - 32.0,
                124.0,
                Style::new(30.0, true, TEXT).align(Align::Right),
            );
        }
        let bw = (w - 32.0 - 10.0) / 2.0;
        let bh = 50.0;
        let x0 = 16.0;
        let x1 = 16.0 + bw + 10.0;
        let row = |r: f32| 170.0 + r * (bh + 10.0);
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
        ui.button(
            Area::new(x1, row(2.0), bw, bh),
            "Settings",
            Icon::Gear,
            Target::ShowSettings,
            false,
        );
        let small = Style::new(12.5, false, DIM);
        let board = match self.status.board {
            Some(px) => format!("Board: {px} px"),
            None => "Board: not found yet".to_string(),
        };
        ui.text(&board, 18.0, 370.0, small);
        ui.text(
            &format!("Stockfish: {}", self.status.engine),
            18.0,
            390.0,
            small,
        );
        ui.text("Hotkeys: SUPER + 6 to 0", 18.0, 410.0, small);
    }

    fn draw_settings(&self, ui: &mut Ui) {
        let w = WIDTH;
        ui.icon_button(Area::new(12.0, 14.0, 36.0, 36.0), Icon::Back, Target::Back);
        ui.text("Settings", 56.0, 38.5, Style::new(19.0, true, TEXT));
        let x = 20.0;
        let cw = w - 40.0;
        let label = Style::new(14.5, true, TEXT);
        let s = &self.settings;
        ui.text("Think time", x, 82.0, label);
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
        ui.segmented(x, 92.0, cw, &think);
        ui.text("Stockfish threads", x, 150.0, label);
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
        ui.segmented(x, 160.0, cw, &threads);
        ui.text("Stockfish memory", x, 218.0, label);
        let memory: Vec<(String, Target, bool)> = MEMORY_CHOICES
            .iter()
            .map(|&m| {
                (
                    if m == 0 {
                        format!("Auto ({})", memory_label(s.auto_hash_mb))
                    } else {
                        memory_label(m)
                    },
                    Target::Act(PanelAction::Setting(Setting::HashMb(m))),
                    s.hash_mb == m,
                )
            })
            .collect();
        ui.segmented(x, 228.0, cw, &memory);
        ui.text("Hint colour", x, 286.0, label);
        for (i, color) in HINT_COLORS.iter().enumerate() {
            let cx = x + 18.0 + i as f32 * 46.0;
            let cy = 314.0;
            let target = Target::Act(PanelAction::Setting(Setting::Color(*color)));
            if s.color == *color {
                ui.ring(cx, cy, 17.5, TEXT, 2.5);
            } else if ui.hovered(target) {
                ui.ring(cx, cy, 17.5, DIM, 2.0);
            }
            ui.circle(cx, cy, 14.0, *color);
            ui.targets
                .push((Area::new(cx - 18.0, cy - 18.0, 36.0, 36.0), target));
        }
        ui.text("Panel corner", x, 362.0, label);
        let corners = vec![
            (
                "Top right".to_string(),
                Target::Act(PanelAction::Setting(Setting::Corner(Corner::TopRight))),
                s.corner == Corner::TopRight,
            ),
            (
                "Bottom right".to_string(),
                Target::Act(PanelAction::Setting(Setting::Corner(Corner::BottomRight))),
                s.corner == Corner::BottomRight,
            ),
        ];
        ui.segmented(x, 372.0, cw, &corners);
        ui.toggle(
            x,
            420.0,
            cw,
            "Show the score badge",
            s.badge,
            Target::Act(PanelAction::Setting(Setting::Badge(!s.badge))),
        );
        ui.toggle(
            x,
            460.0,
            cw,
            "Start folded",
            s.start_folded,
            Target::Act(PanelAction::Setting(Setting::StartFolded(!s.start_folded))),
        );
        let quit = Area::new(x, 504.0, cw, 40.0);
        let target = Target::Act(PanelAction::Command(Command::Quit));
        ui.fill(quit, 11.0, if ui.hovered(target) { HOVER } else { CARD });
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
            564.0,
            Style::new(11.5, false, DIM).align(Align::Center),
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
            auto_threads: 14,
            auto_hash_mb: 1024,
            cpus: 16,
            color: HINT_COLORS[0],
            corner: Corner::TopRight,
            badge: true,
            start_folded: true,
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

    #[test]
    fn opens_and_folds() {
        let mut panel = Panel::new(settings(), PanelStatus::starting(Side::White));
        assert_eq!(panel.view, View::Folded);
        assert_eq!(click(&mut panel, Target::Open), None);
        assert_eq!(panel.view, View::Open);
        assert_eq!(panel.size(), (360, 430));
        assert_eq!(click(&mut panel, Target::Fold), None);
        assert_eq!(panel.view, View::Folded);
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
    fn settings_change_and_are_shown() {
        let mut panel = Panel::new(settings(), PanelStatus::starting(Side::White));
        panel.view = View::Open;
        click(&mut panel, Target::ShowSettings);
        assert_eq!(panel.view, View::Settings);
        let four = Target::Act(PanelAction::Setting(Setting::Threads(4)));
        assert_eq!(
            click(&mut panel, four),
            Some(PanelAction::Setting(Setting::Threads(4)))
        );
        assert_eq!(panel.settings.threads, 4);
        let badge = Target::Act(PanelAction::Setting(Setting::Badge(false)));
        assert_eq!(
            click(&mut panel, badge),
            Some(PanelAction::Setting(Setting::Badge(false)))
        );
        assert!(!panel.settings.badge);
        panel.render(1.0);
        assert!(
            panel
                .targets
                .iter()
                .any(|(_, t)| *t == Target::Act(PanelAction::Setting(Setting::Badge(true))))
        );
        let bottom = Target::Act(PanelAction::Setting(Setting::Corner(Corner::BottomRight)));
        click(&mut panel, bottom);
        assert_eq!(panel.settings.corner, Corner::BottomRight);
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
        };
        let style = Style::new(13.0, false, DIM);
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

    #[test]
    fn renders_every_view_at_any_scale() {
        let mut panel = Panel::new(settings(), PanelStatus::starting(Side::Black));
        for view in [View::Folded, View::Open, View::Settings] {
            panel.view = view;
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
