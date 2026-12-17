use crate::capture::Frame;
use crate::config::{
    CaptureConfig, Config, DetectionConfig, EngineConfig, OverlayConfig, PanelConfig, Side,
    config_path,
};
use anyhow::{Context, Result, anyhow, bail};
use image::{GenericImageView, Pixel, RgbaImage};
use shakmaty::Square;
use std::io::{self, Write};
use std::process::Command;
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Homography(pub [f64; 9]);

impl Homography {
    pub fn from_quad(src: &[[f64; 2]; 4], dst: &[[f64; 2]; 4]) -> Option<Homography> {
        let mut m = [[0.0f64; 9]; 8];
        for (i, (s, d)) in src.iter().zip(dst).enumerate() {
            let [u, v] = *s;
            let [x, y] = *d;
            m[2 * i] = [u, v, 1.0, 0.0, 0.0, 0.0, -u * x, -v * x, x];
            m[2 * i + 1] = [0.0, 0.0, 0.0, u, v, 1.0, -u * y, -v * y, y];
        }
        for col in 0..8 {
            let pivot = (col..8).max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))?;
            if m[pivot][col].abs() < 1e-12 {
                return None;
            }
            m.swap(col, pivot);
            let pivot_row = m[col];
            for (r, row) in m.iter_mut().enumerate() {
                if r == col {
                    continue;
                }
                let f = row[col] / pivot_row[col];
                if f != 0.0 {
                    for (k, value) in row.iter_mut().enumerate().skip(col) {
                        *value -= f * pivot_row[k];
                    }
                }
            }
        }
        let mut h = [0.0; 9];
        for (i, row) in m.iter().enumerate() {
            h[i] = row[8] / row[i];
        }
        h[8] = 1.0;
        h.iter().all(|v| v.is_finite()).then_some(Homography(h))
    }

    pub fn unit_square_to(dst: &[[f64; 2]; 4]) -> Option<Homography> {
        Homography::from_quad(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], dst)
    }

    pub fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        let h = &self.0;
        let w = h[6] * p[0] + h[7] * p[1] + h[8];
        [
            (h[0] * p[0] + h[1] * p[1] + h[2]) / w,
            (h[3] * p[0] + h[4] * p[1] + h[5]) / w,
        ]
    }
}

pub fn validate_quad(q: &[[f64; 2]; 4]) -> Result<()> {
    let mut sign = 0.0f64;
    for i in 0..4 {
        let a = q[i];
        let b = q[(i + 1) % 4];
        let c = q[(i + 2) % 4];
        let cross = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        if cross.abs() < 1.0 {
            bail!("the board corners are degenerate (three corners lie on one line)");
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            bail!(
                "the board corners are not in order; pick them as top-left, top-right, bottom-right, bottom-left"
            );
        }
    }
    if sign < 0.0 {
        bail!(
            "the board corners go counter-clockwise; pick them as top-left, top-right, bottom-right, bottom-left"
        );
    }
    let area = 0.5
        * (0..4)
            .map(|i| {
                let a = q[i];
                let b = q[(i + 1) % 4];
                a[0] * b[1] - b[0] * a[1]
            })
            .sum::<f64>()
            .abs();
    if area < 64.0 * 64.0 {
        bail!("the board is too small on screen ({area:.0} px²); pick the four outer corners");
    }
    Ok(())
}

pub fn cell_square(col: usize, row: usize, side: Side) -> Square {
    let index = match side {
        Side::White => col + 8 * (7 - row),
        Side::Black => (7 - col) + 8 * row,
    };
    Square::new(index as u32)
}

pub fn square_cell(sq: Square, side: Side) -> (usize, usize) {
    let file = u32::from(sq.file()) as usize;
    let rank = u32::from(sq.rank()) as usize;
    match side {
        Side::White => (file, 7 - rank),
        Side::Black => (7 - file, rank),
    }
}

