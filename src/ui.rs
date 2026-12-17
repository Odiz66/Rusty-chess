use crate::overlay::{rounded_rect, solid};
use crate::panel::Target;
use ab_glyph::{Font, FontArc, GlyphId, PxScale, ScaleFont, point};
use tiny_skia::{FillRule, LineCap, LineJoin, PathBuilder, Pixmap, Stroke, Transform};

pub(crate) const GREEN: [u8; 3] = [80, 200, 120];

pub(crate) const ORANGE: [u8; 3] = [255, 170, 60];

pub(crate) const RED: [u8; 3] = [235, 80, 80];

pub(crate) const WHITE: [u8; 3] = [255, 255, 255];

pub(crate) const INK: [u8; 3] = [17, 17, 20];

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

pub(crate) const fn theme(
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

pub const THEMES: [(&str, Colors); 10] = [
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
    (
        "Rust",
        theme(
            [17, 16, 20],
            [34, 32, 38],
            [255, 122, 61],
            [242, 240, 238],
            [255, 122, 61],
        ),
    ),
    (
        "Glint",
        theme(
            [20, 17, 32],
            [36, 32, 54],
            [190, 242, 100],
            [240, 240, 248],
            [132, 204, 22],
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

pub(crate) const PARTS: [(Part, &str); 5] = [
    (Part::Background, "Panel"),
    (Part::Buttons, "Buttons"),
    (Part::Highlight, "Accent"),
    (Part::Text, "Text"),
    (Part::Hints, "Hints"),
];

pub(crate) fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    [0, 1, 2].map(|i| (a[i] as f32 * (1.0 - t) + b[i] as f32 * t).round() as u8)
}

pub(crate) fn luminance(c: [u8; 3]) -> f32 {
    (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) / 255.0
}

#[derive(Clone, Copy)]
pub(crate) struct Shades {
    pub(crate) bg: [u8; 3],
    pub(crate) text: [u8; 3],
    pub(crate) dim: [u8; 3],
    pub(crate) accent: [u8; 3],
    pub(crate) accent_hover: [u8; 3],
    pub(crate) on_accent: [u8; 3],
    pub(crate) glass: [u8; 4],
    pub(crate) edge: [u8; 4],
    pub(crate) tile: [u8; 4],
    pub(crate) tile_hover: [u8; 4],
    pub(crate) wash: [u8; 4],
}

pub(crate) fn rgba(c: [u8; 3], alpha: f32) -> [u8; 4] {
    [
        c[0],
        c[1],
        c[2],
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

pub(crate) fn shades(c: &Colors, alpha: f32) -> Shades {
    let light_accent = luminance(c.highlight) > 0.6;
    Shades {
        bg: c.background,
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
        glass: rgba(c.background, alpha),
        edge: rgba(c.text, 0.11),
        tile: rgba(c.text, 0.065),
        tile_hover: rgba(c.text, 0.13),
        wash: rgba(c.highlight, 0.15),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Area {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}

impl Area {
    pub(crate) fn new(x: f32, y: f32, w: f32, h: f32) -> Area {
        Area { x, y, w, h }
    }

    pub(crate) fn contains(&self, x: f64, y: f64) -> bool {
        let (x, y) = (x as f32, y as f32);
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy)]
pub(crate) struct Style {
    pub(crate) px: f32,
    pub(crate) bold: bool,
    pub(crate) mono: bool,
    pub(crate) color: [u8; 3],
    pub(crate) align: Align,
}

impl Style {
    pub(crate) fn new(px: f32, bold: bool, color: [u8; 3]) -> Style {
        Style {
            px,
            bold,
            mono: false,
            color,
            align: Align::Left,
        }
    }

    pub(crate) fn mono(mut self) -> Style {
        self.mono = true;
        self
    }

    pub(crate) fn align(mut self, align: Align) -> Style {
        self.align = align;
        self
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Icon {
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
    Lines,
    Copy,
    Arrow,
    Chart,
    Prompt,
    Close,
    Check,
    Warning,
    Tune,
    Folder,
    External,
    Grid,
    Minimize,
    Previous,
    Next,
    Pause,
    Note,
    Gauge,
}

pub(crate) struct Ui<'a> {
    pub(crate) pixmap: Pixmap,
    pub(crate) scale: f32,
    pub(crate) bold: Option<&'a FontArc>,
    pub(crate) regular: Option<&'a FontArc>,
    pub(crate) mono: Option<&'a FontArc>,
    pub(crate) hover: Option<Target>,
    pub(crate) targets: Vec<(Area, Target)>,
    pub(crate) c: Shades,
}

pub(crate) fn text_width(font: &FontArc, text: &str, px: f32) -> f32 {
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
    pub(crate) fn paint(color: [u8; 3]) -> tiny_skia::Paint<'static> {
        solid([color[0], color[1], color[2], 255])
    }

    pub(crate) fn path_fill(&mut self, pb: PathBuilder, color: [u8; 3]) {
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

    pub(crate) fn path_stroke(&mut self, pb: PathBuilder, color: [u8; 3], width: f32) {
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

    pub(crate) fn fill(&mut self, a: Area, radius: f32, color: [u8; 3]) {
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

    pub(crate) fn frame(&mut self, a: Area, radius: f32, color: [u8; 3], width: f32) {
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

    pub(crate) fn circle(&mut self, cx: f32, cy: f32, r: f32, color: [u8; 3]) {
        let mut pb = PathBuilder::new();
        pb.push_circle(cx, cy, r);
        self.path_fill(pb, color);
    }

    pub(crate) fn ring(&mut self, cx: f32, cy: f32, r: f32, color: [u8; 3], width: f32) {
        let mut pb = PathBuilder::new();
        pb.push_circle(cx, cy, r);
        self.path_stroke(pb, color, width);
    }

    pub(crate) fn line(&mut self, points: &[(f32, f32)], color: [u8; 3], width: f32) {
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

    pub(crate) fn polygon(&mut self, points: &[(f32, f32)], color: [u8; 3]) {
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

    pub(crate) fn font(&self, style: Style) -> Option<&FontArc> {
        if style.mono {
            self.mono.or(self.regular)
        } else if style.bold {
            self.bold.or(self.regular)
        } else {
            self.regular.or(self.bold)
        }
    }

    pub(crate) fn width_of(&self, text: &str, style: Style) -> f32 {
        self.font(style)
            .map_or(0.0, |f| text_width(f, text, style.px))
    }

    pub(crate) fn fit(&self, text: &str, style: Style, max: f32) -> String {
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

    pub(crate) fn wrap(&self, text: &str, style: Style, max: f32) -> (String, Option<String>) {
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

    pub(crate) fn text(&mut self, text: &str, x: f32, baseline: f32, style: Style) {
        let Some(font) = self.font(style).cloned() else {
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

    pub(crate) fn hovered(&self, target: Target) -> bool {
        self.hover == Some(target)
    }

    pub(crate) fn icon(&mut self, icon: Icon, cx: f32, cy: f32, color: [u8; 3]) {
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
            Icon::Chart => {
                self.line(
                    &[
                        (cx - 7.0, cy + 5.0),
                        (cx - 3.0, cy),
                        (cx + 1.0, cy + 2.5),
                        (cx + 7.0, cy - 5.0),
                    ],
                    color,
                    2.0,
                );
                self.line(&[(cx - 7.5, cy + 7.5), (cx + 7.5, cy + 7.5)], color, 1.6);
            }
            Icon::Prompt => {
                self.line(
                    &[(cx - 7.0, cy - 4.0), (cx - 3.0, cy), (cx - 7.0, cy + 4.0)],
                    color,
                    2.0,
                );
                self.line(&[(cx - 1.0, cy + 5.0), (cx + 7.0, cy + 5.0)], color, 2.0);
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
            Icon::Close => {
                self.line(&[(cx - 6.0, cy - 6.0), (cx + 6.0, cy + 6.0)], color, w);
                self.line(&[(cx + 6.0, cy - 6.0), (cx - 6.0, cy + 6.0)], color, w);
            }
            Icon::Check => self.line(
                &[(cx - 7.0, cy), (cx - 2.0, cy + 5.0), (cx + 7.0, cy - 5.0)],
                color,
                w,
            ),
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
            Icon::Tune => {
                for (dy, knob) in [(-6.0, 3.0), (0.0, -4.0), (6.0, 1.0)] {
                    self.line(&[(cx - 8.0, cy + dy), (cx + 8.0, cy + dy)], color, 1.8);
                    self.circle(cx + knob, cy + dy, 2.6, color);
                }
            }
            Icon::Folder => {
                let mut pb = PathBuilder::new();
                pb.move_to(cx - 9.0, cy + 7.0);
                pb.line_to(cx - 9.0, cy - 6.0);
                pb.line_to(cx - 3.0, cy - 6.0);
                pb.line_to(cx - 1.0, cy - 3.5);
                pb.line_to(cx + 9.0, cy - 3.5);
                pb.line_to(cx + 9.0, cy + 7.0);
                pb.close();
                self.path_stroke(pb, color, w);
            }
            Icon::External => {
                self.line(
                    &[
                        (cx + 1.0, cy - 7.0),
                        (cx - 7.0, cy - 7.0),
                        (cx - 7.0, cy + 7.0),
                        (cx + 7.0, cy + 7.0),
                        (cx + 7.0, cy - 1.0),
                    ],
                    color,
                    w,
                );
                self.line(&[(cx - 1.0, cy + 1.0), (cx + 8.0, cy - 8.0)], color, w);
                self.line(
                    &[
                        (cx + 3.0, cy - 8.0),
                        (cx + 8.0, cy - 8.0),
                        (cx + 8.0, cy - 3.0),
                    ],
                    color,
                    w,
                );
            }
            Icon::Grid => {
                for (dx, dy) in [(-1.0, -1.0), (1.0, 1.0)] {
                    self.fill(
                        Area::new(cx + dx * 4.5 - 4.0, cy + dy * 4.5 - 4.0, 8.0, 8.0),
                        1.5,
                        color,
                    );
                }
                self.frame(Area::new(cx - 9.0, cy - 9.0, 18.0, 18.0), 3.0, color, 1.6);
            }
            Icon::Minimize => self.line(&[(cx - 7.0, cy + 4.0), (cx + 7.0, cy + 4.0)], color, w),
            Icon::Previous => {
                self.fill(Area::new(cx - 7.5, cy - 6.5, 2.6, 13.0), 1.0, color);
                self.polygon(
                    &[(cx + 7.0, cy - 6.5), (cx - 3.5, cy), (cx + 7.0, cy + 6.5)],
                    color,
                );
            }
            Icon::Next => {
                self.fill(Area::new(cx + 4.9, cy - 6.5, 2.6, 13.0), 1.0, color);
                self.polygon(
                    &[(cx - 7.0, cy - 6.5), (cx + 3.5, cy), (cx - 7.0, cy + 6.5)],
                    color,
                );
            }
            Icon::Pause => {
                self.fill(Area::new(cx - 5.5, cy - 7.0, 4.0, 14.0), 1.2, color);
                self.fill(Area::new(cx + 1.5, cy - 7.0, 4.0, 14.0), 1.2, color);
            }
            Icon::Note => {
                self.circle(cx - 3.2, cy + 5.2, 3.4, color);
                self.line(&[(cx - 0.2, cy + 5.0), (cx - 0.2, cy - 8.0)], color, 2.0);
                let mut pb = PathBuilder::new();
                pb.move_to(cx - 0.2, cy - 8.0);
                pb.quad_to(cx + 1.5, cy - 4.0, cx + 6.5, cy - 3.0);
                pb.line_to(cx + 6.5, cy - 0.6);
                pb.quad_to(cx + 2.0, cy - 1.6, cx - 0.2, cy - 4.0);
                pb.close();
                self.path_fill(pb, color);
            }
            Icon::Gauge => {
                let arc: Vec<(f32, f32)> = (0..=16)
                    .map(|i| {
                        let a = (200.0 - 220.0 * i as f32 / 16.0).to_radians();
                        (cx + 9.0 * a.cos(), cy + 3.0 - 9.0 * a.sin())
                    })
                    .collect();
                self.line(&arc, color, w);
                self.line(&[(cx, cy + 3.0), (cx + 4.5, cy - 3.5)], color, w);
                self.circle(cx, cy + 3.0, 2.2, color);
            }
        }
    }

    pub(crate) fn icon_sized(&mut self, icon: Icon, cx: f32, cy: f32, size: f32, color: [u8; 3]) {
        let keep = self.scale;
        self.scale = keep * size;
        self.icon(icon, cx / size, cy / size, color);
        self.scale = keep;
    }

    pub(crate) fn heading(&mut self, icon: Icon, text: &str, x: f32, baseline: f32) {
        let accent = self.c.accent;
        self.icon_sized(icon, x + 7.0, baseline - 4.2, 0.72, accent);
        self.caps(text, x + 20.0, baseline);
    }

    pub(crate) fn king(&mut self, cx: f32, cy: f32, k: f32, color: [u8; 3]) {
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

    pub(crate) fn logo(&mut self, cx: f32, cy: f32, r: f32) {
        let accent = self.c.accent;
        let on = self.c.on_accent;
        self.circle(cx, cy, r, accent);
        self.king(cx, cy + 0.6 * r / 14.0, r / 14.0, on);
    }

    pub(crate) fn caps(&mut self, text: &str, x: f32, baseline: f32) {
        let dim = self.c.dim;
        let mut caret = x;
        let style = Style::new(11.5, true, dim);
        for c in text.chars() {
            let letter = c.to_string();
            self.text(&letter, caret, baseline, style);
            caret += self.width_of(&letter, style) + 1.2;
        }
    }
}

impl Ui<'_> {
    pub(crate) fn fill_rgba(&mut self, a: Area, radius: f32, color: [u8; 4]) {
        if let Some(path) = rounded_rect(a.x, a.y, a.w, a.h, radius) {
            self.pixmap.fill_path(
                &path,
                &solid(color),
                FillRule::Winding,
                Transform::from_scale(self.scale, self.scale),
                None,
            );
        }
    }

    pub(crate) fn frame_rgba(&mut self, a: Area, radius: f32, color: [u8; 4], width: f32) {
        if let Some(path) = rounded_rect(a.x, a.y, a.w, a.h, radius) {
            let stroke = Stroke {
                width,
                ..Stroke::default()
            };
            self.pixmap.stroke_path(
                &path,
                &solid(color),
                &stroke,
                Transform::from_scale(self.scale, self.scale),
                None,
            );
        }
    }

    pub(crate) fn glass(&mut self, a: Area, radius: f32) {
        let (glass, edge) = (self.c.glass, self.c.edge);
        self.fill_rgba(a, radius, glass);
        self.frame_rgba(a, radius, edge, 1.0);
    }

    pub(crate) fn card(&mut self, a: Area, radius: f32) {
        let (tile, edge) = (self.c.tile, self.c.edge);
        self.fill_rgba(a, radius, tile);
        self.frame_rgba(a, radius, edge, 1.0);
    }

    pub(crate) fn polygon_rgba(&mut self, points: &[(f32, f32)], color: [u8; 4]) {
        let mut pb = PathBuilder::new();
        for (i, (x, y)) in points.iter().enumerate() {
            if i == 0 {
                pb.move_to(*x, *y);
            } else {
                pb.line_to(*x, *y);
            }
        }
        pb.close();
        if let Some(path) = pb.finish() {
            self.pixmap.fill_path(
                &path,
                &solid(color),
                FillRule::Winding,
                Transform::from_scale(self.scale, self.scale),
                None,
            );
        }
    }

    pub(crate) fn divider(&mut self, x0: f32, x1: f32, y: f32) {
        let edge = self.c.edge;
        self.fill_rgba(Area::new(x0, y, x1 - x0, 1.0), 0.0, edge);
    }

    pub(crate) fn progress(&mut self, a: Area, fraction: f32, color: [u8; 3]) {
        let tile = self.c.tile_hover;
        self.fill_rgba(a, a.h / 2.0, tile);
        let filled = a.w * fraction.clamp(0.0, 1.0);
        if filled >= a.h.min(2.0) {
            self.fill(Area::new(a.x, a.y, filled.max(a.h), a.h), a.h / 2.0, color);
        }
    }

    pub(crate) fn icon_button(&mut self, area: Area, icon: Icon, target: Target) {
        if self.hovered(target) {
            let hover = self.c.tile_hover;
            self.fill_rgba(area, 10.0, hover);
        }
        let dim = self.c.dim;
        self.icon(icon, area.x + area.w / 2.0, area.y + area.h / 2.0, dim);
        self.targets.push((area, target));
    }

    pub(crate) fn button(
        &mut self,
        area: Area,
        label: &str,
        icon: Icon,
        target: Target,
        active: bool,
    ) {
        let hover = self.hovered(target);
        let c = self.c;
        let ink = if active { c.on_accent } else { c.text };
        match (active, hover) {
            (true, true) => self.fill(area, 12.0, c.accent_hover),
            (true, false) => self.fill(area, 12.0, c.accent),
            (false, true) => self.fill_rgba(area, 12.0, c.tile_hover),
            (false, false) => self.fill_rgba(area, 12.0, c.tile),
        }
        self.icon(icon, area.x + 24.0, area.y + area.h / 2.0, ink);
        let style = Style::new(14.5, true, ink);
        let label = self.fit(label, style, area.w - 54.0);
        self.text(&label, area.x + 44.0, area.y + area.h / 2.0 + 5.5, style);
        self.targets.push((area, target));
    }

    pub(crate) fn segmented(&mut self, x: f32, y: f32, w: f32, options: &[(String, Target, bool)]) {
        let n = options.len().max(1) as f32;
        let sw = w / n;
        let c = self.c;
        for (i, (label, target, selected)) in options.iter().enumerate() {
            let area = Area::new(x + i as f32 * sw + 2.0, y, sw - 4.0, 32.0);
            match (*selected, self.hovered(*target)) {
                (true, _) => self.fill(area, 9.0, c.accent),
                (false, true) => self.fill_rgba(area, 9.0, c.tile_hover),
                (false, false) => self.fill_rgba(area, 9.0, c.tile),
            }
            let ink = if *selected { c.on_accent } else { c.text };
            let style = Style::new(13.0, *selected, ink).align(Align::Center);
            let label = self.fit(label, style, area.w - 6.0);
            self.text(&label, area.x + area.w / 2.0, area.y + 21.0, style);
            self.targets.push((area, *target));
        }
    }

    pub(crate) fn toggle(&mut self, x: f32, y: f32, w: f32, label: &str, on: bool, target: Target) {
        let c = self.c;
        let row = Area::new(x, y, w, 30.0);
        if self.hovered(target) {
            self.fill_rgba(Area::new(x - 8.0, y - 3.0, w + 16.0, 36.0), 9.0, c.tile);
        }
        let style = Style::new(14.0, true, c.text);
        let label = self.fit(label, style, w - 64.0);
        self.text(&label, x, y + 20.0, style);
        let tx = x + w - 48.0;
        let track = Area::new(tx, y + 3.0, 48.0, 24.0);
        if on {
            self.fill(track, 12.0, c.accent);
        } else {
            self.fill_rgba(track, 12.0, rgba(c.text, 0.2));
        }
        let knob = if on { tx + 36.0 } else { tx + 12.0 };
        let knob_color = if on { c.on_accent } else { WHITE };
        self.circle(knob, y + 15.0, 9.0, knob_color);
        self.targets.push((row, target));
    }

    pub(crate) fn chip(&mut self, right: f32, cy: f32, label: &str, target: Target) -> f32 {
        let style = Style::new(11.5, true, self.c.text);
        let w = self.width_of(label, style) + 20.0;
        let area = Area::new(right - w, cy - 11.0, w, 22.0);
        let (fill, edge) = if self.hovered(target) {
            (self.c.tile_hover, self.c.edge)
        } else {
            (self.c.tile, self.c.edge)
        };
        self.fill_rgba(area, 11.0, fill);
        self.frame_rgba(area, 11.0, edge, 1.0);
        self.text(label, area.x + 10.0, cy + 4.0, style);
        self.targets.push((area, target));
        area.x
    }

    pub(crate) fn wide_button(&mut self, area: Area, label: &str, target: Target, ink: [u8; 3]) {
        let fill = if self.hovered(target) {
            self.c.tile_hover
        } else {
            self.c.tile
        };
        self.fill_rgba(area, 11.0, fill);
        self.text(
            label,
            area.x + area.w / 2.0,
            area.y + area.h / 2.0 + 5.0,
            Style::new(14.0, true, ink).align(Align::Center),
        );
        self.targets.push((area, target));
    }

    pub(crate) fn pill_width(&self, text: &str, dot: bool) -> f32 {
        let style = Style::new(12.5, true, self.c.text);
        self.width_of(text, style) + if dot { 24.0 } else { 12.0 } + 12.0
    }

    pub(crate) fn pill_button(&mut self, x: f32, cy: f32, text: &str, target: Target) -> f32 {
        let w = self.pill_width(text, false);
        let area = Area::new(x, cy - 13.0, w, 26.0);
        let (fill, edge) = (
            if self.hovered(target) {
                self.c.tile_hover
            } else {
                self.c.tile
            },
            self.c.edge,
        );
        self.fill_rgba(area, 13.0, fill);
        self.frame_rgba(area, 13.0, edge, 1.0);
        self.text(
            text,
            x + 12.0,
            cy + 4.5,
            Style::new(12.5, true, self.c.text),
        );
        self.targets.push((area, target));
        x + w
    }

    pub(crate) fn dock_button(
        &mut self,
        area: Area,
        label: &str,
        icon: Icon,
        target: Target,
        active: bool,
    ) {
        let c = self.c;
        match (active, self.hovered(target)) {
            (true, true) => self.fill(area, 16.0, c.accent_hover),
            (true, false) => self.fill(area, 16.0, c.accent),
            (false, true) => self.fill_rgba(area, 16.0, c.tile_hover),
            (false, false) => self.fill_rgba(area, 16.0, c.tile),
        }
        let ink = if active { c.on_accent } else { c.text };
        self.icon_sized(icon, area.x + area.w / 2.0, area.y + 33.0, 1.2, ink);
        let style =
            Style::new(12.0, true, if active { c.on_accent } else { c.dim }).align(Align::Center);
        let label = self.fit(label, style, area.w - 8.0);
        self.text(&label, area.x + area.w / 2.0, area.y + area.h - 17.0, style);
        self.targets.push((area, target));
    }

    pub(crate) fn pill(&mut self, x: f32, cy: f32, text: &str, dot: Option<[u8; 3]>) -> f32 {
        let style = Style::new(12.5, true, self.c.text);
        let lead = if dot.is_some() { 24.0 } else { 12.0 };
        let w = self.width_of(text, style) + lead + 12.0;
        let area = Area::new(x, cy - 13.0, w, 26.0);
        let tile = self.c.tile;
        self.fill_rgba(area, 13.0, tile);
        if let Some(dot) = dot {
            self.circle(x + 13.0, cy, 4.0, dot);
        }
        self.text(text, x + lead, cy + 4.5, style);
        x + w
    }
}
