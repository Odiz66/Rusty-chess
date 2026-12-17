use crate::config::CaptureBackend;
use anyhow::{Context, Result, anyhow, bail};
use image::{ImageFormat, RgbaImage};
use libwayshot::WayshotConnection;
use libwayshot::region::{LogicalRegion, Position, Region, Size};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

pub struct Frame {
    pub image: RgbaImage,
    pub origin: [f64; 2],
    pub scale: [f64; 2],
}

impl Frame {
    fn new(image: RgbaImage, rect: Rect) -> Frame {
        let scale = [
            image.width() as f64 / rect.w as f64,
            image.height() as f64 / rect.h as f64,
        ];
        Frame {
            image,
            origin: [rect.x as f64, rect.y as f64],
            scale,
        }
    }

    pub fn to_pixel(&self, p: [f64; 2]) -> [f64; 2] {
        [
            (p[0] - self.origin[0]) * self.scale[0],
            (p[1] - self.origin[1]) * self.scale[1],
        ]
    }
}

enum Backend {
    Wayshot(Box<WayshotConnection>),
    Grim,
    Image(PathBuf),
}

const BYTES_PER_CONNECTION: usize = 64 * 1024 * 1024;

pub struct Capturer {
    backend: Backend,
    allow_fallback: bool,
    captured_bytes: usize,
}

impl Capturer {
    pub fn new(kind: CaptureBackend) -> Result<Capturer> {
        match kind {
            CaptureBackend::Auto => match WayshotConnection::new() {
                Ok(conn) => Ok(Capturer {
                    backend: Backend::Wayshot(Box::new(conn)),
                    allow_fallback: true,
                    captured_bytes: 0,
                }),
                Err(e) => {
                    crate::warning!(
                        "warning: Wayland screencopy is not available ({e}); using grim instead"
                    );
                    check_grim()?;
                    Ok(Capturer {
                        backend: Backend::Grim,
                        allow_fallback: false,
                        captured_bytes: 0,
                    })
                }
            },
            CaptureBackend::Wayshot => {
                let conn = WayshotConnection::new().map_err(|e| {
                    anyhow!(
                        "Wayland screencopy is not available: {e}. Make sure WAYLAND_DISPLAY is set and the compositor supports wlr-screencopy or ext-image-copy-capture, or set capture.backend = \"grim\""
                    )
                })?;
                Ok(Capturer {
                    backend: Backend::Wayshot(Box::new(conn)),
                    allow_fallback: false,
                    captured_bytes: 0,
                })
            }
            CaptureBackend::Grim => {
                check_grim()?;
                Ok(Capturer {
                    backend: Backend::Grim,
                    allow_fallback: false,
                    captured_bytes: 0,
                })
            }
        }
    }

    pub fn from_image(path: &Path) -> Result<Capturer> {
        load_image(path)?;
        Ok(Capturer {
            backend: Backend::Image(path.to_path_buf()),
            allow_fallback: false,
            captured_bytes: 0,
        })
    }

    pub fn capture(&mut self, rect: Rect) -> Result<Frame> {
        match &self.backend {
            Backend::Wayshot(conn) => match capture_wayshot(conn, rect) {
                Ok(frame) => {
                    self.captured_bytes += frame.image.as_raw().len();
                    if self.captured_bytes >= BYTES_PER_CONNECTION {
                        self.reconnect();
                    }
                    Ok(frame)
                }
                Err(e) if self.allow_fallback => {
                    crate::warning!("warning: {e:#}; switching to grim");
                    check_grim()?;
                    self.backend = Backend::Grim;
                    self.allow_fallback = false;
                    capture_grim(rect)
                }
                Err(e) => Err(e),
            },
            Backend::Grim => capture_grim(rect),
            Backend::Image(path) => Ok(Frame {
                image: load_image(path)?,
                origin: [0.0, 0.0],
                scale: [1.0, 1.0],
            }),
        }
    }
}

impl Capturer {
    fn reconnect(&mut self) {
        self.captured_bytes = 0;
        match WayshotConnection::new() {
            Ok(conn) => self.backend = Backend::Wayshot(Box::new(conn)),
            Err(e) => crate::warning!("warning: could not reconnect for screenshots: {e}"),
        }
    }

    pub fn capture_screen(&mut self) -> Result<Frame> {
        let rect = match &self.backend {
            Backend::Wayshot(conn) => {
                let outputs = conn.get_all_outputs();
                if outputs.is_empty() {
                    bail!("no screens found");
                }
                let left = outputs
                    .iter()
                    .map(|o| o.logical_region.inner.position.x)
                    .min()
                    .unwrap_or(0);
                let top = outputs
                    .iter()
                    .map(|o| o.logical_region.inner.position.y)
                    .min()
                    .unwrap_or(0);
                let right = outputs
                    .iter()
                    .map(|o| {
                        o.logical_region.inner.position.x + o.logical_region.inner.size.width as i32
                    })
                    .max()
                    .unwrap_or(1);
                let bottom = outputs
                    .iter()
                    .map(|o| {
                        o.logical_region.inner.position.y
                            + o.logical_region.inner.size.height as i32
                    })
                    .max()
                    .unwrap_or(1);
                Rect {
                    x: left,
                    y: top,
                    w: (right - left).max(1) as u32,
                    h: (bottom - top).max(1) as u32,
                }
            }
            Backend::Grim => bail!(
                "finding the board automatically needs Wayland screencopy; run `chess-helper calibrate --manual` to click the corners instead"
            ),
            Backend::Image(path) => {
                return Ok(Frame {
                    image: load_image(path)?,
                    origin: [0.0, 0.0],
                    scale: [1.0, 1.0],
                });
            }
        };
        self.capture(rect)
    }
}

fn load_image(path: &Path) -> Result<RgbaImage> {
    Ok(image::open(path)
        .with_context(|| format!("opening {}", path.display()))?
        .to_rgba8())
}

fn capture_wayshot(conn: &WayshotConnection, rect: Rect) -> Result<Frame> {
    let region = LogicalRegion {
        inner: Region {
            position: Position {
                x: rect.x,
                y: rect.y,
            },
            size: Size {
                width: rect.w,
                height: rect.h,
            },
        },
    };
    let image = conn
        .screenshot(region, false)
        .map_err(|e| anyhow!("screencopy failed: {e}"))?
        .to_rgba8();
    Ok(Frame::new(image, rect))
}

fn check_grim() -> Result<()> {
    match Command::new("grim").arg("-h").output() {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => bail!(
            "no screen capture method available: Wayland screencopy failed and `grim` is not installed. Install it with `sudo pacman -S grim`"
        ),
        Err(e) => Err(e).context("failed to run grim"),
    }
}

fn capture_grim(rect: Rect) -> Result<Frame> {
    let geometry = format!("{},{} {}x{}", rect.x, rect.y, rect.w, rect.h);
    let output = Command::new("grim")
        .args(["-g", &geometry, "-t", "ppm", "-"])
        .output()
        .context("failed to run grim")?;
    if !output.status.success() {
        bail!(
            "grim failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let image = image::load_from_memory_with_format(&output.stdout, ImageFormat::Pnm)
        .context("could not decode grim output")?
        .to_rgba8();
    Ok(Frame::new(image, rect))
}
