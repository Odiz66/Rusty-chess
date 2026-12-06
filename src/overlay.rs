use crate::calibration::{Homography, square_cell};
use crate::config::{Config, HintLevel, LabelPosition, OverlayConfig, Side, board_rect_of};
use crate::panel::{Panel, PanelAction, PanelSettings, PanelStatus, Press, Setting};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use anyhow::{Context, Result, anyhow};
use shakmaty::Square;
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{EventLoop, LoopHandle};
use smithay_client_toolkit::reexports::calloop::channel::{Channel, Event as ChannelEvent};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::reexports::protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{
    Shape, WpCursorShapeDeviceV1,
};
use smithay_client_toolkit::seat::pointer::cursor_shape::CursorShapeManager;
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler};
use smithay_client_toolkit::reexports::protocols::wp::relative_pointer::zv1::client::zwp_relative_pointer_v1::ZwpRelativePointerV1;
use smithay_client_toolkit::seat::relative_pointer::{
    RelativeMotionEvent, RelativePointerHandler, RelativePointerState,
};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry, registry_handlers};
use std::fs;
use std::time::{Duration, Instant};
use std::path::PathBuf;
use std::process::Command;
use tiny_skia::{
    FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform,
};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_output, wl_pointer, wl_seat, wl_shm, wl_surface};
use wayland_client::{Connection, QueueHandle};

#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub visible: bool,
    pub hints: bool,
    pub side: Side,
    pub best: Option<(Square, Square)>,
    pub label: Option<String>,
    pub lost_sync: bool,
    pub level: HintLevel,
    pub arrows: bool,
    pub threat: Option<(Square, Square)>,
}

impl Scene {
    pub fn empty(side: Side) -> Scene {
        Scene {
            visible: true,
            hints: true,
            side,
            best: None,
            label: None,
            lost_sync: false,
            level: HintLevel::Full,
            arrows: false,
            threat: None,
        }
    }

    pub fn marks(&self) -> Vec<Mark> {
        if !self.visible {
            return Vec::new();
        }
        let mut marks = Vec::new();
        if self.hints
            && self.level != HintLevel::Off
            && let Some((from, to)) = self.best
        {
            marks.push(Mark {
                from,
                to,
                level: self.level,
                arrow: self.arrows,
                threat: false,
            });
        }
        if let Some((from, to)) = self.threat {
            marks.push(Mark {
                from,
                to,
                level: HintLevel::Full,
                arrow: self.arrows,
                threat: true,
            });
        }
        marks
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub from: Square,
    pub to: Square,
    pub level: HintLevel,
    pub arrow: bool,
    pub threat: bool,
}

const THREAT_COLOR: [u8; 3] = [255, 140, 40];

const ARROW_START: f64 = 0.32;

const ARROW_END: f64 = 0.26;

const ARROW_HALF_WIDTH: f64 = 0.075;

const ARROW_HEAD_HALF_WIDTH: f64 = 0.2;

const ARROW_HEAD: f64 = 0.34;

struct Shapes {
    brackets: Vec<[[f64; 2]; 3]>,
    arrow: Option<Vec<[f64; 2]>>,
    badge: Option<Square>,
}

fn square_center(sq: Square, side: Side) -> [f64; 2] {
    let [x, y] = square_corner(sq, side);
    [x + SQUARE / 2.0, y + SQUARE / 2.0]
}

pub fn arrow_polygon(from: Square, to: Square, side: Side) -> Vec<[f64; 2]> {
    let a = square_center(from, side);
    let b = square_center(to, side);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx.hypot(dy).max(1e-9);
    let d = [dx / length, dy / length];
    let n = [-d[1], d[0]];
    let at = |p: [f64; 2], along: f64, across: f64| {
        [
            p[0] + d[0] * along + n[0] * across,
            p[1] + d[1] * along + n[1] * across,
        ]
    };
    let start = at(a, ARROW_START * SQUARE, 0.0);
    let tip = at(b, -ARROW_END * SQUARE, 0.0);
    let span = length - (ARROW_START + ARROW_END) * SQUARE;
    let head = (ARROW_HEAD * SQUARE).min(span * 0.75);
    let base = at(tip, -head, 0.0);
    let w = ARROW_HALF_WIDTH * SQUARE;
    let hw = ARROW_HEAD_HALF_WIDTH * SQUARE;
    vec![
        at(start, 0.0, w),
        at(base, 0.0, w),
        at(base, 0.0, hw),
        tip,
        at(base, 0.0, -hw),
        at(base, 0.0, -w),
        at(start, 0.0, -w),
    ]
}

fn shapes(mark: &Mark, side: Side, badge: bool) -> Shapes {
    let full_arrow = mark.arrow && mark.level == HintLevel::Full;
    let show_from = matches!(mark.level, HintLevel::Piece | HintLevel::Full) && !full_arrow;
    let show_to = matches!(mark.level, HintLevel::Square | HintLevel::Full) && !full_arrow;
    let badge =
        (badge && !mark.threat && matches!(mark.level, HintLevel::Square | HintLevel::Full))
            .then_some(mark.to);
    let mut brackets = Vec::new();
    if show_from {
        brackets.extend(bracket_lines(mark.from, side, false));
    }
    if show_to {
        brackets.extend(bracket_lines(mark.to, side, badge.is_some()));
    }
    Shapes {
        brackets,
        arrow: full_arrow.then(|| arrow_polygon(mark.from, mark.to, side)),
        badge,
    }
}

pub enum OverlayMsg {
    Scene(Scene),
    Board([[f64; 2]; 4]),
    Status(Box<PanelStatus>),
    Quit,
}

const SQUARE: f64 = 1.0 / 8.0;

fn mul(a: [f64; 2], k: f64) -> [f64; 2] {
    [a[0] * k, a[1] * k]
}

const BRACKET_INSET: f64 = 0.08;

const BRACKET_ARM: f64 = 0.28;

const BRACKET_WIDTH: f64 = 0.065;

const BADGE_INSET: f64 = 0.045;

const BADGE_TEXT: f64 = 0.18;

fn square_corner(sq: Square, side: Side) -> [f64; 2] {
    let (col, row) = square_cell(sq, side);
    [col as f64 * SQUARE, row as f64 * SQUARE]
}

pub fn bracket_lines(sq: Square, side: Side, skip_top_right: bool) -> Vec<[[f64; 2]; 3]> {
    let [x0, y0] = square_corner(sq, side);
    let i = BRACKET_INSET * SQUARE;
    let a = BRACKET_ARM * SQUARE;
    let (l, t, r, b) = (x0 + i, y0 + i, x0 + SQUARE - i, y0 + SQUARE - i);
    let mut lines = vec![
        [[l, t + a], [l, t], [l + a, t]],
        [[r, b - a], [r, b], [r - a, b]],
        [[l + a, b], [l, b], [l, b - a]],
    ];
    if !skip_top_right {
        lines.push([[r - a, t], [r, t], [r, t + a]]);
    }
    lines
}

fn badge_anchor(sq: Square, side: Side) -> [f64; 2] {
    let [x0, y0] = square_corner(sq, side);
    [
        x0 + SQUARE - BADGE_INSET * SQUARE,
        y0 + BADGE_INSET * SQUARE,
    ]
}

fn lines_path(lines: &[[[f64; 2]; 3]], map: impl Fn([f64; 2]) -> [f64; 2]) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for line in lines {
        let [a, b, c] = line.map(&map);
        pb.move_to(a[0] as f32, a[1] as f32);
        pb.line_to(b[0] as f32, b[1] as f32);
        pb.line_to(c[0] as f32, c[1] as f32);
    }
    pb.finish()
}

