use crate::calibration::{Homography, cell_square, looks_like_a_board};
use crate::capture::Frame;
use crate::config::{DetectionConfig, Side};
use anyhow::{Context, Result, bail};
use image::{Rgb, RgbImage};
use shakmaty::{Bitboard, Board, Color, Piece, Role, Setup, Square};
use std::fs;
use std::path::{Path, PathBuf};

pub const FLAT_SQUARE: u32 = 64;

pub const FLAT_SIZE: u32 = FLAT_SQUARE * 8;

pub const FEATURE: usize = 32;

pub const FEATURE_BOARD: usize = FEATURE * 8;

const FEATURE_PIXELS: usize = FEATURE * FEATURE;

const MISMATCH: f32 = 120.0;

const MIN_VALID: f32 = 0.25;

const BACKGROUND_RADIUS: f32 = 48.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Empty,
    Piece(Piece),
    Unknown,
}

impl Cell {
    pub fn symbol(self) -> char {
        match self {
            Cell::Empty => '.',
            Cell::Piece(p) => p.char(),
            Cell::Unknown => '?',
        }
    }
}

#[derive(Clone, Debug)]
pub struct Detection {
    pub cells: [Cell; 64],
    pub distances: [f32; 64],
    pub runner_up: [f32; 64],
}

impl Detection {
    pub fn cell(&self, col: usize, row: usize) -> Cell {
        self.cells[row * 8 + col]
    }
}

const RIM: usize = 2;

pub fn square_mask(label_corners: bool) -> Vec<bool> {
    let mut mask = vec![true; FEATURE_PIXELS];
    let f = FEATURE as f32;
    for y in 0..FEATURE {
        for x in 0..FEATURE {
            let cx = (x as f32 + 0.5) / f;
            let cy = (y as f32 + 0.5) / f;
            let rim = x < RIM || y < RIM || x >= FEATURE - RIM || y >= FEATURE - RIM;
            let top_left = cx < 0.2 && cy < 0.26;
            let bottom_right = cx > 0.84 && cy > 0.76;
            if rim || (label_corners && (top_left || bottom_right)) {
                mask[y * FEATURE + x] = false;
            }
        }
    }
    mask
}

fn downsample(img: &RgbImage, x0: u32, y0: u32) -> Vec<[f32; 3]> {
    let step = FLAT_SQUARE / FEATURE as u32;
    let inv = 1.0 / (step * step) as f32;
    let mut out = Vec::with_capacity(FEATURE_PIXELS);
    for y in 0..FEATURE as u32 {
        for x in 0..FEATURE as u32 {
            let mut acc = [0.0f32; 3];
            for dy in 0..step {
                for dx in 0..step {
                    let p = img.get_pixel(x0 + x * step + dx, y0 + y * step + dy).0;
                    for i in 0..3 {
                        acc[i] += p[i] as f32;
                    }
                }
            }
            out.push(acc.map(|v| v * inv));
        }
    }
    out
}

fn l1(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs()
}

fn background(rgb: &[[f32; 3]], valid: &[bool]) -> [f32; 3] {
    let mut hist = vec![0u32; 4096];
    for (p, _) in rgb.iter().zip(valid).filter(|(_, v)| **v) {
        let q = |v: f32| (v.clamp(0.0, 255.0) as usize) >> 4;
        hist[(q(p[0]) << 8) | (q(p[1]) << 4) | q(p[2])] += 1;
    }
    let best = hist
        .iter()
        .enumerate()
        .max_by_key(|(_, n)| **n)
        .map(|(i, _)| i)
        .unwrap_or(0);
    let center = [
        ((best >> 8) * 16 + 8) as f32,
        (((best >> 4) & 15) * 16 + 8) as f32,
        ((best & 15) * 16 + 8) as f32,
    ];
    let mut acc = [0.0f32; 3];
    let mut n = 0.0f32;
    for (p, _) in rgb.iter().zip(valid).filter(|(_, v)| **v) {
        if l1(*p, center) < BACKGROUND_RADIUS {
            for i in 0..3 {
                acc[i] += p[i];
            }
            n += 1.0;
        }
    }
    if n == 0.0 { center } else { acc.map(|v| v / n) }
}

#[derive(Clone, Debug)]
pub struct Patch {
    rgb: Vec<[f32; 3]>,
    valid: Vec<bool>,
    fg: Vec<bool>,
    pub fg_fraction: f32,
    pub valid_fraction: f32,
    pub fg_luma: f32,
}