pub fn parse_corners(text: &str) -> Result<[[f64; 2]; 4]> {
    let points: Vec<[f64; 2]> = text
        .split(|c: char| c == ';' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(parse_point)
        .collect::<Result<_>>()?;
    points.try_into().map_err(|v: Vec<[f64; 2]>| {
        anyhow!(
            "expected 4 corners like \"x,y x,y x,y x,y\", got {}",
            v.len()
        )
    })
}

fn parse_point(s: &str) -> Result<[f64; 2]> {
    let (x, y) = s
        .split_once(',')
        .ok_or_else(|| anyhow!("bad point {s:?}, expected x,y"))?;
    Ok([
        x.trim()
            .parse()
            .with_context(|| format!("bad x in {s:?}"))?,
        y.trim()
            .parse()
            .with_context(|| format!("bad y in {s:?}"))?,
    ])
}

const EDGE_STEP: i32 = 40;

fn edge_profiles(image: &RgbaImage) -> (Vec<u32>, Vec<u32>) {
    let w = image.width() as usize;
    let h = image.height() as usize;
    let data = image.as_raw();
    let pixel = |x: usize, y: usize| -> [i32; 3] {
        let i = (y * w + x) * 4;
        [data[i] as i32, data[i + 1] as i32, data[i + 2] as i32]
    };
    let step = |a: [i32; 3], b: [i32; 3]| {
        (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs() > EDGE_STEP
    };
    let mut columns = vec![0u32; w + 1];
    let mut rows = vec![0u32; h + 1];
    for (y, row_count) in rows.iter_mut().enumerate().take(h) {
        for (x, column_count) in columns.iter_mut().enumerate().take(w) {
            let here = pixel(x, y);
            if x > 0 && step(here, pixel(x - 1, y)) {
                *column_count += 1;
            }
            if y > 0 && step(here, pixel(x, y - 1)) {
                *row_count += 1;
            }
        }
    }
    (columns, rows)
}

fn widened(profile: &[u32]) -> Vec<u32> {
    (0..profile.len())
        .map(|i| {
            let lo = i.saturating_sub(1);
            let hi = (i + 1).min(profile.len() - 1);
            profile[lo..=hi].iter().copied().max().unwrap_or(0)
        })
        .collect()
}

const STARTS_PER_SIZE: usize = 3;

const CANDIDATES_CHECKED: usize = 300;

const CELLS_NEEDED: usize = 56;

fn grid_score(profile: &[u32], start: usize, size: f64) -> i64 {
    let at = |k: f64| profile[(start as f64 + k * size).round() as usize] as i64;
    let lines: i64 = (0..=8).map(|k| at(k as f64)).sum();
    let middles: i64 = (0..8).map(|k| at(k as f64 + 0.5)).sum();
    lines - middles
}

fn best_starts(profile: &[u32], size: f64) -> Vec<(i64, usize)> {
    let span = 8.0 * size;
    if span + 2.0 >= profile.len() as f64 {
        return Vec::new();
    }
    let last = (profile.len() as f64 - 2.0 - span) as usize;
    let scores: Vec<(i64, usize)> = (1..=last)
        .map(|start| (grid_score(profile, start, size), start))
        .collect();
    let mut picked: Vec<(i64, usize)> = Vec::new();
    for _ in 0..STARTS_PER_SIZE {
        let next = scores
            .iter()
            .filter(|(_, start)| {
                picked
                    .iter()
                    .all(|(_, p)| (*start as f64 - *p as f64).abs() > size / 2.0)
            })
            .max();
        match next {
            Some(&candidate) if candidate.0 > 0 => picked.push(candidate),
            _ => break,
        }
    }
    picked
}

fn refine(profile: &[u32], start: f64, size: f64) -> (f64, f64) {
    let mut points = Vec::new();
    for k in 1..8 {
        let guess = start + k as f64 * size;
        let lo = (guess.round() as i64 - 3).max(0) as usize;
        let hi = ((guess.round() as i64 + 3) as usize).min(profile.len() - 1);
        let total: f64 = profile[lo..=hi].iter().map(|&v| v as f64).sum();
        if total > 0.0 {
            let centre = (lo..=hi).map(|i| i as f64 * profile[i] as f64).sum::<f64>() / total;
            points.push((k as f64, centre));
        }
    }
    if points.len() < 4 {
        return (start, size);
    }
    let n = points.len() as f64;
    let mean_k = points.iter().map(|p| p.0).sum::<f64>() / n;
    let mean_x = points.iter().map(|p| p.1).sum::<f64>() / n;
    let covariance: f64 = points.iter().map(|p| (p.0 - mean_k) * (p.1 - mean_x)).sum();
    let variance: f64 = points.iter().map(|p| (p.0 - mean_k).powi(2)).sum();
    let slope = covariance / variance;
    (mean_x - slope * mean_k, slope)
}

fn band_colour<I>(image: &I, x0: f64, y0: f64, sx: f64, sy: f64) -> [f64; 3]
where
    I: GenericImageView,
    I::Pixel: Pixel<Subpixel = u8>,
{
    let w = image.width() as i64;
    let h = image.height() as i64;
    let mut samples: Vec<(usize, [u8; 3])> = Vec::with_capacity(144);
    let mut add = |x: f64, y: f64| {
        let (xi, yi) = (x as i64, y as i64);
        if xi < 0 || yi < 0 || xi >= w || yi >= h {
            return;
        }
        let p = image.get_pixel(xi as u32, yi as u32).to_rgb().0;
        let bin = ((p[0] as usize >> 4) << 8) | ((p[1] as usize >> 4) << 4) | (p[2] as usize >> 4);
        samples.push((bin, p));
    };
    for i in 0..12 {
        let t = 0.05 + 0.9 * i as f64 / 11.0;
        for j in 0..4 {
            let d = 0.04 + 0.03 * j as f64;
            add(x0 + t * sx, y0 + d * sy);
            add(x0 + d * sx, y0 + t * sy);
            add(x0 + (1.0 - d) * sx, y0 + t * sy);
        }
    }
    samples.sort_unstable_by_key(|s| s.0);
    let best = samples
        .chunk_by(|a, b| a.0 == b.0)
        .max_by_key(|run| run.len())
        .unwrap_or(&[]);
    let n = best.len().max(1) as f64;
    [0, 1, 2].map(|c| best.iter().map(|s| s.1[c] as f64).sum::<f64>() / n)
}

pub fn looks_like_a_board<I>(image: &I, x0: f64, y0: f64, sx: f64, sy: f64) -> bool
where
    I: GenericImageView,
    I::Pixel: Pixel<Subpixel = u8>,
{
    board_cells(image, x0, y0, sx, sy) >= CELLS_NEEDED
}

fn board_cells<I>(image: &I, x0: f64, y0: f64, sx: f64, sy: f64) -> usize
where
    I: GenericImageView,
    I::Pixel: Pixel<Subpixel = u8>,
{
    let colours: Vec<[f64; 3]> = (0..64)
        .map(|i| {
            let (row, col) = (i / 8, i % 8);
            band_colour(image, x0 + col as f64 * sx, y0 + row as f64 * sy, sx, sy)
        })
        .collect();
    let median = |parity: usize| -> [f64; 3] {
        let mut out = [0.0; 3];
        for (c, value) in out.iter_mut().enumerate() {
            let mut values: Vec<f64> = colours
                .iter()
                .enumerate()
                .filter(|(i, _)| (i / 8 + i % 8) % 2 == parity)
                .map(|(_, v)| v[c])
                .collect();
            values.sort_by(f64::total_cmp);
            *value = values[values.len() / 2];
        }
        out
    };
    let l1 =
        |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs();
    let groups = [median(0), median(1)];
    if l1(groups[0], groups[1]) < 60.0 {
        return 0;
    }
    colours
        .iter()
        .enumerate()
        .filter(|(i, c)| {
            let own = (i / 8 + i % 8) % 2;
            l1(**c, groups[own]) < l1(**c, groups[1 - own])
        })
        .count()
}

pub fn find_board(frame: &Frame) -> Option<[[f64; 2]; 4]> {
    let image = &frame.image;
    let (columns, rows) = edge_profiles(image);
    let wide_columns = widened(&columns);
    let wide_rows = widened(&rows);
    let largest = (image.width().min(image.height()) as f64 - 4.0) / 8.0;
    let mut candidates: Vec<(i64, f64, usize, usize)> = Vec::new();
    let mut size = 16.0;
    while size <= largest {
        let xs = best_starts(&wide_columns, size);
        let ys = best_starts(&wide_rows, size);
        for &(score_x, x) in &xs {
            for &(score_y, y) in &ys {
                candidates.push((score_x + score_y, size, x, y));
            }
        }
        size += 0.25;
    }
    candidates.sort_by_key(|c| std::cmp::Reverse(c.0));
    let mut best: Option<(usize, i64, [f64; 4])> = None;
    for &(score, size, x, y) in candidates.iter().take(CANDIDATES_CHECKED) {
        let (x0, sx) = refine(&columns, x as f64, size);
        let (y0, sy) = refine(&rows, y as f64, size);
        if (sx - sy).abs() > 0.06 * sx.max(sy) {
            continue;
        }
        let cells = board_cells(image, x0, y0, sx, sy);
        if cells >= CELLS_NEEDED && best.is_none_or(|b| (cells, score) > (b.0, b.1)) {
            best = Some((cells, score, [x0, y0, sx, sy]));
        }
    }
    let (_, _, [x0, y0, sx, sy]) = best?;
    let to_logical = |px: f64, py: f64| -> [f64; 2] {
        [
            frame.origin[0] + px / frame.scale[0],
            frame.origin[1] + py / frame.scale[1],
        ]
    };
    Some([
        to_logical(x0, y0),
        to_logical(x0 + 8.0 * sx, y0),
        to_logical(x0 + 8.0 * sx, y0 + 8.0 * sy),
        to_logical(x0, y0 + 8.0 * sy),
    ])
}

fn pick_point(prompt: &str) -> Result<[f64; 2]> {
    println!("{prompt}");
    let output = match Command::new("slurp").args(["-p", "-f", "%x %y"]).output() {
        Ok(output) => output,
        Err(e) if e.kind() == io::ErrorKind::NotFound => bail!(
            "`slurp` was not found. Install it with `sudo pacman -S slurp`, or pass the corners with --corners \"x,y x,y x,y x,y\""
        ),
        Err(e) => return Err(e).context("failed to run slurp"),
    };
    if !output.status.success() {
        bail!("calibration cancelled (slurp did not return a point)");
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut parts = text.split_whitespace();
    let x = parts.next().and_then(|v| v.parse().ok());
    let y = parts.next().and_then(|v| v.parse().ok());
    match (x, y) {
        (Some(x), Some(y)) => Ok([x, y]),
        _ => bail!("could not understand slurp output {:?}", text.trim()),
    }
}

pub fn countdown(seconds: u64, what: &str) -> Result<()> {
    if seconds == 0 {
        return Ok(());
    }
    print!("Switch to the game now. {what} in");
    for left in (1..=seconds).rev() {
        print!(" {left}");
        io::stdout().flush()?;
        thread::sleep(Duration::from_secs(1));
    }
    println!();
    Ok(())
}

pub fn box_corners(text: &str) -> Option<[[f64; 2]; 4]> {
    let mut numbers = text.split_whitespace().map(|v| v.parse::<f64>().ok());
    let (x, y, w, h) = (
        numbers.next()??,
        numbers.next()??,
        numbers.next()??,
        numbers.next()??,
    );
    (w >= 64.0 && h >= 64.0).then_some([[x, y], [x + w, y], [x + w, y + h], [x, y + h]])
}

pub fn pick_box() -> Result<[[f64; 2]; 4]> {
    let output = match Command::new("slurp").args(["-f", "%x %y %w %h"]).output() {
        Ok(output) => output,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            bail!("slurp is not installed; run `sudo pacman -S slurp`")
        }
        Err(e) => return Err(e).context("failed to run slurp"),
    };
    if !output.status.success() {
        bail!("cancelled");
    }
    let text = String::from_utf8_lossy(&output.stdout);
    box_corners(&text).ok_or_else(|| anyhow::anyhow!("the box was too small for a board"))
}

pub fn pick_corners() -> Result<[[f64; 2]; 4]> {
    Ok([
        pick_point("1/4: click the top-left corner of the board")?,
        pick_point("2/4: click the top-right corner")?,
        pick_point("3/4: click the bottom-right corner")?,
        pick_point("4/4: click the bottom-left corner")?,
    ])
}

pub fn save_calibration(corners: [[f64; 2]; 4], side: Side) -> Result<Config> {
    validate_quad(&corners)?;
    let mut config = match Config::load() {
        Ok(existing) => existing,
        Err(_) => Config {
            corners,
            side,
            capture: CaptureConfig::default(),
            detection: DetectionConfig::default(),
            engine: EngineConfig::default(),
            overlay: OverlayConfig::default(),
            panel: PanelConfig::default(),
        },
    };
    config.corners = corners;
    config.side = side;
    config.homography()?;
    config.save()?;
    let rounded = corners.map(|c| [c[0].round(), c[1].round()]);
    println!(
        "Saved the board corners {:?} to {}",
        rounded,
        config_path()?.display()
    );
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::Frame;
    use crate::config::Side;
    use image::RgbaImage;
    use shakmaty::Square;

    #[test]
    fn a_dragged_box_becomes_the_board_corners() {
        assert_eq!(
            box_corners("100 50 800 800\n"),
            Some([[100.0, 50.0], [900.0, 50.0], [900.0, 850.0], [100.0, 850.0]])
        );
        assert_eq!(box_corners("100 50 20 20"), None);
        assert_eq!(box_corners("nothing"), None);
    }

    #[test]
    fn homography_maps_corners() {
        let quad = [[100.0, 50.0], [420.0, 60.0], [440.0, 400.0], [90.0, 380.0]];
        let h = Homography::unit_square_to(&quad).unwrap();
        let unit = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        for (u, q) in unit.iter().zip(&quad) {
            let p = h.apply(*u);
            assert!((p[0] - q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6);
        }
    }

    #[test]
    fn homography_affine_center() {
        let quad = [[0.0, 0.0], [800.0, 0.0], [800.0, 800.0], [0.0, 800.0]];
        let h = Homography::unit_square_to(&quad).unwrap();
        let p = h.apply([0.5, 0.25]);
        assert!((p[0] - 400.0).abs() < 1e-6 && (p[1] - 200.0).abs() < 1e-6);
    }

    #[test]
    fn quad_validation() {
        assert!(validate_quad(&[[0.0, 0.0], [500.0, 0.0], [500.0, 500.0], [0.0, 500.0]]).is_ok());
        assert!(validate_quad(&[[0.0, 0.0], [0.0, 500.0], [500.0, 500.0], [500.0, 0.0]]).is_err());
        assert!(validate_quad(&[[0.0, 0.0], [500.0, 500.0], [500.0, 0.0], [0.0, 500.0]]).is_err());
    }

    #[test]
    fn cells_and_squares_roundtrip() {
        for side in [Side::White, Side::Black] {
            let mut seen = std::collections::HashSet::new();
            for row in 0..8 {
                for col in 0..8 {
                    let sq = cell_square(col, row, side);
                    assert!(seen.insert(sq));
                    assert_eq!(square_cell(sq, side), (col, row));
                }
            }
        }
        assert_eq!(cell_square(0, 7, Side::White), Square::A1);
        assert_eq!(cell_square(0, 7, Side::Black), Square::H8);
        assert_eq!(cell_square(0, 0, Side::Black), Square::H1);
    }

    fn draw_board(w: u32, h: u32, x0: f64, y0: f64, size: f64, scale: f64) -> Frame {
        let mut image = RgbaImage::from_pixel(w, h, image::Rgba([25, 27, 35, 255]));
        for (x, y, p) in image.enumerate_pixels_mut() {
            if (40..300).contains(&x) && (60..700).contains(&y) {
                *p = image::Rgba([45, 48, 60, 255]);
                if y % 18 < 9 && (x / 7) % 3 != 0 {
                    *p = image::Rgba([220, 220, 220, 255]);
                }
            }
            let u = (x as f64 + 0.5 - x0) / size;
            let v = (y as f64 + 0.5 - y0) / size;
            if (0.0..8.0).contains(&u) && (0.0..8.0).contains(&v) {
                let (col, row) = (u.floor() as u32, v.floor() as u32);
                *p = if (col + row).is_multiple_of(2) {
                    image::Rgba([240, 217, 181, 255])
                } else {
                    image::Rgba([181, 136, 99, 255])
                };
                let (fu, fv) = (u.fract() - 0.5, v.fract() - 0.5);
                if !(2..6).contains(&row) && fu * fu + fv * fv < 0.09 {
                    *p = if row < 2 {
                        image::Rgba([40, 40, 40, 255])
                    } else {
                        image::Rgba([250, 250, 250, 255])
                    };
                }
            }
        }
        Frame {
            image,
            origin: [100.0, 50.0],
            scale: [scale, scale],
        }
    }

    #[test]
    fn finds_the_board_on_screen() {
        let frame = draw_board(1400, 900, 437.3, 61.8, 97.35, 1.25);
        let corners = find_board(&frame).expect("board not found");
        let want = [
            [437.3, 61.8],
            [437.3 + 8.0 * 97.35, 61.8],
            [437.3 + 8.0 * 97.35, 61.8 + 8.0 * 97.35],
            [437.3, 61.8 + 8.0 * 97.35],
        ];
        for (got, px) in corners.iter().zip(want) {
            let expected = [100.0 + px[0] / 1.25, 50.0 + px[1] / 1.25];
            assert!(
                (got[0] - expected[0]).abs() < 1.0 && (got[1] - expected[1]).abs() < 1.0,
                "got {got:?}, expected {expected:?}"
            );
        }
    }

    #[test]
    fn finds_a_small_board_next_to_text() {
        let mut frame = draw_board(1400, 900, 330.4, 300.2, 50.0, 1.0);
        for (x, y, p) in frame.image.enumerate_pixels_mut() {
            if (760..1390).contains(&x)
                && y % 23 >= 4
                && y % 23 < 18
                && [1, 2, 5, 8].contains(&(x % 11))
                && (x / 11 + y / 23) % 5 != 0
            {
                *p = image::Rgba([220, 225, 240, 255]);
            }
        }
        let corners = find_board(&frame).expect("board not found");
        let want = [
            [330.4, 300.2],
            [730.4, 300.2],
            [730.4, 700.2],
            [330.4, 700.2],
        ];
        for (got, px) in corners.iter().zip(want) {
            let expected = [100.0 + px[0], 50.0 + px[1]];
            assert!(
                (got[0] - expected[0]).abs() < 1.5 && (got[1] - expected[1]).abs() < 1.5,
                "got {got:?}, expected {expected:?}"
            );
        }
    }

    #[test]
    fn no_board_on_an_empty_screen() {
        let frame = Frame {
            image: RgbaImage::from_pixel(800, 600, image::Rgba([30, 30, 30, 255])),
            origin: [0.0, 0.0],
            scale: [1.0, 1.0],
        };
        assert!(find_board(&frame).is_none());
    }

    #[test]
    fn corners_parse() {
        let c = parse_corners("1,2 3,4;5,6  7.5,8").unwrap();
        assert_eq!(c, [[1.0, 2.0], [3.0, 4.0], [5.0, 6.0], [7.5, 8.0]]);
        assert!(parse_corners("1,2 3,4").is_err());
    }
}