fn square_size(sq: Square, side: Side, map: impl Fn([f64; 2]) -> [f64; 2]) -> f64 {
    let [x0, y0] = square_corner(sq, side);
    let corners = [
        [x0, y0],
        [x0 + SQUARE, y0],
        [x0 + SQUARE, y0 + SQUARE],
        [x0, y0 + SQUARE],
    ]
    .map(map);
    (0..4)
        .map(|i| {
            let a = corners[i];
            let b = corners[(i + 1) % 4];
            ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
        })
        .sum::<f64>()
        / 4.0
}

pub fn marks_mask(marks: &[Mark], side: Side, size: u32) -> Vec<bool> {
    let Some(mut pixmap) = Pixmap::new(size, size) else {
        return vec![false; (size * size) as usize];
    };
    let scale = size as f64;
    let paint = solid([255, 255, 255, 255]);
    let stroke = Stroke {
        width: (BRACKET_WIDTH * SQUARE * scale) as f32 + 1.5,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    let edge = Stroke {
        width: 2.0,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    for mark in marks {
        let shapes = shapes(mark, side, true);
        if let Some(path) = lines_path(&shapes.brackets, |p| mul(p, scale)) {
            pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
        if let Some(arrow) = &shapes.arrow
            && let Some(path) = polygon_path(std::slice::from_ref(arrow), |p| mul(p, scale))
        {
            pixmap.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            pixmap.stroke_path(&path, &paint, &edge, Transform::identity(), None);
        }
        if let Some(to) = shapes.badge {
            let [right, top] = mul(badge_anchor(to, side), scale);
            let w = 0.6 * SQUARE * scale;
            let h = 0.27 * SQUARE * scale;
            if let Some(rect) = Rect::from_xywh(
                (right - w) as f32 - 1.0,
                top as f32 - 1.0,
                w as f32 + 2.0,
                h as f32 + 2.0,
            ) {
                pixmap.fill_rect(rect, &paint, Transform::identity(), None);
            }
        }
    }
    pixmap.pixels().iter().map(|p| p.alpha() > 0).collect()
}

fn polygon_path(polygons: &[Vec<[f64; 2]>], map: impl Fn([f64; 2]) -> [f64; 2]) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for polygon in polygons {
        let mut points = polygon.iter().map(|p| map(*p));
        let first = points.next()?;
        pb.move_to(first[0] as f32, first[1] as f32);
        for p in points {
            pb.line_to(p[0] as f32, p[1] as f32);
        }
        pb.close();
    }
    pb.finish()
}

pub fn solid(color: [u8; 4]) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color[0], color[1], color[2], color[3]);
    paint.anti_alias = true;
    paint
}

pub fn load_font(pattern: &str) -> Option<FontArc> {
    let mut candidates = Vec::new();
    if let Ok(output) = Command::new("fc-match")
        .args(["-f", "%{file}", pattern])
        .output()
        && output.status.success()
    {
        candidates.push(PathBuf::from(
            String::from_utf8_lossy(&output.stdout).trim(),
        ));
    }
    let bold = [
        "/usr/share/fonts/noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/liberation/LiberationSans-Bold.ttf",
    ];
    let regular = [
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
    ];
    let order = if pattern.contains("bold") {
        bold.iter().chain(regular.iter())
    } else {
        regular.iter().chain(bold.iter())
    };
    for path in order {
        candidates.push(PathBuf::from(path));
    }
    candidates
        .into_iter()
        .filter_map(|path| fs::read(path).ok())
        .find_map(|data| FontArc::try_from_vec(data).ok())
}

pub struct Renderer {
    homography: Homography,
    corners: [[f64; 2]; 4],
    config: OverlayConfig,
    font: Option<FontArc>,
}

impl Renderer {
    pub fn new(config: &Config) -> Result<Renderer> {
        let font = load_font("sans-serif:bold");
        if font.is_none() {
            eprintln!(
                "warning: no font found (install fontconfig or a TTF font); the eval label will not be shown"
            );
        }
        Ok(Renderer {
            homography: config.homography()?,
            corners: config.corners,
            config: config.overlay.clone(),
            font,
        })
    }