impl Patch {
    fn new(
        rgb: Vec<[f32; 3]>,
        valid: Vec<bool>,
        threshold: f32,
        palette: Option<(&Palette, bool)>,
    ) -> Patch {
        let fg: Vec<bool> = match palette.filter(|(pal, light)| pal.is_known(*light)) {
            Some((pal, light)) => {
                let ring = ring_median(&rgb, &valid);
                let reference = pal.median(light);
                let mut shift = [0.0f32; 3];
                if l1(ring, reference) > 30.0 {
                    for c in 0..3 {
                        shift[c] = ring[c] - reference[c];
                    }
                }
                rgb.iter()
                    .zip(&valid)
                    .map(|(p, v)| {
                        let q = [p[0] - shift[0], p[1] - shift[1], p[2] - shift[2]];
                        *v && !pal.contains(light, q)
                    })
                    .collect()
            }
            None => {
                let bg = background(&rgb, &valid);
                rgb.iter()
                    .zip(&valid)
                    .map(|(p, v)| *v && l1(*p, bg) > threshold)
                    .collect()
            }
        };
        let valid_count = valid.iter().filter(|v| **v).count();
        let fg_count = fg.iter().filter(|v| **v).count();
        let luma_sum: f32 = rgb
            .iter()
            .zip(&fg)
            .filter(|(_, f)| **f)
            .map(|(p, _)| 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2])
            .sum();
        Patch {
            fg_fraction: if valid_count == 0 {
                0.0
            } else {
                fg_count as f32 / valid_count as f32
            },
            valid_fraction: valid_count as f32 / FEATURE_PIXELS as f32,
            fg_luma: if fg_count == 0 {
                0.0
            } else {
                luma_sum / fg_count as f32
            },
            rgb,
            valid,
            fg,
        }
    }

    fn empty_distance(&self) -> f32 {
        MISMATCH * self.fg_fraction
    }

    fn distance(&self, tpl: &Patch) -> Option<f32> {
        let f = FEATURE as i32;
        let mut best: Option<f32> = None;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let mut sum = 0.0f32;
                let mut n = 0u32;
                for y in 0..f {
                    let ty = y + dy;
                    if !(0..f).contains(&ty) {
                        continue;
                    }
                    for x in 0..f {
                        let tx = x + dx;
                        if !(0..f).contains(&tx) {
                            continue;
                        }
                        let i = (y * f + x) as usize;
                        let j = (ty * f + tx) as usize;
                        if !self.valid[i] || !tpl.valid[j] {
                            continue;
                        }
                        n += 1;
                        sum += match (self.fg[i], tpl.fg[j]) {
                            (true, true) => l1(self.rgb[i], tpl.rgb[j]) / 3.0,
                            (false, false) => 0.0,
                            _ => MISMATCH,
                        };
                    }
                }
                if n as f32 >= MIN_VALID * FEATURE_PIXELS as f32 {
                    let d = sum / n as f32;
                    best = Some(best.map_or(d, |b: f32| b.min(d)));
                }
            }
        }
        best
    }
}

pub fn square_patch(
    flat: &RgbImage,
    col: usize,
    row: usize,
    base_mask: &[bool],
    threshold: f32,
    palette: &Palette,
) -> Patch {
    let rgb = downsample(flat, col as u32 * FLAT_SQUARE, row as u32 * FLAT_SQUARE);
    let valid = cell_valid(col, row, base_mask, None);
    Patch::new(
        rgb,
        valid,
        threshold,
        Some((palette, is_light_cell(col, row))),
    )
}

fn cell_valid(col: usize, row: usize, base_mask: &[bool], overlay: Option<&[bool]>) -> Vec<bool> {
    let mut valid = base_mask.to_vec();
    if let Some(overlay) = overlay {
        for y in 0..FEATURE {
            for x in 0..FEATURE {
                let gx = col * FEATURE + x;
                let gy = row * FEATURE + y;
                if overlay[gy * FEATURE_BOARD + gx] {
                    valid[y * FEATURE + x] = false;
                }
            }
        }
    }
    valid
}

