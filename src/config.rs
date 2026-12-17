use crate::calibration::{Homography, validate_quad};
use crate::capture::Rect;
use anyhow::{Context, Result, anyhow, bail};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use shakmaty::Color;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    White,
    Black,
}

impl Side {
    pub fn color(self) -> Color {
        match self {
            Side::White => Color::White,
            Side::Black => Color::Black,
        }
    }

    pub fn flipped(self) -> Side {
        match self {
            Side::White => Side::Black,
            Side::Black => Side::White,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Side::White => "white",
            Side::Black => "black",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub corners: [[f64; 2]; 4],
    pub side: Side,
    #[serde(default)]
    pub capture: CaptureConfig,
    #[serde(default)]
    pub detection: DetectionConfig,
    #[serde(default)]
    pub engine: EngineConfig,
    #[serde(default)]
    pub overlay: OverlayConfig,
    #[serde(default)]
    pub panel: PanelConfig,
}

pub fn config_dir() -> Result<PathBuf> {
    dirs::config_dir()
        .map(|d| d.join("chess-helper"))
        .ok_or_else(|| anyhow!("could not determine the config directory (is $HOME set?)"))
}

pub fn config_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("config.toml"))
}

pub fn templates_dir() -> Result<PathBuf> {
    Ok(config_dir()?.join("templates"))
}

impl Config {
    pub fn load() -> Result<Config> {
        let path = config_path()?;
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => bail!(
                "no calibration found at {}. Run `chess-helper calibrate` first",
                path.display()
            ),
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        let config: Config =
            toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        config.homography()?;
        Ok(config)
    }

    pub fn save(&self) -> Result<()> {
        let path = config_path()?;
        fs::create_dir_all(path.parent().unwrap_or(&path))
            .with_context(|| format!("creating {}", path.display()))?;
        let text = toml::to_string(self)?;
        fs::write(&path, text).with_context(|| format!("writing {}", path.display()))
    }

    pub fn homography(&self) -> Result<Homography> {
        validate_quad(&self.corners)?;
        Homography::unit_square_to(&self.corners)
            .ok_or_else(|| anyhow!("the calibrated corners do not form a valid board shape"))
    }

    pub fn board_rect(&self) -> Rect {
        board_rect_of(&self.corners)
    }
}

pub fn board_rect_of(corners: &[[f64; 2]; 4]) -> Rect {
    let xs = corners.map(|c| c[0]);
    let ys = corners.map(|c| c[1]);
    let min_x = xs.iter().copied().fold(f64::INFINITY, f64::min).floor() as i32 - 2;
    let max_x = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max).ceil() as i32 + 2;
    let min_y = ys.iter().copied().fold(f64::INFINITY, f64::min).floor() as i32 - 2;
    let max_y = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max).ceil() as i32 + 2;
    Rect {
        x: min_x,
        y: min_y,
        w: (max_x - min_x).max(1) as u32,
        h: (max_y - min_y).max(1) as u32,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ValueEnum, Default)]