    pub fn set_color(&mut self, color: [u8; 3]) {
        self.config.color = color;
    }

    pub fn set_badge(&mut self, badge: bool) {
        self.config.badge = badge;
    }

    pub fn set_corners(&mut self, corners: [[f64; 2]; 4]) -> Result<()> {
        self.homography = Homography::unit_square_to(&corners)
            .ok_or_else(|| anyhow!("the new board corners do not form a valid board shape"))?;
        self.corners = corners;
        Ok(())
    }

    fn text_width(&self, text: &str, px: f32) -> f32 {
        let Some(font) = &self.font else { return 0.0 };
        let scaled = font.as_scaled(PxScale::from(px));
        text.chars()
            .map(|c| scaled.h_advance(scaled.glyph_id(c)))
            .sum()
    }

    fn draw_text(&self, pixmap: &mut Pixmap, text: &str, x: f32, baseline: f32, px: f32) {
        let Some(font) = &self.font else { return };
        let scaled = font.as_scaled(PxScale::from(px));
        let width = pixmap.width() as i32;
        let height = pixmap.height() as i32;
        let data = pixmap.data_mut();
        let mut caret = x;
        for c in text.chars() {
            let id = scaled.glyph_id(c);
            let glyph = id.with_scale_and_position(PxScale::from(px), point(caret, baseline));
            caret += scaled.h_advance(id);
            let Some(outline) = font.outline_glyph(glyph) else {
                continue;
            };
            let bounds = outline.px_bounds();
            outline.draw(|gx, gy, coverage| {
                let px_x = bounds.min.x as i32 + gx as i32;
                let px_y = bounds.min.y as i32 + gy as i32;
                if px_x < 0 || px_y < 0 || px_x >= width || px_y >= height {
                    return;
                }
                let i = ((px_y * width + px_x) * 4) as usize;
                let a = coverage.clamp(0.0, 1.0);
                for channel in 0..4 {
                    let dst = data[i + channel] as f32;
                    data[i + channel] = (255.0 * a + dst * (1.0 - a)).round() as u8;
                }
            });
        }
    }