fn overlay_signature(col: usize, row: usize, overlay: Option<&[bool]>) -> u64 {
    let Some(overlay) = overlay else { return 0 };
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for y in 0..FEATURE {
        for x in 0..FEATURE {
            let bit = overlay[(row * FEATURE + y) * FEATURE_BOARD + col * FEATURE + x] as u64;
            hash = (hash ^ (bit + ((y * FEATURE + x) as u64) * 2)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

const PALETTE_LEVELS: usize = 32;

const PALETTE_SQUARES: u8 = 3;

#[derive(Clone, Debug, Default)]
pub struct Palette {
    light: Vec<bool>,
    dark: Vec<bool>,
    light_median: [f32; 3],
    dark_median: [f32; 3],
}

fn channel_median(pixels: &[[f32; 3]]) -> [f32; 3] {
    let mut out = [0.0; 3];
    if pixels.is_empty() {
        return out;
    }
    for (c, value) in out.iter_mut().enumerate() {
        let mut v: Vec<f32> = pixels.iter().map(|p| p[c]).collect();
        v.sort_by(f32::total_cmp);
        *value = v[v.len() / 2];
    }
    out
}

fn ring_median(rgb: &[[f32; 3]], valid: &[bool]) -> [f32; 3] {
    let band = FEATURE * 5 / 32;
    let pixels: Vec<[f32; 3]> = rgb
        .iter()
        .zip(valid)
        .enumerate()
        .filter(|(i, (_, v))| {
            let (x, y) = (i % FEATURE, i / FEATURE);
            **v && (y < band || x < band || x >= FEATURE - band)
        })
        .map(|(_, (p, _))| *p)
        .collect();
    channel_median(&pixels)
}

fn palette_bin(p: [f32; 3]) -> [i32; 3] {
    p.map(|v| (v.clamp(0.0, 255.0) as i32 * PALETTE_LEVELS as i32) / 256)
}

fn palette_index(b: [i32; 3]) -> Option<usize> {
    let n = PALETTE_LEVELS as i32;
    if b.iter().any(|v| !(0..n).contains(v)) {
        return None;
    }
    Some(((b[0] * n + b[1]) * n + b[2]) as usize)
}

impl Palette {
    pub fn learn(squares: &[(bool, Vec<[f32; 3]>)], mask: &[bool]) -> Palette {
        let size = PALETTE_LEVELS.pow(3);
        let mut seen = [vec![0u8; size], vec![0u8; size]];
        let mut samples: [Vec<[f32; 3]>; 2] = [Vec::new(), Vec::new()];
        for (light, rgb) in squares {
            samples[*light as usize]
                .extend(rgb.iter().zip(mask).filter(|(_, m)| **m).map(|(p, _)| *p));
            let mut here = vec![false; size];
            for (p, _) in rgb.iter().zip(mask).filter(|(_, m)| **m) {
                if let Some(i) = palette_index(palette_bin(*p)) {
                    here[i] = true;
                }
            }
            let counts = &mut seen[*light as usize];
            for (count, present) in counts.iter_mut().zip(here) {
                if present {
                    *count = count.saturating_add(1);
                }
            }
        }
        let [dark, light] = seen.map(|counts| {
            counts
                .into_iter()
                .map(|c| c >= PALETTE_SQUARES)
                .collect::<Vec<bool>>()
        });
        Palette {
            light,
            dark,
            light_median: channel_median(&samples[1]),
            dark_median: channel_median(&samples[0]),
        }
    }

    fn is_known(&self, light: bool) -> bool {
        let bins = if light { &self.light } else { &self.dark };
        bins.iter().any(|b| *b)
    }

    fn median(&self, light: bool) -> [f32; 3] {
        if light {
            self.light_median
        } else {
            self.dark_median
        }
    }

    fn contains(&self, light: bool, p: [f32; 3]) -> bool {
        let bins = if light { &self.light } else { &self.dark };
        if bins.is_empty() {
            return false;
        }
        let b = palette_bin(p);
        for dr in -1..=1 {
            for dg in -1..=1 {
                for db in -1..=1 {
                    if let Some(i) = palette_index([b[0] + dr, b[1] + dg, b[2] + db])
                        && bins[i]
                    {
                        return true;
                    }
                }
            }
        }
        false
    }
}

fn is_light_cell(col: usize, row: usize) -> bool {
    (col + row).is_multiple_of(2)
}

#[derive(Clone, Copy)]
struct Tap {
    index: u32,
    fx: u16,
    fy: u16,
}

pub struct Flattener {
    taps: Vec<Tap>,
    per_pixel: usize,
    stride: usize,
    key: FrameKey,
}

type FrameKey = (u32, u32, [u64; 4]);

fn frame_key(frame: &Frame) -> FrameKey {
    (
        frame.image.width(),
        frame.image.height(),
        [
            frame.origin[0].to_bits(),
            frame.origin[1].to_bits(),
            frame.scale[0].to_bits(),
            frame.scale[1].to_bits(),
        ],
    )
}

impl Flattener {
    pub fn new(frame: &Frame, h: &Homography) -> Flattener {
        let corners =
            [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|p| frame.to_pixel(h.apply(p)));
        let longest = (0..4)
            .map(|i| {
                let a = corners[i];
                let b = corners[(i + 1) % 4];
                ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
            })
            .fold(0.0, f64::max);
        let k = (longest / FLAT_SIZE as f64).ceil().clamp(1.0, 3.0) as usize;
        let w = frame.image.width().max(2) as usize;
        let hgt = frame.image.height().max(2) as usize;
        let n = FLAT_SIZE as f64;
        let offsets: Vec<f64> = (0..k).map(|s| (s as f64 + 0.5) / k as f64).collect();
        let mut taps = Vec::with_capacity(FLAT_SIZE as usize * FLAT_SIZE as usize * k * k);
        for py in 0..FLAT_SIZE as usize {
            for px in 0..FLAT_SIZE as usize {
                for oy in &offsets {
                    for ox in &offsets {
                        let u = (px as f64 + ox) / n;
                        let v = (py as f64 + oy) / n;
                        let s = frame.to_pixel(h.apply([u, v]));
                        let x = (s[0] - 0.5).clamp(0.0, (w - 1) as f64);
                        let y = (s[1] - 0.5).clamp(0.0, (hgt - 1) as f64);
                        let x0 = (x.floor() as usize).min(w - 2);
                        let y0 = (y.floor() as usize).min(hgt - 2);
                        taps.push(Tap {
                            index: ((y0 * w + x0) * 4) as u32,
                            fx: ((x - x0 as f64) * 256.0).round() as u16,
                            fy: ((y - y0 as f64) * 256.0).round() as u16,
                        });
                    }
                }
            }
        }
        Flattener {
            taps,
            per_pixel: k * k,
            stride: w * 4,
            key: frame_key(frame),
        }
    }

    pub fn fits(&self, frame: &Frame) -> bool {
        self.key == frame_key(frame)
    }

    pub fn flatten(&self, frame: &Frame) -> RgbImage {
        let data = frame.image.as_raw();
        let mut out = RgbImage::new(FLAT_SIZE, FLAT_SIZE);
        let buffer: &mut [u8] = &mut out;
        let divisor = (self.per_pixel as u32) * 65536;
        for (pixel, taps) in buffer
            .chunks_exact_mut(3)
            .zip(self.taps.chunks_exact(self.per_pixel))
        {
            let mut acc = [0u32; 3];
            for tap in taps {
                let i00 = tap.index as usize;
                let i10 = i00 + 4;
                let i01 = i00 + self.stride;
                let i11 = i01 + 4;
                let fx = tap.fx as u32;
                let fy = tap.fy as u32;
                let w00 = (256 - fx) * (256 - fy);
                let w10 = fx * (256 - fy);
                let w01 = (256 - fx) * fy;
                let w11 = fx * fy;
                for (c, value) in acc.iter_mut().enumerate() {
                    *value += data[i00 + c] as u32 * w00
                        + data[i10 + c] as u32 * w10
                        + data[i01 + c] as u32 * w01
                        + data[i11 + c] as u32 * w11;
                }
            }
            for (out_value, value) in pixel.iter_mut().zip(acc) {
                *out_value = ((value + divisor / 2) / divisor).min(255) as u8;
            }
        }
        out
    }
}

pub fn flatten(frame: &Frame, h: &Homography) -> RgbImage {
    Flattener::new(frame, h).flatten(frame)
}

pub fn board_in_view(flat: &RgbImage) -> bool {
    let size = FLAT_SQUARE as f64;
    looks_like_a_board(flat, 0.0, 0.0, size, size)
}

struct CacheEntry {
    rgb: Vec<[f32; 3]>,
    overlay: u64,
    result: Classified,
}

#[derive(Clone, Copy)]
struct Classified {
    cell: Cell,
    distance: f32,
    runner_up: f32,
}

pub struct Detector {
    samples: Vec<(Piece, Patch)>,
    base_mask: Vec<bool>,
    palette: Palette,
    config: DetectionConfig,
    cache: Vec<Option<CacheEntry>>,
}

impl Detector {
    pub fn new(templates: Templates, config: DetectionConfig) -> Detector {
        let base_mask = square_mask(config.mask_label_corners);
        let empty: Vec<(bool, Vec<[f32; 3]>)> = templates
            .empty
            .iter()
            .map(|(light, img)| (*light, downsample(img, 0, 0)))
            .collect();
        let palette = Palette::learn(&empty, &base_mask);
        let threshold = config.foreground_threshold as f32;
        let samples = templates
            .pieces
            .into_iter()
            .map(|(piece, light, img)| {
                let rgb = downsample(&img, 0, 0);
                (
                    piece,
                    Patch::new(rgb, base_mask.clone(), threshold, Some((&palette, light))),
                )
            })
            .collect();
        Detector {
            samples,
            base_mask,
            palette,
            config,
            cache: (0..64).map(|_| None).collect(),
        }
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    pub fn detect(&mut self, flat: &RgbImage, overlay: Option<&[bool]>) -> Detection {
        let mut cells = [Cell::Unknown; 64];
        let mut distances = [0.0f32; 64];
        let mut runner_up = [0.0f32; 64];
        let threshold = self.config.foreground_threshold as f32;
        for row in 0..8 {
            for col in 0..8 {
                let index = row * 8 + col;
                let rgb = downsample(flat, col as u32 * FLAT_SQUARE, row as u32 * FLAT_SQUARE);
                let signature = overlay_signature(col, row, overlay);
                if let Some(entry) = &self.cache[index]
                    && entry.overlay == signature
                    && mean_difference(&entry.rgb, &rgb) < 1.5
                {
                    cells[index] = entry.result.cell;
                    distances[index] = entry.result.distance;
                    runner_up[index] = entry.result.runner_up;
                    continue;
                }
                let valid = cell_valid(col, row, &self.base_mask, overlay);
                let patch = Patch::new(
                    rgb.clone(),
                    valid,
                    threshold,
                    Some((&self.palette, is_light_cell(col, row))),
                );
                let result = self.classify(&patch);
                cells[index] = result.cell;
                distances[index] = result.distance;
                runner_up[index] = result.runner_up;
                self.cache[index] = Some(CacheEntry {
                    rgb,
                    overlay: signature,
                    result,
                });
            }
        }
        Detection {
            cells,
            distances,
            runner_up,
        }
    }

    fn classify(&self, patch: &Patch) -> Classified {
        if patch.valid_fraction < MIN_VALID {
            return Classified {
                cell: Cell::Unknown,
                distance: f32::INFINITY,
                runner_up: f32::INFINITY,
            };
        }
        let mut per_class: Vec<(Cell, f32)> = vec![(Cell::Empty, patch.empty_distance())];
        if patch.fg_fraction > 0.02 {
            for (piece, sample) in &self.samples {
                let Some(d) = patch.distance(sample) else {
                    continue;
                };
                match per_class
                    .iter_mut()
                    .find(|(c, _)| *c == Cell::Piece(*piece))
                {
                    Some(entry) => entry.1 = entry.1.min(d),
                    None => per_class.push((Cell::Piece(*piece), d)),
                }
            }
        }
        per_class.sort_by(|a, b| a.1.total_cmp(&b.1));
        let (cell, distance) = per_class[0];
        let runner_up = per_class.get(1).map_or(f32::INFINITY, |c| c.1);
        let cell = if distance > self.config.unknown_distance as f32 {
            Cell::Unknown
        } else {
            cell
        };
        Classified {
            cell,
            distance,
            runner_up,
        }
    }
}

fn mean_difference(a: &[[f32; 3]], b: &[[f32; 3]]) -> f32 {
    let sum: f32 = a.iter().zip(b).map(|(x, y)| l1(*x, *y)).sum();
    sum / (a.len() as f32 * 3.0)
}

fn color_name(color: Color) -> &'static str {
    match color {
        Color::White => "white",
        Color::Black => "black",
    }
}

const ROLES: [(Role, &str); 6] = [
    (Role::Pawn, "pawn"),
    (Role::Knight, "knight"),
    (Role::Bishop, "bishop"),
    (Role::Rook, "rook"),
    (Role::Queen, "queen"),
    (Role::King, "king"),
];

fn role_name(role: Role) -> &'static str {
    ROLES
        .iter()
        .find(|(r, _)| *r == role)
        .map(|(_, n)| *n)
        .unwrap_or("pawn")
}

fn template_is_light(stem: &str) -> bool {
    let mut parts = stem.split('-');
    match (parts.next(), parts.next(), parts.next()) {
        (Some("empty"), Some(shade), _) => shade == "light",
        (_, _, Some(square)) => square.parse::<Square>().is_ok_and(|sq| sq.is_light()),
        _ => false,
    }
}

fn parse_template_name(stem: &str) -> Option<Piece> {
    let mut parts = stem.split('-');
    let color = match parts.next()? {
        "white" => Color::White,
        "black" => Color::Black,
        _ => return None,
    };
    let role_text = parts.next()?;
    let role = ROLES.iter().find(|(_, n)| *n == role_text)?.0;
    Some(Piece { color, role })
}

pub struct Templates {
    pub pieces: Vec<(Piece, bool, RgbImage)>,
    pub empty: Vec<(bool, RgbImage)>,
}

pub fn load_templates(dir: &Path) -> Result<Templates> {
    let mut templates = Vec::new();
    let mut empty = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => bail!(
            "no piece templates found in {}. Run `chess-helper learn` while the game shows the starting position",
            dir.display()
        ),
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        if path.extension().and_then(|e| e.to_str()) != Some("png") {
            continue;
        }
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let piece = parse_template_name(stem);
        let light = template_is_light(stem);
        if piece.is_none() && !stem.starts_with("empty-") {
            continue;
        }
        let img = image::open(&path)
            .with_context(|| format!("reading template {}", path.display()))?
            .to_rgb8();
        if img.width() != FLAT_SQUARE || img.height() != FLAT_SQUARE {
            bail!(
                "template {} has the wrong size; run `chess-helper learn` again",
                path.display()
            );
        }
        match piece {
            Some(piece) => templates.push((piece, light, img)),
            None => empty.push((light, img)),
        }
    }
    let kinds: std::collections::HashSet<char> =
        templates.iter().map(|(p, _, _)| p.char()).collect();
    if kinds.len() < 12 {
        bail!(
            "piece templates in {} are incomplete ({} of 12 piece types). Run `chess-helper learn` at the starting position",
            dir.display(),
            kinds.len()
        );
    }
    Ok(Templates {
        pieces: templates,
        empty,
    })
}

pub fn crop_square(flat: &RgbImage, col: usize, row: usize) -> RgbImage {
    image::imageops::crop_imm(
        flat,
        col as u32 * FLAT_SQUARE,
        row as u32 * FLAT_SQUARE,
        FLAT_SQUARE,
        FLAT_SQUARE,
    )
    .to_image()
}

pub struct LearnResult {
    pub side: Side,
    pub saved: usize,
}

pub fn looks_like_start(flat: &RgbImage, config: &DetectionConfig) -> bool {
    start_check(flat, config).1.is_empty()
}

fn start_check(flat: &RgbImage, config: &DetectionConfig) -> (Vec<Patch>, Vec<String>) {
    let mask = square_mask(config.mask_label_corners);
    let threshold = config.foreground_threshold as f32;
    let empty: Vec<(bool, Vec<[f32; 3]>)> = (16..48)
        .map(|i| {
            let (col, row) = (i % 8, i / 8);
            (
                is_light_cell(col, row),
                downsample(flat, col as u32 * FLAT_SQUARE, row as u32 * FLAT_SQUARE),
            )
        })
        .collect();
    let palette = Palette::learn(&empty, &mask);
    let patches: Vec<Patch> = (0..64)
        .map(|i| square_patch(flat, i % 8, i / 8, &mask, threshold, &palette))
        .collect();
    let mut problems = Vec::new();
    for (i, patch) in patches.iter().enumerate() {
        let (col, row) = (i % 8, i / 8);
        let should_be_empty = (2..6).contains(&row);
        if should_be_empty && patch.fg_fraction > 0.06 {
            problems.push(format!("row {} col {} should be empty", row + 1, col + 1));
        }
        if !should_be_empty && patch.fg_fraction < 0.08 {
            problems.push(format!(
                "row {} col {} should hold a piece",
                row + 1,
                col + 1
            ));
        }
    }
    (patches, problems)
}

pub fn learn(
    flat: &RgbImage,
    side: Side,
    config: &DetectionConfig,
    dir: &Path,
) -> Result<LearnResult> {
    let (patches, problems) = start_check(flat, config);
    if !problems.is_empty() {
        bail!(
            "the board does not look like the starting position ({}{}). Check that the game shows the starting position and that the corners are right (`chess-helper detect --debug` saves the flattened board)",
            problems
                .iter()
                .take(4)
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
            if problems.len() > 4 { ", ..." } else { "" }
        );
    }
    let luma = |rows: [usize; 2]| -> f32 {
        let values: Vec<f32> = patches
            .iter()
            .enumerate()
            .filter(|(i, _)| rows.contains(&(i / 8)))
            .map(|(_, p)| p.fg_luma)
            .collect();
        values.iter().sum::<f32>() / values.len() as f32
    };
    let top = luma([0, 1]);
    let bottom = luma([6, 7]);
    let detected_side = if bottom > top {
        Side::White
    } else {
        Side::Black
    };
    let side = if (bottom - top).abs() > 20.0 {
        detected_side
    } else {
        side
    };
    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    for entry in fs::read_dir(dir)?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("png") {
            fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
        }
    }
    let start = Board::new();
    let mut saved = 0;
    for row in 0..8 {
        for col in 0..8 {
            let sq = cell_square(col, row, side);
            let name = match start.piece_at(sq) {
                Some(p) => format!("{}-{}-{}", color_name(p.color), role_name(p.role), sq),
                None => format!(
                    "empty-{}-{}",
                    if sq.is_light() { "light" } else { "dark" },
                    sq
                ),
            };
            let path = dir.join(format!("{name}.png"));
            crop_square(flat, col, row)
                .save(&path)
                .with_context(|| format!("writing {}", path.display()))?;
            saved += 1;
        }
    }
    Ok(LearnResult { side, saved })
}

pub fn board_from_detection(det: &Detection, side: Side) -> (Board, Vec<Square>) {
    let mut board = Board::empty();
    let mut unknown = Vec::new();
    for row in 0..8 {
        for col in 0..8 {
            let sq = cell_square(col, row, side);
            match det.cell(col, row) {
                Cell::Piece(p) => board.set_piece_at(sq, p),
                Cell::Unknown => unknown.push(sq),
                Cell::Empty => {}
            }
        }
    }
    (board, unknown)
}

pub fn setup_from_board(board: Board, turn: Color) -> Setup {
    let mut castling = Bitboard::EMPTY;
    for (color, king_sq, rooks) in [
        (Color::White, Square::E1, [Square::A1, Square::H1]),
        (Color::Black, Square::E8, [Square::A8, Square::H8]),
    ] {
        if board.piece_at(king_sq)
            != Some(Piece {
                color,
                role: Role::King,
            })
        {
            continue;
        }
        for rook in rooks {
            if board.piece_at(rook)
                == Some(Piece {
                    color,
                    role: Role::Rook,
                })
            {
                castling.add(rook);
            }
        }
    }
    let mut setup = Setup::empty();
    setup.board = board;
    setup.turn = turn;
    setup.castling_rights = castling;
    setup
}

pub fn debug_mask_image(
    flat: &RgbImage,
    base_mask: &[bool],
    threshold: f32,
    palette: &Palette,
) -> RgbImage {
    let mut out = RgbImage::new(FEATURE_BOARD as u32, FEATURE_BOARD as u32);
    for row in 0..8 {
        for col in 0..8 {
            let patch = square_patch(flat, col, row, base_mask, threshold, palette);
            for y in 0..FEATURE {
                for x in 0..FEATURE {
                    let i = y * FEATURE + x;
                    let color = if !patch.valid[i] {
                        [150, 0, 0]
                    } else if patch.fg[i] {
                        patch.rgb[i].map(|v| v as u8)
                    } else {
                        [40, 40, 40]
                    };
                    out.put_pixel(
                        (col * FEATURE + x) as u32,
                        (row * FEATURE + y) as u32,
                        Rgb(color),
                    );
                }
            }
        }
    }
    image::imageops::resize(
        &out,
        FLAT_SIZE,
        FLAT_SIZE,
        image::imageops::FilterType::Nearest,
    )
}

pub fn draw_grid(flat: &RgbImage) -> RgbImage {
    let mut out = flat.clone();
    for i in 1..8 {
        let p = i * FLAT_SQUARE;
        for t in 0..FLAT_SIZE {
            out.put_pixel(p, t, Rgb([255, 0, 255]));
            out.put_pixel(t, p, Rgb([255, 0, 255]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DetectionConfig;
    use image::{Rgb, RgbImage};
    use shakmaty::{Bitboard, Board, Color, Piece, Role, Square};

    fn synthetic_board(pieces: &[(usize, usize, [u8; 3], u32)]) -> RgbImage {
        let mut img = RgbImage::new(FLAT_SIZE, FLAT_SIZE);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let col = (x / FLAT_SQUARE) as usize;
            let row = (y / FLAT_SQUARE) as usize;
            *p = if (col + row).is_multiple_of(2) {
                Rgb([240, 217, 181])
            } else {
                Rgb([181, 136, 99])
            };
            for (pc, pr, color, radius) in pieces {
                if *pc == col && *pr == row {
                    let cx = (x % FLAT_SQUARE) as i32 - 32;
                    let cy = (y % FLAT_SQUARE) as i32 - 32;
                    if cx * cx + cy * cy < (*radius * *radius) as i32 {
                        *p = Rgb(*color);
                    }
                }
            }
        }
        img
    }

    #[test]
    fn empty_and_occupied_squares_are_separated() {
        let img = synthetic_board(&[(3, 4, [250, 250, 250], 18)]);
        let mask = square_mask(true);
        let occupied = square_patch(&img, 3, 4, &mask, 48.0, &Palette::default());
        let empty = square_patch(&img, 2, 4, &mask, 48.0, &Palette::default());
        assert!(occupied.fg_fraction > 0.2);
        assert!(empty.fg_fraction < 0.01);
    }

    #[test]
    fn classifies_by_nearest_template() {
        let white = Piece {
            color: Color::White,
            role: Role::Pawn,
        };
        let black = Piece {
            color: Color::Black,
            role: Role::Queen,
        };
        let learn = synthetic_board(&[(0, 0, [250, 250, 250], 14), (1, 0, [50, 50, 50], 24)]);
        let templates = Templates {
            pieces: vec![
                (white, true, crop_square(&learn, 0, 0)),
                (black, false, crop_square(&learn, 1, 0)),
            ],
            empty: vec![
                (false, crop_square(&learn, 2, 3)),
                (true, crop_square(&learn, 3, 3)),
            ],
        };
        let mut detector = Detector::new(templates, DetectionConfig::default());
        let board = synthetic_board(&[(5, 5, [250, 250, 250], 14), (2, 6, [50, 50, 50], 24)]);
        let det = detector.detect(&board, None);
        assert_eq!(det.cell(5, 5), Cell::Piece(white));
        assert_eq!(det.cell(2, 6), Cell::Piece(black));
        assert_eq!(det.cell(4, 4), Cell::Empty);
    }

    #[test]
    fn tinted_background_still_matches() {
        let white = Piece {
            color: Color::White,
            role: Role::Pawn,
        };
        let learn = synthetic_board(&[(0, 0, [250, 250, 250], 14)]);
        let templates = Templates {
            pieces: vec![(white, true, crop_square(&learn, 0, 0))],
            empty: Vec::new(),
        };
        let mut detector = Detector::new(templates, DetectionConfig::default());
        let mut board = synthetic_board(&[(4, 4, [250, 250, 250], 14)]);
        for (x, y, p) in board.enumerate_pixels_mut() {
            if x / FLAT_SQUARE == 4 && y / FLAT_SQUARE == 4 && p.0 != [250, 250, 250] {
                *p = Rgb([200, 210, 90]);
            }
        }
        let det = detector.detect(&board, None);
        assert_eq!(det.cell(4, 4), Cell::Piece(white));
    }

    fn add_grain(img: &mut RgbImage) {
        for (x, y, p) in img.enumerate_pixels_mut() {
            if p.0 == [250, 250, 250] || p.0 == [50, 50, 50] {
                continue;
            }
            let g = 24.0 * ((y as f32) * 0.3 + 3.0 * ((x as f32) * 0.05).sin()).sin();
            p.0 = p.0.map(|v| (v as f32 + g).clamp(0.0, 255.0) as u8);
        }
    }

    #[test]
    fn textured_board_still_reads() {
        let white = Piece {
            color: Color::White,
            role: Role::Pawn,
        };
        let black = Piece {
            color: Color::Black,
            role: Role::Queen,
        };
        let mut learn = synthetic_board(&[(0, 0, [250, 250, 250], 14), (1, 0, [50, 50, 50], 24)]);
        add_grain(&mut learn);
        let templates = Templates {
            pieces: vec![
                (white, true, crop_square(&learn, 0, 0)),
                (black, false, crop_square(&learn, 1, 0)),
            ],
            empty: (2..6)
                .flat_map(|row| (0..8).map(move |col| (col, row)))
                .map(|(col, row)| (is_light_cell(col, row), crop_square(&learn, col, row)))
                .collect(),
        };
        let mut detector = Detector::new(templates, DetectionConfig::default());
        let mut board = synthetic_board(&[(5, 5, [250, 250, 250], 14), (2, 6, [50, 50, 50], 24)]);
        add_grain(&mut board);
        let det = detector.detect(&board, None);
        assert_eq!(det.cell(5, 5), Cell::Piece(white));
        assert_eq!(det.cell(2, 6), Cell::Piece(black));
        assert_eq!(det.cell(4, 4), Cell::Empty);
        assert_eq!(det.cell(3, 2), Cell::Empty);
    }

    #[test]
    fn sees_whether_the_board_is_in_view() {
        let board = synthetic_board(&[(3, 4, [250, 250, 250], 18), (0, 0, [50, 50, 50], 22)]);
        assert!(board_in_view(&board));
        let shifted = RgbImage::from_fn(FLAT_SIZE, FLAT_SIZE, |x, y| {
            *board.get_pixel((x + FLAT_SQUARE / 2) % FLAT_SIZE, y)
        });
        assert!(!board_in_view(&shifted));
        let blank = RgbImage::from_pixel(FLAT_SIZE, FLAT_SIZE, Rgb([30, 30, 30]));
        assert!(!board_in_view(&blank));
    }

    #[test]
    fn template_names_roundtrip() {
        assert_eq!(
            parse_template_name("black-knight-g8"),
            Some(Piece {
                color: Color::Black,
                role: Role::Knight
            })
        );
        assert_eq!(parse_template_name("empty-light-e4"), None);
    }

    #[test]
    fn setup_infers_castling() {
        let setup = setup_from_board(Board::new(), Color::White);
        assert_eq!(setup.castling_rights, Bitboard::CORNERS);
        let mut board = Board::new();
        board.discard_piece_at(Square::E8);
        board.set_piece_at(
            Square::F8,
            Piece {
                color: Color::Black,
                role: Role::King,
            },
        );
        let setup = setup_from_board(board, Color::White);
        assert!(setup.castling_rights.contains(Square::A1));
        assert!(!setup.castling_rights.contains(Square::A8));
    }
}