#[serde(rename_all = "lowercase")]
pub enum CaptureBackend {
    #[default]
    Auto,
    Wayshot,
    Grim,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CaptureConfig {
    pub backend: CaptureBackend,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DetectionConfig {
    pub fps: f64,
    pub stable_frames: u32,
    pub mask_label_corners: bool,
    pub foreground_threshold: f64,
    pub unknown_distance: f64,
    pub resync_seconds: f64,
}

impl Default for DetectionConfig {
    fn default() -> Self {
        Self {
            fps: 4.0,
            stable_frames: 2,
            mask_label_corners: true,
            foreground_threshold: 48.0,
            unknown_distance: 30.0,
            resync_seconds: 1.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct EngineConfig {
    pub path: String,
    pub think_ms: u64,
    pub threads: u32,
    pub hash_mb: u32,
    pub elo: u32,
    pub lines: u32,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            path: "stockfish".to_string(),
            think_ms: 500,
            threads: 0,
            hash_mb: 0,
            elo: 0,
            lines: 1,
        }
    }
}

impl EngineConfig {
    pub fn effective_threads(&self) -> u32 {
        if self.threads == 0 {
            auto_threads(
                std::thread::available_parallelism()
                    .map(|n| n.get() as u32)
                    .unwrap_or(2),
            )
        } else {
            self.threads
        }
    }

    pub fn effective_hash_mb(&self) -> u32 {
        if self.hash_mb == 0 {
            auto_hash_mb(total_ram_mb())
        } else {
            self.hash_mb
        }
    }
}

pub fn auto_threads(cpus: u32) -> u32 {
    if cpus > 4 {
        cpus - 2
    } else {
        (cpus / 2).max(1)
    }
}

pub fn auto_hash_mb(ram_mb: Option<u64>) -> u32 {
    match ram_mb {
        Some(mb) => {
            let target = (mb / 16).max(1);
            let upper = target.next_power_of_two();
            let nearest = if upper - target > target - upper / 2 {
                upper / 2
            } else {
                upper
            };
            nearest.clamp(64, 1024) as u32
        }
        None => 256,
    }
}

fn total_ram_mb() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find(|l| l.starts_with("MemTotal:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LabelPosition {
    #[default]
    Left,
    Right,
    Above,
    Below,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayConfig {
    pub label: LabelPosition,
    pub font_size: f64,
    pub color: [u8; 3],
    pub badge: bool,
    pub arrows: bool,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            label: LabelPosition::Left,
            font_size: 20.0,
            color: [40, 40, 40],
            badge: true,
            arrows: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetConfig {
    pub show: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<[i32; 2]>,
}

impl Default for WidgetConfig {
    fn default() -> Self {
        Self {
            show: true,
            at: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelConfig {
    pub show: bool,
    pub start_folded: bool,
    pub background: [u8; 3],
    pub buttons: [u8; 3],
    pub highlight: [u8; 3],
    pub text: [u8; 3],
    pub save_games: bool,
    pub locked: bool,
    pub card_opacity: u32,
    pub scale: u32,
    pub one_panel: bool,
    pub widgets: BTreeMap<String, WidgetConfig>,
}

impl Default for PanelConfig {
    fn default() -> Self {
        Self {
            show: true,
            start_folded: true,
            background: [20, 20, 20],
            buttons: [44, 44, 44],
            highlight: [230, 230, 230],
            text: [240, 240, 240],
            save_games: true,
            locked: false,
            card_opacity: 80,
            scale: 100,
            one_panel: false,
            widgets: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_engine_settings() {
        assert_eq!(auto_threads(16), 14);
        assert_eq!(auto_threads(8), 6);
        assert_eq!(auto_threads(4), 2);
        assert_eq!(auto_threads(1), 1);
        assert_eq!(auto_hash_mb(Some(32_000)), 1024);
        assert_eq!(auto_hash_mb(Some(16_087)), 1024);
        assert_eq!(auto_hash_mb(Some(8_000)), 512);
        assert_eq!(auto_hash_mb(Some(4096)), 256);
        assert_eq!(auto_hash_mb(Some(512)), 64);
        assert_eq!(auto_hash_mb(None), 256);
        let config = EngineConfig::default();
        assert_eq!(config.think_ms, 500);
        assert!(config.effective_threads() >= 1);
        assert!(config.effective_hash_mb() >= 64);
        let fixed = EngineConfig {
            threads: 6,
            hash_mb: 300,
            ..EngineConfig::default()
        };
        assert_eq!(fixed.effective_threads(), 6);
        assert_eq!(fixed.effective_hash_mb(), 300);
    }

    #[test]
    fn old_panel_settings_still_load_and_widgets_are_saved() {
        let old = "show = true\nstart_folded = false\nposition = [10, 10]\nright = true\nbottom = false\nopacity = 90\n";
        let panel: PanelConfig = toml::from_str(old).unwrap();
        assert!(!panel.start_folded);
        assert_eq!(panel.card_opacity, 80);
        assert!(panel.widgets.is_empty());
        let mut panel = PanelConfig::default();
        panel.widgets.insert(
            "music".to_string(),
            WidgetConfig {
                show: false,
                at: Some([100, 900]),
            },
        );
        panel
            .widgets
            .insert("terminal".to_string(), WidgetConfig::default());
        let text = toml::to_string(&panel).unwrap();
        assert!(text.contains("[widgets.music]"), "{text}");
        let back: PanelConfig = toml::from_str(&text).unwrap();
        assert_eq!(back.widgets, panel.widgets);
        let partial: PanelConfig = toml::from_str("[widgets.lines]\nat = [5, 6]\n").unwrap();
        assert!(partial.widgets["lines"].show);
    }
}