    fn draw_label(
        &self,
        pixmap: &mut Pixmap,
        text: &str,
        background: [u8; 4],
        map: &impl Fn([f64; 2]) -> [f64; 2],
        scale: f64,
    ) {
        if self.font.is_none() {
            return;
        }
        let px = (self.config.font_size * scale) as f32;
        let pad = px * 0.4;
        let w = self.text_width(text, px) + pad * 2.0;
        let h = px * 1.4;
        let gap = (10.0 * scale) as f32;
        let [tl, tr, _, bl] = self.corners.map(map);
        let (x, y) = match self.config.label {
            LabelPosition::Left => (tl[0] as f32 - gap - w, tl[1] as f32),
            LabelPosition::Right => (tr[0] as f32 + gap, tr[1] as f32),
            LabelPosition::Above => (tl[0] as f32, tl[1] as f32 - gap - h),
            LabelPosition::Below => (bl[0] as f32, bl[1] as f32 + gap),
        };
        let x = x.clamp(0.0, (pixmap.width() as f32 - w).max(0.0));
        let y = y.clamp(0.0, (pixmap.height() as f32 - h).max(0.0));
        if let Some(path) = rounded_rect(x, y, w, h, h * 0.25) {
            pixmap.fill_path(
                &path,
                &solid(background),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        self.draw_text(pixmap, text, x + pad, y + h * 0.5 + px * 0.36, px);
    }

    pub fn render(
        &self,
        scene: &Scene,
        origin: [f64; 2],
        scale: f64,
        width: u32,
        height: u32,
    ) -> Option<Pixmap> {
        let mut pixmap = Pixmap::new(width.max(1), height.max(1))?;
        if !scene.visible {
            return Some(pixmap);
        }
        let to_surface =
            |p: [f64; 2]| -> [f64; 2] { [(p[0] - origin[0]) * scale, (p[1] - origin[1]) * scale] };
        let board = |p: [f64; 2]| to_surface(self.homography.apply(p));
        let screen = |p: [f64; 2]| to_surface(p);
        self.draw_marks(&mut pixmap, scene, &board);
        if scene.lost_sync {
            let m = 0.012;
            let frame = vec![[-m, -m], [1.0 + m, -m], [1.0 + m, 1.0 + m], [-m, 1.0 + m]];
            if let Some(path) = polygon_path(&[frame], board) {
                let stroke = Stroke {
                    width: (4.0 * scale) as f32,
                    line_join: LineJoin::Round,
                    line_cap: LineCap::Round,
                    ..Stroke::default()
                };
                pixmap.stroke_path(
                    &path,
                    &solid([235, 50, 50, 230]),
                    &stroke,
                    Transform::identity(),
                    None,
                );
            }
            self.draw_label(&mut pixmap, "LOST SYNC", [200, 30, 30, 230], &screen, scale);
        }
        Some(pixmap)
    }

    fn draw_marks(
        &self,
        pixmap: &mut Pixmap,
        scene: &Scene,
        board: &impl Fn([f64; 2]) -> [f64; 2],
    ) {
        let badge_text = scene
            .label
            .as_ref()
            .filter(|_| self.font.is_some() && self.config.badge);
        for mark in scene.marks() {
            let [r, g, b] = if mark.threat {
                THREAT_COLOR
            } else {
                self.config.color
            };
            let paint = solid([r, g, b, 235]);
            let shapes = shapes(&mark, scene.side, badge_text.is_some());
            let size = square_size(mark.to, scene.side, board);
            let stroke = Stroke {
                width: (BRACKET_WIDTH * size) as f32,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            if let Some(path) = lines_path(&shapes.brackets, board) {
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
            if let Some(arrow) = &shapes.arrow
                && let Some(path) = polygon_path(std::slice::from_ref(arrow), board)
            {
                pixmap.fill_path(
                    &path,
                    &solid([r, g, b, 215]),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
            if let (Some(to), Some(text)) = (shapes.badge, badge_text) {
                self.draw_badge(pixmap, text, to, scene.side, &paint, board);
            }
        }
    }

    fn draw_badge(
        &self,
        pixmap: &mut Pixmap,
        text: &str,
        to: Square,
        side: Side,
        paint: &Paint,
        board: &impl Fn([f64; 2]) -> [f64; 2],
    ) {
        let size = square_size(to, side, board) as f32;
        let px = BADGE_TEXT as f32 * size;
        let pad = px * 0.32;
        let w = self.text_width(text, px) + pad * 2.0;
        let h = px * 1.35;
        let [right, top] = board(badge_anchor(to, side)).map(|v| v as f32);
        let x = right - w;
        if let Some(path) = rounded_rect(x, top, w, h, h * 0.3) {
            pixmap.fill_path(&path, paint, FillRule::Winding, Transform::identity(), None);
        }
        self.draw_text(pixmap, text, x + pad, top + h * 0.5 + px * 0.36, px);
    }
}

pub fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let rect = Rect::from_xywh(x, y, w, h)?;
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut pb = PathBuilder::new();
    pb.move_to(rect.left() + r, rect.top());
    pb.line_to(rect.right() - r, rect.top());
    pb.quad_to(rect.right(), rect.top(), rect.right(), rect.top() + r);
    pb.line_to(rect.right(), rect.bottom() - r);
    pb.quad_to(rect.right(), rect.bottom(), rect.right() - r, rect.bottom());
    pb.line_to(rect.left() + r, rect.bottom());
    pb.quad_to(rect.left(), rect.bottom(), rect.left(), rect.bottom() - r);
    pb.line_to(rect.left(), rect.top() + r);
    pb.quad_to(rect.left(), rect.top(), rect.left() + r, rect.top());
    pb.close();
    pb.finish()
}

#[derive(Clone, Copy, Debug)]
struct SurfaceRect {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

struct OverlayApp {
    registry_state: RegistryState,
    output_state: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    qh: QueueHandle<OverlayApp>,
    shm: Shm,
    layer: Option<LayerSurface>,
    pool: SlotPool,
    renderer: Renderer,
    scene: Scene,
    pad: i32,
    rect: SurfaceRect,
    size: (u32, u32),
    scale: i32,
    configured: bool,
    exit: bool,
    input_region: Region,
    seat_state: SeatState,
    pointer: Option<wl_pointer::WlPointer>,
    cursor_shapes: Option<CursorShapeManager>,
    cursor: Option<WpCursorShapeDeviceV1>,
    cursor_shape: Option<Shape>,
    pointer_serial: u32,
    panel: Option<PanelHost>,
    drag: Option<PanelDrag>,
    relative: RelativePointerState,
    relative_pointer: Option<ZwpRelativePointerV1>,
    loop_handle: Option<LoopHandle<'static, OverlayApp>>,
    last_move: Instant,
    flush_scheduled: bool,
    animation_scheduled: bool,
}

impl OverlayApp {
    fn is_current(&self, layer: &LayerSurface) -> bool {
        self.layer
            .as_ref()
            .is_some_and(|l| l.wl_surface() == layer.wl_surface())
    }

    fn place(&mut self, corners: &[[f64; 2]; 4]) {
        let board = board_rect_of(corners);
        let pad = self.pad;
        let wanted = SurfaceRect {
            x: board.x - pad,
            y: board.y - pad,
            w: board.w + 2 * pad as u32,
            h: board.h + 2 * pad as u32,
        };
        let center = [
            board.x as f64 + board.w as f64 / 2.0,
            board.y as f64 + board.h as f64 / 2.0,
        ];
        let outputs: Vec<_> = self
            .output_state
            .outputs()
            .filter_map(|o| self.output_state.info(&o).map(|info| (o, info)))
            .collect();
        let chosen = outputs
            .iter()
            .find(
                |(_, info)| match (info.logical_position, info.logical_size) {
                    (Some((x, y)), Some((w, h))) => {
                        center[0] >= x as f64
                            && center[0] < (x + w) as f64
                            && center[1] >= y as f64
                            && center[1] < (y + h) as f64
                    }
                    _ => false,
                },
            )
            .or(outputs.first());
        let (output, origin, size) = match chosen {
            Some((output, info)) => (
                Some(output.clone()),
                info.logical_position.unwrap_or((0, 0)),
                info.logical_size,
            ),
            None => (None, (0, 0), None),
        };
        if let Some((_, info)) = chosen {
            self.scale = info.scale_factor.max(1);
        }
        let mut rect = wanted;
        rect.x = rect.x.max(origin.0);
        rect.y = rect.y.max(origin.1);
        if let Some((w, h)) = size {
            let right = (wanted.x + wanted.w as i32).min(origin.0 + w);
            let bottom = (wanted.y + wanted.h as i32).min(origin.1 + h);
            rect.w = (right - rect.x).max(1) as u32;
            rect.h = (bottom - rect.y).max(1) as u32;
        } else {
            rect.w = (wanted.x + wanted.w as i32 - rect.x).max(1) as u32;
            rect.h = (wanted.y + wanted.h as i32 - rect.y).max(1) as u32;
        }
        self.rect = rect;
        self.layer = None;
        self.configured = false;
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(
            &self.qh,
            surface,
            Layer::Overlay,
            Some("chess-helper"),
            output.as_ref(),
        );
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_margin(rect.y - origin.1, 0, 0, rect.x - origin.0);
        layer.set_size(rect.w, rect.h);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer
            .wl_surface()
            .set_input_region(Some(self.input_region.wl_region()));
        layer.commit();
        self.layer = Some(layer);
    }

    fn draw(&mut self) {
        let Some(layer) = &self.layer else { return };
        if !self.configured {
            return;
        }
        let scale = self.scale.max(1);
        let w = self.size.0 * scale as u32;
        let h = self.size.1 * scale as u32;
        let Some(pixmap) = self.renderer.render(
            &self.scene,
            [self.rect.x as f64, self.rect.y as f64],
            scale as f64,
            w,
            h,
        ) else {
            return;
        };
        present(&mut self.pool, layer, &pixmap, scale);
    }

    fn panel_layer_is(&self, surface: &wl_surface::WlSurface) -> bool {
        self.panel
            .as_ref()
            .and_then(|host| host.layer.as_ref())
            .is_some_and(|layer| layer.wl_surface() == surface)
    }

    fn place_panel(&mut self) {
        let Some(host) = &mut self.panel else { return };
        host.layer = None;
        host.configured = false;
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(
            &self.qh,
            surface,
            Layer::Overlay,
            Some("chess-helper-panel"),
            None,
        );
        let (anchor, margins) = panel_anchor(&host.panel.settings);
        layer.set_anchor(anchor);
        layer.set_margin(margins[0], margins[1], margins[2], margins[3]);
        let (w, h) = host.panel.size();
        layer.set_size(w, h);
        layer.set_exclusive_zone(0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        host.size = (w, h);
        host.layer = Some(layer);
    }

    fn resize_panel(&mut self) -> bool {
        let Some(host) = &mut self.panel else {
            return false;
        };
        let Some(layer) = &host.layer else {
            return false;
        };
        let size = host.panel.size();
        if size == host.size {
            return false;
        }
        host.size = size;
        layer.set_size(size.0, size.1);
        layer.commit();
        true
    }

    fn draw_panel(&mut self) {
        let Some(host) = &mut self.panel else { return };
        let Some(layer) = &host.layer else { return };
        if !host.configured {
            return;
        }
        let scale = host.scale.max(1);
        let Some(pixmap) = host.panel.render(scale as f32) else {
            return;
        };
        present(&mut self.pool, layer, &pixmap, scale);
    }

    fn apply_place(&mut self) {
        let Some(host) = &self.panel else { return };
        let Some(layer) = &host.layer else { return };
        let (anchor, margins) = panel_anchor(&host.panel.settings);
        layer.set_anchor(anchor);
        layer.set_margin(margins[0], margins[1], margins[2], margins[3]);
        layer.commit();
    }

    fn screen_size(&self) -> (f64, f64) {
        self.output_state
            .outputs()
            .find_map(|o| self.output_state.info(&o).and_then(|i| i.logical_size))
            .map_or((1920.0, 1080.0), |(w, h)| (w as f64, h as f64))
    }

    fn panel_top_left(&self, screen: (f64, f64)) -> (f64, f64) {
        let Some(host) = &self.panel else {
            return (0.0, 0.0);
        };
        let s = &host.panel.settings;
        let (w, h) = (host.size.0 as f64, host.size.1 as f64);
        let [px, py] = s.position;
        let left = if s.right {
            screen.0 - px as f64 - w
        } else {
            px as f64
        };
        let top = if s.bottom {
            screen.1 - py as f64 - h
        } else {
            py as f64
        };
        (left, top)
    }

    fn move_panel(&mut self, left: f64, top: f64, screen: (f64, f64)) {
        let Some(host) = &mut self.panel else { return };
        let (w, h) = (host.size.0 as f64, host.size.1 as f64);
        let left = left.clamp(0.0, (screen.0 - w).max(0.0));
        let top = top.clamp(0.0, (screen.1 - h).max(0.0));
        let right = left + w / 2.0 > screen.0 / 2.0;
        let bottom = top + h / 2.0 > screen.1 / 2.0;
        let position = [
            if right { screen.0 - left - w } else { left }.round() as i32,
            if bottom { screen.1 - top - h } else { top }.round() as i32,
        ];
        host.panel.apply(Setting::Place {
            position,
            right,
            bottom,
        });
        self.apply_place();
    }

    fn flush_drag(&mut self, screen: (f64, f64)) {
        let Some(drag) = &mut self.drag else { return };
        if !drag.pending {
            return;
        }
        drag.pending = false;
        let (left, top) = (drag.left + drag.total.0, drag.top + drag.total.1);
        self.last_move = Instant::now();
        self.move_panel(left, top, screen);
    }

    fn schedule_flush(&mut self, delay: Duration) {
        if self.flush_scheduled {
            return;
        }
        let Some(handle) = &self.loop_handle else {
            return;
        };
        let timer = Timer::from_duration(delay);
        if handle
            .insert_source(timer, |_, _, app: &mut OverlayApp| {
                app.flush_scheduled = false;
                let screen = app.screen_size();
                app.flush_drag(screen);
                TimeoutAction::Drop
            })
            .is_ok()
        {
            self.flush_scheduled = true;
        }
    }

    fn schedule_animation(&mut self) {
        if self.animation_scheduled
            || !self
                .panel
                .as_ref()
                .is_some_and(|host| host.panel.animating())
        {
            return;
        }
        let Some(handle) = &self.loop_handle else {
            return;
        };
        let timer = Timer::from_duration(ANIMATION_FRAME);
        if handle
            .insert_source(timer, |_, _, app: &mut OverlayApp| {
                let more = app.panel.as_mut().is_some_and(|host| host.panel.animate());
                app.draw_panel();
                if more {
                    TimeoutAction::ToDuration(ANIMATION_FRAME)
                } else {
                    app.animation_scheduled = false;
                    TimeoutAction::Drop
                }
            })
            .is_ok()
        {
            self.animation_scheduled = true;
        }
    }

    fn set_cursor(&mut self, force: bool) {
        let Some(device) = &self.cursor else { return };
        let over = self
            .panel
            .as_ref()
            .is_some_and(|host| host.panel.over_target());
        let shape = if self.drag.as_ref().is_some_and(|d| d.moved) {
            Shape::Grabbing
        } else if over {
            Shape::Pointer
        } else {
            Shape::Default
        };
        if force || self.cursor_shape != Some(shape) {
            device.set_shape(self.pointer_serial, shape);
            self.cursor_shape = Some(shape);
        }
    }

    fn panel_action(&mut self, action: PanelAction) {
        match action {
            PanelAction::Setting(Setting::Colors(colors)) => {
                self.renderer.set_color(colors.hints);
                self.draw();
            }
            PanelAction::Setting(Setting::Badge(badge)) => {
                self.renderer.set_badge(badge);
                self.draw();
            }
            PanelAction::Setting(Setting::Place { .. }) => self.apply_place(),
            _ => {}
        }
        if let Some(host) = &self.panel {
            (host.on_action)(action);
        }
    }
}

const BTN_LEFT: u32 = 0x110;

const DRAG_START: f64 = 4.0;

const MOVE_EVERY: Duration = Duration::from_millis(8);

const ANIMATION_FRAME: Duration = Duration::from_millis(16);

struct PanelDrag {
    grab: (f64, f64),
    left: f64,
    top: f64,
    total: (f64, f64),
    moved: bool,
    live: bool,
    pending: bool,
}

fn panel_anchor(settings: &PanelSettings) -> (Anchor, [i32; 4]) {
    let [x, y] = settings.position;
    let horizontal = if settings.right {
        Anchor::RIGHT
    } else {
        Anchor::LEFT
    };
    let vertical = if settings.bottom {
        Anchor::BOTTOM
    } else {
        Anchor::TOP
    };
    let margins = [
        if settings.bottom { 0 } else { y },
        if settings.right { x } else { 0 },
        if settings.bottom { y } else { 0 },
        if settings.right { 0 } else { x },
    ];
    (horizontal | vertical, margins)
}

struct PanelHost {
    panel: Panel,
    layer: Option<LayerSurface>,
    size: (u32, u32),
    scale: i32,
    configured: bool,
    configured_size: (u32, u32),
    on_action: Box<dyn Fn(PanelAction)>,
}

fn present(pool: &mut SlotPool, layer: &LayerSurface, pixmap: &Pixmap, scale: i32) {
    let w = pixmap.width();
    let h = pixmap.height();
    let stride = w as i32 * 4;
    let (buffer, canvas) =
        match pool.create_buffer(w as i32, h as i32, stride, wl_shm::Format::Argb8888) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("warning: could not allocate an overlay buffer: {e}");
                return;
            }
        };
    for (dst, src) in canvas
        .chunks_exact_mut(4)
        .zip(pixmap.data().chunks_exact(4))
    {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = src[3];
    }
    let surface = layer.wl_surface();
    surface.set_buffer_scale(scale);
    surface.damage_buffer(0, 0, w as i32, h as i32);
    if let Err(e) = buffer.attach_to(surface) {
        eprintln!("warning: could not attach the overlay buffer: {e}");
        return;
    }
    layer.commit();
}

impl CompositorHandler for OverlayApp {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        if self.panel_layer_is(surface) {
            if let Some(host) = &mut self.panel
                && host.scale != new_factor
            {
                host.scale = new_factor;
                self.draw_panel();
            }
            return;
        }
        if new_factor != self.scale {
            self.scale = new_factor;
            self.draw();
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for OverlayApp {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for OverlayApp {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if self.panel_layer_is(layer.wl_surface()) {
            if let Some(host) = &mut self.panel {
                host.layer = None;
            }
            return;
        }
        if self.is_current(layer) {
            self.exit = true;
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        if self.panel_layer_is(layer.wl_surface()) {
            let redraw = self.panel.as_mut().is_some_and(|host| {
                let changed = !host.configured || host.configured_size != configure.new_size;
                host.configured = true;
                host.configured_size = configure.new_size;
                changed
            });
            if redraw {
                self.draw_panel();
            }
            return;
        }
        if !self.is_current(layer) {
            return;
        }
        let (w, h) = configure.new_size;
        let size = (
            if w == 0 { self.rect.w } else { w },
            if h == 0 { self.rect.h } else { h },
        );
        let changed = !self.configured || size != self.size;
        self.size = size;
        self.configured = true;
        if changed {
            self.draw();
        }
    }
}

impl SeatHandler for OverlayApp {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability != Capability::Pointer || self.pointer.is_some() || self.panel.is_none() {
            return;
        }
        if let Ok(pointer) = self.seat_state.get_pointer(qh, &seat) {
            self.cursor = self
                .cursor_shapes
                .as_ref()
                .map(|shapes| shapes.get_shape_device(&pointer, qh));
            self.relative_pointer = self.relative.get_relative_pointer(&pointer, qh).ok();
            self.pointer = Some(pointer);
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            if let Some(device) = self.cursor.take() {
                device.destroy();
            }
            if let Some(relative) = self.relative_pointer.take() {
                relative.destroy();
            }
            if let Some(pointer) = self.pointer.take() {
                pointer.release();
            }
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for OverlayApp {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        let mut redraw = false;
        let mut entered = false;
        let mut actions = Vec::new();
        let screen = self.screen_size();
        for event in events {
            if !self.panel_layer_is(&event.surface) {
                continue;
            }
            let (x, y) = event.position;
            match event.kind {
                PointerEventKind::Enter { serial } => {
                    self.pointer_serial = serial;
                    entered = true;
                    if let Some(host) = &mut self.panel {
                        redraw |= host.panel.hover_at(x, y);
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.drag.is_none()
                        && let Some(host) = &mut self.panel
                    {
                        redraw |= host.panel.leave();
                    }
                }
                PointerEventKind::Motion { .. } => {
                    if let Some(drag) = &mut self.drag {
                        if !drag.live {
                            drag.total = (x - drag.grab.0, y - drag.grab.1);
                            drag.moved |= drag.total.0.hypot(drag.total.1) >= DRAG_START;
                        }
                    } else if let Some(host) = &mut self.panel {
                        redraw |= host.panel.slide(x);
                        redraw |= host.panel.hover_at(x, y);
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let top_left = self.panel_top_left(screen);
                    let Some(host) = &mut self.panel else {
                        continue;
                    };
                    match host.panel.press(x, y) {
                        Press::Handle => {
                            self.drag = Some(PanelDrag {
                                grab: (x, y),
                                left: top_left.0,
                                top: top_left.1,
                                total: (0.0, 0.0),
                                moved: false,
                                live: self.relative_pointer.is_some(),
                                pending: false,
                            });
                        }
                        Press::Slider => redraw = true,
                        Press::Button => {}
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.flush_drag(screen);
                    let drag = self.drag.take();
                    if let Some(d) = &drag
                        && d.moved
                        && !d.live
                    {
                        self.move_panel(d.left + d.total.0, d.top + d.total.1, screen);
                    }
                    let Some(host) = &mut self.panel else {
                        continue;
                    };
                    if drag.is_some_and(|d| d.moved) {
                        host.panel.cancel_press();
                        let s = &host.panel.settings;
                        actions.push(PanelAction::Setting(Setting::Place {
                            position: s.position,
                            right: s.right,
                            bottom: s.bottom,
                        }));
                    } else if let Some(action) = host.panel.release(x, y) {
                        actions.push(action);
                    }
                    host.panel.hover_at(x, y);
                    redraw = true;
                }
                _ => {}
            }
        }
        self.set_cursor(entered);
        for action in actions {
            self.panel_action(action);
        }
        if !self.resize_panel() && redraw {
            self.draw_panel();
        }
    }
}

impl RelativePointerHandler for OverlayApp {
    fn relative_pointer_motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &ZwpRelativePointerV1,
        _: &wl_pointer::WlPointer,
        event: RelativeMotionEvent,
    ) {
        let screen = self.screen_size();
        let Some(drag) = &mut self.drag else { return };
        if !drag.live {
            return;
        }
        drag.total.0 += event.delta.0;
        drag.total.1 += event.delta.1;
        if !drag.moved && drag.total.0.hypot(drag.total.1) < DRAG_START {
            return;
        }
        let first = !drag.moved;
        drag.moved = true;
        drag.pending = true;
        let since = self.last_move.elapsed();
        if since >= MOVE_EVERY {
            self.flush_drag(screen);
        } else {
            self.schedule_flush(MOVE_EVERY - since);
        }
        if first {
            self.set_cursor(true);
        }
    }
}

impl ShmHandler for OverlayApp {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for OverlayApp {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

delegate_registry!(OverlayApp);

delegate_dispatch2!(OverlayApp);

pub fn run(
    config: &Config,
    messages: Channel<OverlayMsg>,
    on_panel: Option<Box<dyn Fn(PanelAction)>>,
) -> Result<()> {
    let conn = Connection::connect_to_env().map_err(|e| {
        anyhow!("cannot connect to the Wayland display ({e}); is WAYLAND_DISPLAY set? Use `run --no-overlay` to run without the overlay")
    })?;
    let (globals, mut event_queue) =
        registry_queue_init::<OverlayApp>(&conn).context("reading the Wayland globals")?;
    let qh = event_queue.handle();
    let compositor =
        CompositorState::bind(&globals, &qh).context("wl_compositor is not available")?;
    let layer_shell = LayerShell::bind(&globals, &qh).map_err(|_| {
        anyhow!("the compositor does not support wlr-layer-shell, which the overlay needs; use `run --no-overlay`")
    })?;
    let shm = Shm::bind(&globals, &qh).context("wl_shm is not available")?;
    let pool = SlotPool::new(256 * 256 * 4, &shm).context("creating the overlay buffer pool")?;
    let input_region = Region::new(&compositor).context("creating the input region")?;
    let panel = on_panel.map(|on_action| PanelHost {
        panel: Panel::new(
            PanelSettings::from_config(config),
            PanelStatus::starting(config.side),
        ),
        layer: None,
        size: (0, 0),
        scale: 1,
        configured: false,
        configured_size: (0, 0),
        on_action,
    });
    let mut app = OverlayApp {
        registry_state: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &qh),
        compositor,
        layer_shell,
        qh: qh.clone(),
        shm,
        layer: None,
        pool,
        renderer: Renderer::new(config)?,
        scene: Scene::empty(config.side),
        pad: (config.overlay.font_size * 7.0).max(80.0) as i32,
        rect: SurfaceRect {
            x: 0,
            y: 0,
            w: 1,
            h: 1,
        },
        size: (1, 1),
        scale: 1,
        configured: false,
        exit: false,
        input_region,
        seat_state: SeatState::new(&globals, &qh),
        pointer: None,
        cursor_shapes: CursorShapeManager::bind(&globals, &qh).ok(),
        cursor: None,
        cursor_shape: None,
        pointer_serial: 0,
        panel,
        drag: None,
        relative: RelativePointerState::bind(&globals, &qh),
        relative_pointer: None,
        loop_handle: None,
        last_move: Instant::now(),
        flush_scheduled: false,
        animation_scheduled: false,
    };
    event_queue
        .roundtrip(&mut app)
        .context("talking to the compositor")?;
    event_queue
        .roundtrip(&mut app)
        .context("talking to the compositor")?;
    app.place(&config.corners);
    if let Some(host) = &mut app.panel {
        host.scale = app.scale;
    }
    app.place_panel();

    let mut event_loop: EventLoop<'static, OverlayApp> =
        EventLoop::try_new().context("creating the overlay event loop")?;
    app.loop_handle = Some(event_loop.handle());
    WaylandSource::new(conn.clone(), event_queue)
        .insert(event_loop.handle())
        .map_err(|e| anyhow!("watching the Wayland connection: {e}"))?;
    event_loop
        .handle()
        .insert_source(messages, |event, _, app| match event {
            ChannelEvent::Msg(OverlayMsg::Scene(scene)) => {
                if app.scene != scene {
                    app.scene = scene;
                    app.draw();
                }
            }
            ChannelEvent::Msg(OverlayMsg::Board(corners)) => {
                match app.renderer.set_corners(corners) {
                    Ok(()) => app.place(&corners),
                    Err(e) => eprintln!("warning: {e:#}"),
                }
            }
            ChannelEvent::Msg(OverlayMsg::Status(status)) => {
                if let Some(host) = &mut app.panel
                    && host.panel.set_status(*status)
                {
                    app.draw_panel();
                    app.schedule_animation();
                }
            }
            ChannelEvent::Msg(OverlayMsg::Quit) | ChannelEvent::Closed => app.exit = true,
        })
        .map_err(|e| anyhow!("watching overlay updates: {e}"))?;
    while !app.exit {
        event_loop
            .dispatch(None, &mut app)
            .context("overlay event loop failed")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{HintLevel, Side};
    use shakmaty::Square;

    fn full(from: Square, to: Square, arrow: bool) -> Mark {
        Mark {
            from,
            to,
            level: HintLevel::Full,
            arrow,
            threat: false,
        }
    }

    fn readable(mask: &[bool], col: usize, row: usize) -> f64 {
        let base = crate::detection::square_mask(true);
        let mut readable = 0;
        for y in 0..32 {
            for x in 0..32 {
                if base[y * 32 + x] && !mask[(row * 32 + y) * 256 + col * 32 + x] {
                    readable += 1;
                }
            }
        }
        readable as f64 / 1024.0
    }

    #[test]
    fn mask_covers_corners_and_badge_but_not_the_piece() {
        let mask = marks_mask(&[full(Square::E2, Square::E4, false)], Side::White, 256);
        let at = |x: usize, y: usize| mask[y * 256 + x];
        let (fx, fy) = (4 * 32, 6 * 32);
        let (tx, ty) = (4 * 32, 4 * 32);
        assert!(at(fx + 3, fy + 3));
        assert!(at(fx + 28, fy + 28));
        assert!(!at(fx + 16, fy + 16));
        assert!(at(tx + 27, ty + 3));
        assert!(!at(tx + 16, ty + 20));
        assert!(!at(16, 16));
    }

    #[test]
    fn marks_leave_most_of_the_squares_readable() {
        let mask = marks_mask(&[full(Square::G1, Square::F3, false)], Side::White, 256);
        for (col, row) in [(6usize, 7usize), (5, 5)] {
            let fraction = readable(&mask, col, row);
            assert!(
                fraction > 0.35,
                "only {fraction:.2} of the square is readable"
            );
        }
    }

    #[test]
    fn arrows_stay_off_the_pieces() {
        for (from, to) in [
            (Square::E2, Square::E4),
            (Square::G1, Square::F3),
            (Square::A1, Square::H8),
            (Square::E2, Square::E3),
        ] {
            let mask = marks_mask(&[full(from, to, true)], Side::White, 256);
            assert!(mask.iter().any(|m| *m));
            for (sq, needed) in [(from, 0.6), (to, 0.4)] {
                let col = sq.file() as usize;
                let row = 7 - sq.rank() as usize;
                let fraction = readable(&mask, col, row);
                assert!(fraction > needed, "{sq}: only {fraction:.2} is readable");
                assert!(!mask[(row * 32 + 16) * 256 + col * 32 + 16]);
            }
        }
        let arrow = arrow_polygon(Square::E2, Square::E4, Side::White);
        assert_eq!(arrow.len(), 7);
        assert!(arrow[3][1] > 0.5 && arrow[3][1] < 0.625);
    }

    #[test]
    fn hint_levels_mark_the_piece_the_square_or_both() {
        let mut scene = Scene::empty(Side::White);
        scene.best = Some((Square::E2, Square::E4));
        scene.label = Some("+0.3".to_string());
        let count = |scene: &Scene| {
            marks_mask(&scene.marks(), Side::White, 256)
                .iter()
                .filter(|m| **m)
                .count()
        };
        let full_count = count(&scene);
        scene.level = HintLevel::Piece;
        let piece = marks_mask(&scene.marks(), Side::White, 256);
        assert!(piece[(6 * 32 + 3) * 256 + 4 * 32 + 3]);
        assert!(!piece[(4 * 32 + 3) * 256 + 4 * 32 + 3]);
        scene.level = HintLevel::Square;
        let square = marks_mask(&scene.marks(), Side::White, 256);
        assert!(!square[(6 * 32 + 3) * 256 + 4 * 32 + 3]);
        assert!(square[(4 * 32 + 3) * 256 + 4 * 32 + 3]);
        assert!(count(&scene) < full_count);
        scene.hints = false;
        assert!(scene.marks().is_empty());
        scene.threat = Some((Square::D8, Square::H4));
        let marks = scene.marks();
        assert_eq!(marks.len(), 1);
        assert!(marks[0].threat);
        scene.visible = false;
        assert!(scene.marks().is_empty());
    }

    #[test]
    fn brackets_follow_the_side() {
        let white = bracket_lines(Square::A1, Side::White, false);
        let black = bracket_lines(Square::A1, Side::Black, false);
        assert!(white[0][1][0] < 0.125 && white[0][1][1] > 0.875);
        assert!(black[0][1][0] > 0.875 && black[0][1][1] < 0.125);
        assert_eq!(bracket_lines(Square::E4, Side::White, true).len(), 3);
    }
}
