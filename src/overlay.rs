use crate::calibration::{Homography, square_cell};
use crate::capture::Rect as ScreenRect;
use crate::config::{Config, LabelPosition, OverlayConfig, Side, board_rect_of};
use crate::panel::{Panel, PanelAction, PanelSettings, PanelStatus, Press, Setting, Widget};
use crate::widgets;
use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use anyhow::{Context, Result, anyhow};
use shakmaty::Square;
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputInfo, OutputState};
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
use std::hash::{DefaultHasher, Hash, Hasher};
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
    pub arrows: bool,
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
            arrows: false,
        }
    }

    pub fn marks(&self) -> Vec<Mark> {
        match self.best {
            Some((from, to)) if self.visible && self.hints => vec![Mark {
                from,
                to,
                arrow: self.arrows,
            }],
            _ => Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub from: Square,
    pub to: Square,
    pub arrow: bool,
}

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
    let badge = badge.then_some(mark.to);
    let mut brackets = Vec::new();
    if !mark.arrow {
        brackets.extend(bracket_lines(mark.from, side, false));
        brackets.extend(bracket_lines(mark.to, side, badge.is_some()));
    }
    Shapes {
        brackets,
        arrow: mark.arrow.then(|| arrow_polygon(mark.from, mark.to, side)),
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
    let mono = [
        "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/liberation/LiberationMono-Regular.ttf",
    ];
    let order: Vec<&&str> = if pattern.contains("mono") {
        mono.iter().chain(regular.iter()).collect()
    } else if pattern.contains("bold") {
        bold.iter().chain(regular.iter()).collect()
    } else {
        regular.iter().chain(bold.iter()).collect()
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
            crate::warning!(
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
            let [r, g, b] = self.config.color;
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

struct WidgetHost {
    widget: Widget,
    layer: LayerSurface,
    size: (u32, u32),
    at: [i32; 2],
    configured: bool,
    drawn: Option<u64>,
}

struct Hud {
    panel: Panel,
    hosts: Vec<WidgetHost>,
    scale: i32,
    output: Option<wl_output::WlOutput>,
    screen: (i32, i32),
    board: ScreenRect,
    on_action: Box<dyn Fn(PanelAction)>,
}

struct Drag {
    widget: Widget,
    grab: (f64, f64),
    start: [i32; 2],
    total: (f64, f64),
    moved: bool,
    live: bool,
    pending: bool,
}

impl Drag {
    fn target(&self) -> [i32; 2] {
        [
            self.start[0] + self.total.0.round() as i32,
            self.start[1] + self.total.1.round() as i32,
        ]
    }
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
    pointer_widget: Option<Widget>,
    hud: Option<Hud>,
    drag: Option<Drag>,
    relative: RelativePointerState,
    relative_pointer: Option<ZwpRelativePointerV1>,
    loop_handle: Option<LoopHandle<'static, OverlayApp>>,
    last_move: Instant,
    flush_scheduled: bool,
    animation_scheduled: bool,
}

fn refresh_hz(info: &OutputInfo) -> Option<u32> {
    info.modes
        .iter()
        .find(|m| m.current && m.refresh_rate > 0)
        .map(|m| (m.refresh_rate as f64 / 1000.0).round() as u32)
}

fn pixmap_hash(pixmap: &Pixmap, scale: i32) -> u64 {
    let mut hasher = DefaultHasher::new();
    pixmap.data().hash(&mut hasher);
    pixmap.width().hash(&mut hasher);
    scale.hash(&mut hasher);
    hasher.finish()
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
        let hz = chosen.and_then(|(_, info)| refresh_hz(info));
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
        if let Some(hud) = &mut self.hud {
            if hud.output != output {
                hud.hosts.clear();
                hud.output = output;
            }
            hud.scale = self.scale;
            hud.screen = size.unwrap_or((1920, 1080));
            hud.board = ScreenRect {
                x: board.x - origin.0,
                y: board.y - origin.1,
                w: board.w,
                h: board.h,
            };
            hud.panel.set_display_hz(hz);
        }
        self.sync_hud();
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

    fn widget_of(&self, surface: &wl_surface::WlSurface) -> Option<Widget> {
        self.hud
            .as_ref()?
            .hosts
            .iter()
            .find(|h| h.layer.wl_surface() == surface)
            .map(|h| h.widget)
    }

    fn sync_hud(&mut self) {
        let dragging = self.drag.as_ref().filter(|d| d.moved).map(|d| d.widget);
        let Some(hud) = &mut self.hud else { return };
        let layout = hud.panel.layout(hud.screen, hud.board);
        hud.hosts
            .retain(|host| layout.iter().any(|(w, _)| *w == host.widget));
        for (widget, at) in layout {
            let size = hud.panel.size(widget);
            if let Some(host) = hud.hosts.iter_mut().find(|h| h.widget == widget) {
                let mut changed = false;
                if host.size != size {
                    host.layer.set_size(size.0, size.1);
                    host.size = size;
                    host.drawn = None;
                    changed = true;
                }
                if host.at != at && dragging != Some(widget) {
                    host.layer.set_margin(at[1], 0, 0, at[0]);
                    host.at = at;
                    changed = true;
                }
                if changed {
                    host.layer.commit();
                }
                continue;
            }
            let surface = self.compositor.create_surface(&self.qh);
            let layer = self.layer_shell.create_layer_surface(
                &self.qh,
                surface,
                Layer::Overlay,
                Some("chess-helper-panel"),
                hud.output.as_ref(),
            );
            layer.set_anchor(Anchor::TOP | Anchor::LEFT);
            layer.set_margin(at[1], 0, 0, at[0]);
            layer.set_size(size.0, size.1);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.commit();
            hud.hosts.push(WidgetHost {
                widget,
                layer,
                size,
                at,
                configured: false,
                drawn: None,
            });
        }
    }

    fn draw_widget(&mut self, widget: Widget) {
        let Some(hud) = &mut self.hud else { return };
        let scale = hud.scale.max(1);
        let Some(host) = hud.hosts.iter_mut().find(|h| h.widget == widget) else {
            return;
        };
        if !host.configured || hud.panel.size(widget) != host.size {
            return;
        }
        let Some(pixmap) = hud.panel.render(widget, scale as f32) else {
            return;
        };
        let hash = pixmap_hash(&pixmap, scale);
        if host.drawn == Some(hash) {
            return;
        }
        host.drawn = Some(hash);
        present(&mut self.pool, &host.layer, &pixmap, scale);
    }

    fn draw_hud(&mut self) {
        let shown: Vec<Widget> = self.hud.as_ref().map_or(Vec::new(), |hud| {
            hud.hosts.iter().map(|h| h.widget).collect()
        });
        for widget in shown {
            self.draw_widget(widget);
        }
    }

    fn move_widget(&mut self, widget: Widget, at: [i32; 2]) {
        let Some(hud) = &mut self.hud else { return };
        let screen = hud.screen;
        let Some(host) = hud.hosts.iter_mut().find(|h| h.widget == widget) else {
            return;
        };
        let at = [
            at[0].clamp(0, (screen.0 - host.size.0 as i32).max(0)),
            at[1].clamp(0, (screen.1 - host.size.1 as i32).max(0)),
        ];
        if at == host.at {
            return;
        }
        host.at = at;
        host.layer.set_margin(at[1], 0, 0, at[0]);
        host.layer.commit();
    }

    fn flush_drag(&mut self) {
        let Some(drag) = &mut self.drag else { return };
        if !drag.pending || !drag.live {
            return;
        }
        drag.pending = false;
        let (widget, at) = (drag.widget, drag.target());
        self.last_move = Instant::now();
        self.move_widget(widget, at);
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
                app.flush_drag();
                TimeoutAction::Drop
            })
            .is_ok()
        {
            self.flush_scheduled = true;
        }
    }

    fn schedule_animation(&mut self) {
        if self.animation_scheduled || !self.hud.as_ref().is_some_and(|h| h.panel.animating()) {
            return;
        }
        let Some(handle) = &self.loop_handle else {
            return;
        };
        let timer = Timer::from_duration(ANIMATION_FRAME);
        if handle
            .insert_source(timer, |_, _, app: &mut OverlayApp| {
                let Some(hud) = &mut app.hud else {
                    app.animation_scheduled = false;
                    return TimeoutAction::Drop;
                };
                let eval = hud.panel.eval_moving();
                let thinking = hud.panel.shows_thinking();
                let more = hud.panel.animate();
                let fast = hud.panel.eval_moving();
                for widget in [Widget::Position, Widget::Engine, Widget::Panel] {
                    if widgets::animated(widget, eval, thinking) {
                        app.draw_widget(widget);
                    }
                }
                if !more {
                    app.animation_scheduled = false;
                    return TimeoutAction::Drop;
                }
                TimeoutAction::ToDuration(if fast {
                    ANIMATION_FRAME
                } else {
                    THINKING_FRAME
                })
            })
            .is_ok()
        {
            self.animation_scheduled = true;
        }
    }

    fn set_cursor(&mut self, force: bool) {
        let Some(device) = &self.cursor else { return };
        let over = match (self.pointer_widget, &self.hud) {
            (Some(widget), Some(hud)) => hud.panel.over_target(widget),
            _ => false,
        };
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
            _ => {}
        }
        if let Some(hud) = &mut self.hud {
            if let PanelAction::Setting(setting) = action {
                hud.panel.apply(setting);
            }
            (hud.on_action)(action);
        }
    }

    fn status(&mut self, status: PanelStatus) {
        let Some(hud) = &mut self.hud else { return };
        let old = hud.panel.status.clone();
        if !hud.panel.set_status(status) {
            return;
        }
        let changed: Vec<Widget> = hud
            .hosts
            .iter()
            .map(|h| h.widget)
            .filter(|w| widgets::changed(*w, &old, &hud.panel.status))
            .collect();
        self.sync_hud();
        for widget in changed {
            self.draw_widget(widget);
        }
        self.schedule_animation();
    }
}

const BTN_LEFT: u32 = 0x110;

const DRAG_START: f64 = 4.0;

const MOVE_EVERY: Duration = Duration::from_millis(8);

const ANIMATION_FRAME: Duration = Duration::from_millis(16);

const THINKING_FRAME: Duration = Duration::from_millis(50);

fn present(pool: &mut SlotPool, layer: &LayerSurface, pixmap: &Pixmap, scale: i32) {
    let w = pixmap.width();
    let h = pixmap.height();
    let stride = w as i32 * 4;
    let (buffer, canvas) =
        match pool.create_buffer(w as i32, h as i32, stride, wl_shm::Format::Argb8888) {
            Ok(b) => b,
            Err(e) => {
                crate::warning!("warning: could not allocate an overlay buffer: {e}");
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
        crate::warning!("warning: could not attach the overlay buffer: {e}");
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
        if self.widget_of(surface).is_some() {
            if let Some(hud) = &mut self.hud
                && hud.scale != new_factor
            {
                hud.scale = new_factor;
                self.draw_hud();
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

    fn update_output(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        let hz = self
            .output_state
            .info(&output)
            .and_then(|info| refresh_hz(&info));
        let Some(hud) = &mut self.hud else { return };
        if hud.output.as_ref() != Some(&output) || !hud.panel.set_display_hz(hz) {
            return;
        }
        for widget in [Widget::Performance, Widget::Settings, Widget::Panel] {
            self.draw_widget(widget);
        }
    }

    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        if let Some(hud) = &mut self.hud
            && hud.output.as_ref() == Some(&output)
        {
            hud.hosts.clear();
            hud.output = None;
        }
    }
}

impl LayerShellHandler for OverlayApp {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if let Some(widget) = self.widget_of(layer.wl_surface()) {
            if let Some(hud) = &mut self.hud {
                hud.hosts.retain(|h| h.widget != widget);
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
        if let Some(widget) = self.widget_of(layer.wl_surface()) {
            if let Some(hud) = &mut self.hud
                && let Some(host) = hud.hosts.iter_mut().find(|h| h.widget == widget)
            {
                host.configured = true;
                host.drawn = None;
            }
            self.draw_widget(widget);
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
        if capability != Capability::Pointer || self.pointer.is_some() || self.hud.is_none() {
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
        let mut redraw: Vec<Widget> = Vec::new();
        let mut entered = false;
        let mut clicked = false;
        let mut actions = Vec::new();
        for event in events {
            let Some(widget) = self.widget_of(&event.surface) else {
                continue;
            };
            let (x, y) = event.position;
            match event.kind {
                PointerEventKind::Enter { serial } => {
                    self.pointer_serial = serial;
                    self.pointer_widget = Some(widget);
                    entered = true;
                    if let Some(hud) = &mut self.hud
                        && hud.panel.hover_at(widget, x, y)
                    {
                        redraw.push(widget);
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.pointer_widget == Some(widget) {
                        self.pointer_widget = None;
                    }
                    if self.drag.is_none()
                        && let Some(hud) = &mut self.hud
                        && hud.panel.leave(widget)
                    {
                        redraw.push(widget);
                    }
                }
                PointerEventKind::Motion { .. } => {
                    self.pointer_widget = Some(widget);
                    if let Some(drag) = &mut self.drag {
                        if !drag.live && drag.widget == widget {
                            drag.total = (x - drag.grab.0, y - drag.grab.1);
                            drag.moved |= drag.total.0.hypot(drag.total.1) >= DRAG_START;
                        }
                    } else if let Some(hud) = &mut self.hud {
                        let slid = hud.panel.slide(widget, x);
                        if hud.panel.hover_at(widget, x, y) || slid {
                            redraw.push(widget);
                        }
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let live = self.relative_pointer.is_some();
                    let Some(hud) = &mut self.hud else {
                        continue;
                    };
                    let start = hud
                        .hosts
                        .iter()
                        .find(|h| h.widget == widget)
                        .map_or([0, 0], |h| h.at);
                    match hud.panel.press(widget, x, y) {
                        Press::Handle => {
                            self.drag = Some(Drag {
                                widget,
                                grab: (x, y),
                                start,
                                total: (0.0, 0.0),
                                moved: false,
                                live,
                                pending: false,
                            });
                        }
                        Press::Slider => redraw.push(widget),
                        Press::Button | Press::Nothing => {}
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.flush_drag();
                    let drag = self.drag.take();
                    let Some(hud) = &mut self.hud else {
                        continue;
                    };
                    match drag {
                        Some(d) if d.moved => {
                            hud.panel.cancel_press(d.widget);
                            let at = if d.live {
                                hud.hosts
                                    .iter()
                                    .find(|h| h.widget == d.widget)
                                    .map_or(d.target(), |h| h.at)
                            } else {
                                d.target()
                            };
                            let at = hud.panel.settle(d.widget, at, hud.screen, hud.board);
                            actions.push(PanelAction::Setting(Setting::Place(d.widget, Some(at))));
                        }
                        _ => {
                            if let Some(action) = hud.panel.release(widget, x, y) {
                                actions.push(action);
                            }
                        }
                    }
                    hud.panel.hover_at(widget, x, y);
                    clicked = true;
                }
                _ => {}
            }
        }
        self.set_cursor(entered);
        for action in actions {
            self.panel_action(action);
        }
        if clicked {
            self.sync_hud();
            self.draw_hud();
        } else {
            redraw.dedup();
            for widget in redraw {
                self.draw_widget(widget);
            }
        }
        self.schedule_animation();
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
            self.flush_drag();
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
    let hud = on_panel.map(|on_action| Hud {
        panel: Panel::new(
            PanelSettings::from_config(config),
            PanelStatus::starting(config.side),
        ),
        hosts: Vec::new(),
        scale: 1,
        output: None,
        screen: (1920, 1080),
        board: config.board_rect(),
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
        pointer_widget: None,
        hud,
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
                    Err(e) => crate::warning!("warning: {e:#}"),
                }
            }
            ChannelEvent::Msg(OverlayMsg::Status(status)) => app.status(*status),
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
    use crate::config::Side;
    use shakmaty::Square;

    fn full(from: Square, to: Square, arrow: bool) -> Mark {
        Mark { from, to, arrow }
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
    fn hints_show_only_when_visible_and_on() {
        let mut scene = Scene::empty(Side::White);
        assert!(scene.marks().is_empty());
        scene.best = Some((Square::E2, Square::E4));
        assert_eq!(scene.marks(), vec![full(Square::E2, Square::E4, false)]);
        scene.arrows = true;
        assert!(scene.marks()[0].arrow);
        scene.hints = false;
        assert!(scene.marks().is_empty());
        scene.hints = true;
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
