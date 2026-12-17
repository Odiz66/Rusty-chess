use crate::config::Side;
use crate::ipc::Command;
use crate::media::{MediaKey, MediaState, clock};
use crate::panel::{
    Action, CONFIRM_CHOICES, DOCK_ITEMS, ENDLESS_FALLBACK_MS, HEADER_H, Health, Knob, MAX_LINES,
    MEMORY_STOPS, OPACITIES, PART_W, Panel, PanelAction, PanelStatus, READ_SPEEDS, SCALES,
    SECTIONS, Section, Setting, Target, UNLIMITED_OFF_MS, Widget, count_label, elo_label,
    hash_label, memory_label, seconds_label,
};
use crate::terminal::{LogLine, Source};
use crate::ui::{
    Align, Area, GREEN, INK, Icon, ORANGE, PALETTE, PARTS, RED, Shades, Style, THEMES, Ui, WHITE,
    mix, rgba,
};

const BAR_LIGHT: [u8; 3] = [250, 250, 250];

const BAR_DARK: [u8; 3] = [64, 61, 57];

const TERMINAL_BACK: [u8; 3] = [12, 12, 14];

const TERMINAL_TEXT: [u8; 3] = [222, 224, 228];

const TERMINAL_DIM: [u8; 3] = [132, 136, 146];

const TERMINAL_SENT: [u8; 3] = [120, 176, 255];

const LOG_ROW: f32 = 16.0;

const LOG_PX: f32 = 11.0;

const LOG_ROWS: f32 = 5.0;

const RADIUS: f32 = 18.0;

const PAD: f32 = 16.0;

const TITLE: f32 = 30.0;

const MINI: (f32, f32) = (188.0, 48.0);

const BAR: (f32, f32) = (680.0, 56.0);

const DOCK_BUTTON: (f32, f32) = (72.0, 84.0);

const DOCK_GAP: f32 = 6.0;

const DOCK_PAD: f32 = 14.0;

const LINE_ROW: f32 = 64.0;

const MOVE_ROWS: usize = 4;

const SETTINGS: (f32, f32) = (640.0, 580.0);

const NAV_W: f32 = 168.0;

fn log_height() -> f32 {
    LOG_ROWS * LOG_ROW + 18.0
}

pub(crate) fn dock_fit(width: f32) -> usize {
    (((width - 2.0 * DOCK_PAD + DOCK_GAP) / (DOCK_BUTTON.0 + DOCK_GAP)).floor() as usize)
        .clamp(1, DOCK_ITEMS)
}

pub(crate) fn base_size(p: &Panel, widget: Widget) -> (f32, f32) {
    let (w, h) = natural_size(p, widget);
    if p.in_panel(widget) && widget != Widget::Dock {
        let width = if widget == Widget::Bar {
            p.content_width()
        } else {
            PART_W
        };
        return (width, h);
    }
    (w, h)
}

fn natural_size(p: &Panel, widget: Widget) -> (f32, f32) {
    match widget {
        Widget::Panel => p.panel_size(),
        Widget::Bar if p.minimized => MINI,
        Widget::Bar => (BAR.0, HEADER_H),
        Widget::Dock => {
            let per_row = p.dock_columns.clamp(1, DOCK_ITEMS);
            let rows = DOCK_ITEMS.div_ceil(per_row) as f32;
            let cols = per_row as f32;
            (
                2.0 * DOCK_PAD + cols * DOCK_BUTTON.0 + (cols - 1.0) * DOCK_GAP,
                2.0 * DOCK_PAD + rows * DOCK_BUTTON.1 + (rows - 1.0) * DOCK_GAP,
            )
        }
        Widget::Position => (340.0, 300.0),
        Widget::Lines => (
            360.0,
            52.0 + LINE_ROW * p.settings.lines.clamp(1, MAX_LINES) as f32,
        ),
        Widget::Engine => (340.0, 286.0),
        Widget::Game => (360.0, 316.0),
        Widget::Performance => (340.0, 334.0),
        Widget::Terminal => (440.0, 64.0 + 2.0 * log_height() + 32.0 + 12.0),
        Widget::Music => (340.0, 156.0),
        Widget::Toast => (380.0, 72.0),
        Widget::Settings => SETTINGS,
    }
}

pub(crate) fn animated(widget: Widget, eval: bool, thinking: bool) -> bool {
    match widget {
        Widget::Position => eval,
        Widget::Engine => thinking,
        Widget::Panel => eval || thinking,
        _ => false,
    }
}

pub(crate) fn changed(widget: Widget, a: &PanelStatus, b: &PanelStatus) -> bool {
    let depth = |s: &PanelStatus| s.stats.map(|st| st.depth);
    match widget {
        Widget::Bar => {
            a.health != b.health
                || a.state != b.state
                || a.label != b.label
                || a.best != b.best
                || a.my_turn != b.my_turn
                || a.watching != b.watching
                || depth(a) != depth(b)
        }
        Widget::Dock => a.watching != b.watching || a.hints != b.hints,
        Widget::Position => {
            a.label != b.label
                || a.side != b.side
                || a.watching != b.watching
                || a.my_turn != b.my_turn
                || a.best != b.best
                || a.thinking != b.thinking
                || a.lines.first() != b.lines.first()
                || a.material != b.material
                || a.eco != b.eco
                || a.opening != b.opening
                || a.move_number != b.move_number
                || a.moves.is_empty() != b.moves.is_empty()
                || a.wdl != b.wdl
        }
        Widget::Lines => a.lines != b.lines || a.thinking != b.thinking || depth(a) != depth(b),
        Widget::Engine => {
            a.engine_name != b.engine_name
                || a.thinking != b.thinking
                || a.stats != b.stats
                || a.watching != b.watching
        }
        Widget::Game => a.graph != b.graph || a.moves != b.moves || a.side != b.side,
        Widget::Performance => a.perf != b.perf,
        Widget::Terminal => a.log != b.log || a.engine_log != b.engine_log,
        Widget::Music => a.media != b.media,
        Widget::Toast => a.notice != b.notice,
        Widget::Settings => {
            a.engine_name != b.engine_name || a.perf.ram_total_mb != b.perf.ram_total_mb
        }
        Widget::Panel => [
            Widget::Bar,
            Widget::Dock,
            Widget::Position,
            Widget::Lines,
            Widget::Engine,
            Widget::Game,
            Widget::Performance,
            Widget::Terminal,
            Widget::Music,
        ]
        .into_iter()
        .any(|w| changed(w, a, b)),
    }
}

pub(crate) fn draw(p: &Panel, widget: Widget, ui: &mut Ui, sliders: &mut Vec<(Knob, Area)>) {
    let (w, h) = base_size(p, widget);
    let full = Area::new(0.5, 0.5, w - 1.0, h - 1.0);
    if !p.in_panel(widget) {
        let radius = if widget == Widget::Bar {
            h / 2.0
        } else {
            RADIUS
        };
        ui.glass(full, radius);
    } else if widget != Widget::Bar && widget != Widget::Dock {
        ui.card(full, 14.0);
    }
    match widget {
        Widget::Panel => {}
        Widget::Bar => bar(p, ui, w, h),
        Widget::Dock => dock(p, ui),
        Widget::Position => position(p, ui, w),
        Widget::Lines => lines(p, ui, w),
        Widget::Engine => engine(p, ui, w),
        Widget::Game => game(p, ui, w, h),
        Widget::Performance => performance(p, ui, w),
        Widget::Terminal => terminal(p, ui, w),
        Widget::Music => music(p, ui, w),
        Widget::Toast => toast(p, ui, w, h),
        Widget::Settings => settings(p, ui, w, h, sliders),
    }
}

fn act(setting: Setting) -> Target {
    Target::Act(PanelAction::Setting(setting))
}

fn run(command: Command) -> Target {
    Target::Act(PanelAction::Command(command))
}

fn start(action: Action) -> Target {
    Target::Act(PanelAction::Do(action))
}

fn side_name(side: Side) -> &'static str {
    match side {
        Side::White => "White",
        Side::Black => "Black",
    }
}

fn health_color(p: &Panel, c: &Shades) -> [u8; 3] {
    match p.status.health {
        Health::Good => GREEN,
        Health::Busy => ORANGE,
        Health::Bad => RED,
        Health::Off => c.dim,
    }
}

fn short_state(p: &Panel) -> &'static str {
    let state = &p.status.state;
    match p.status.health {
        Health::Off => "Stopped",
        Health::Bad => "Lost sync",
        Health::Good => "In sync",
        Health::Busy if state.starts_with("Calibrating") => "Calibrating",
        Health::Busy if state.starts_with("Looking") => "Looking",
        Health::Busy if state.starts_with("Starting") => "Starting",
        Health::Busy if state.starts_with("Selecting") => "Select the board",
        Health::Busy => "Waiting",
    }
}

fn mini_label(p: &Panel) -> String {
    match (&p.status.label, p.status.health) {
        (Some(label), Health::Good) => label.clone(),
        (_, Health::Good) => "Ready".to_string(),
        _ => short_state(p).to_string(),
    }
}

fn best_word(p: &Panel) -> &'static str {
    if p.settings.elo == 0 {
        "Best"
    } else {
        "Suggested"
    }
}

fn score_chip(score: &str) -> ([u8; 3], [u8; 3]) {
    let level = score.trim_start_matches(['+', '-']);
    if level == "0.0" {
        (mix(BAR_LIGHT, BAR_DARK, 0.5), WHITE)
    } else if score.starts_with('-') {
        (BAR_DARK, WHITE)
    } else {
        (BAR_LIGHT, INK)
    }
}

fn bar_colors(side: Side) -> ([u8; 3], [u8; 3]) {
    match side {
        Side::White => (BAR_LIGHT, BAR_DARK),
        Side::Black => (BAR_DARK, BAR_LIGHT),
    }
}

fn think_budget(p: &Panel) -> u64 {
    let s = &p.settings;
    if s.think_ms == 0 && s.elo != 0 {
        ENDLESS_FALLBACK_MS
    } else {
        s.think_ms
    }
}

fn thinking_for(p: &Panel) -> f32 {
    p.thinking_since
        .map_or(0.0, |since| since.elapsed().as_secs_f32())
}

fn mb_label(mb: u32) -> String {
    if mb >= 1024 {
        format!("{:.1} GB", mb as f32 / 1024.0)
    } else {
        format!("{mb} MB")
    }
}

fn percent(value: Option<f32>) -> String {
    value.map_or("–".to_string(), |v| format!("{v:.0}%"))
}

fn material_label(material: i32) -> String {
    match material {
        0 => "Even".to_string(),
        m if m > 0 => format!("+{m}"),
        m => format!("−{}", -m),
    }
}

fn is_problem(notice: &str) -> bool {
    ["Could not", "failed", "No ", "Install", "not "]
        .iter()
        .any(|word| notice.contains(word))
}

fn sweep(ui: &mut Ui, track: Area, seconds: f32) {
    let (tile, accent) = (ui.c.tile_hover, ui.c.accent);
    ui.fill_rgba(track, track.h / 2.0, tile);
    let segment = track.w * 0.3;
    let begin = track.x - segment + (seconds / 1.1).fract() * (track.w + segment);
    let left = begin.max(track.x);
    let right = (begin + segment).min(track.x + track.w);
    if right - left > 1.0 {
        ui.fill(
            Area::new(left, track.y, right - left, track.h),
            track.h / 2.0,
            accent,
        );
    }
}

fn tile(ui: &mut Ui, area: Area, name: &str, value: &str) {
    let c = ui.c;
    ui.card(area, 12.0);
    ui.text(
        name,
        area.x + 12.0,
        area.y + 22.0,
        Style::new(12.0, false, c.dim),
    );
    let style = Style::new(18.0, true, c.text);
    let value = ui.fit(value, style, area.w - 20.0);
    ui.text(&value, area.x + 12.0, area.y + area.h - 14.0, style);
}

fn right_info(ui: &mut Ui, text: &str, right: f32, max: f32) {
    let style = Style::new(12.0, true, ui.c.dim).align(Align::Right);
    let text = ui.fit(text, style, max);
    ui.text(&text, right, TITLE, style);
}

fn bar(p: &Panel, ui: &mut Ui, w: f32, h: f32) {
    let c = ui.c;
    let cy = h / 2.0;
    if p.minimized {
        if ui.hovered(Target::Minimize) {
            ui.fill_rgba(Area::new(1.0, 1.0, w - 2.0, h - 2.0), h / 2.0 - 1.0, c.tile);
        }
        ui.logo(25.0, cy, 14.0);
        ui.circle(52.0, cy, 5.0, health_color(p, &c));
        let style = Style::new(17.0, true, c.text);
        let label = ui.fit(&mini_label(p), style, w - 64.0 - 40.0);
        ui.text(&label, 64.0, cy + 6.0, style);
        ui.icon(Icon::Down, w - 24.0, cy, c.dim);
        ui.targets
            .push((Area::new(0.0, 0.0, w, h), Target::Minimize));
        return;
    }
    ui.logo(30.0, cy, 15.0);
    let gear = Area::new(w - 12.0 - 72.0, cy - 18.0, 36.0, 36.0);
    let name = Style::new(15.5, true, c.text);
    let name_w = ui.width_of("Rusty-chess", name) + 27.0;
    let lines = p.settings.lines.clamp(1, MAX_LINES);
    let lines_text = format!("{lines} {}", if lines == 1 { "line" } else { "lines" });
    let state = short_state(p);
    let must = ui.pill_width(state, true) + 8.0 + ui.pill_width(&lines_text, false);
    let mut x = 54.0;
    if x + name_w + must <= gear.x - 8.0 {
        ui.text("Rusty-chess", 54.0, cy + 5.5, name);
        x += name_w - 13.0;
        ui.fill_rgba(Area::new(x, cy - 11.0, 1.0, 22.0), 0.0, c.edge);
        x += 13.0;
    }
    let fold = Area::new(w - 12.0 - 36.0, cy - 18.0, 36.0, 36.0);
    if p.settings_open {
        ui.fill_rgba(gear, 10.0, c.wash);
    }
    ui.icon_button(gear, Icon::Gear, Target::OpenSettings);
    ui.icon_button(fold, Icon::Up, Target::Minimize);
    let s = &p.status;
    let gap = 8.0;
    let eval_style = Style::new(13.0, true, c.text);
    let eval = s.label.clone();
    let best = if !s.watching {
        None
    } else if s.my_turn {
        s.best.as_ref().map(|b| format!("{} {b}", best_word(p)))
    } else {
        Some("Their move".to_string())
    };
    let depth = s.stats.map(|st| format!("d {}", st.depth));
    let room = gear.x - 8.0 - x;
    let mut used = must;
    let mut fits = |width: Option<f32>| match width {
        Some(width) if used + gap + width <= room => {
            used += gap + width;
            true
        }
        _ => false,
    };
    let eval_w = eval.as_ref().map(|e| ui.width_of(e, eval_style) + 22.0);
    let show_eval = fits(eval_w);
    let show_best = fits(best.as_ref().map(|b| ui.pill_width(b, false)));
    let show_depth = fits(depth.as_ref().map(|d| ui.pill_width(d, false)));
    x = ui.pill(x, cy, state, Some(health_color(p, &c))) + gap;
    if let (true, Some(eval), Some(width)) = (show_eval, &eval, eval_w) {
        let chip = Area::new(x, cy - 13.0, width, 26.0);
        let (back, ink) = score_chip(eval);
        ui.fill(chip, 13.0, back);
        ui.text(
            eval,
            chip.x + chip.w / 2.0,
            cy + 4.5,
            Style::new(13.0, true, ink).align(Align::Center),
        );
        x += width + gap;
    }
    if let (true, Some(best)) = (show_best, &best) {
        x = ui.pill(x, cy, best, None) + gap;
    }
    if let (true, Some(depth)) = (show_depth, &depth) {
        x = ui.pill(x, cy, depth, None) + gap;
    }
    ui.pill_button(
        x,
        cy,
        &lines_text,
        act(Setting::Lines(lines % MAX_LINES + 1)),
    );
}

fn dock(p: &Panel, ui: &mut Ui) {
    let s = &p.status;
    let arrows = p.settings.arrows;
    let items = [
        if s.watching {
            ("Stop", Icon::Stop, run(Command::Stop), true)
        } else {
            ("Start", Icon::Play, run(Command::Start), false)
        },
        (
            if s.hints { "Hints" } else { "Hints off" },
            if s.hints { Icon::Eye } else { Icon::EyeOff },
            run(Command::Toggle),
            s.hints,
        ),
        ("Resync", Icon::Resync, run(Command::Resync), false),
        ("Flip", Icon::Flip, run(Command::Flip), false),
        ("Calibrate", Icon::Target, run(Command::Calibrate), false),
        ("Copy FEN", Icon::Copy, run(Command::CopyFen), false),
        ("Arrows", Icon::Arrow, act(Setting::Arrows(!arrows)), arrows),
        (
            "Settings",
            Icon::Gear,
            Target::OpenSettings,
            p.settings_open,
        ),
        ("Hide", Icon::Minimize, Target::Minimize, false),
    ];
    let per_row = p.dock_columns.clamp(1, DOCK_ITEMS);
    for (i, (label, icon, target, active)) in items.into_iter().enumerate() {
        let (col, row) = ((i % per_row) as f32, (i / per_row) as f32);
        let area = Area::new(
            DOCK_PAD + col * (DOCK_BUTTON.0 + DOCK_GAP),
            DOCK_PAD + row * (DOCK_BUTTON.1 + DOCK_GAP),
            DOCK_BUTTON.0,
            DOCK_BUTTON.1,
        );
        ui.dock_button(area, label, icon, target, active);
    }
}

fn position(p: &Panel, ui: &mut Ui, w: f32) {
    let c = ui.c;
    let s = &p.status;
    ui.heading(Icon::Grid, "POSITION", PAD, TITLE);
    right_info(ui, &format!("Move {}", s.move_number), w - PAD, w / 2.0);
    let big = Style::new(40.0, true, c.text);
    let label = s.label.clone().unwrap_or_else(|| "–".to_string());
    ui.text(&label, PAD, 84.0, big);
    let lx = PAD + ui.width_of(&label, big) + 16.0;
    let room = w - PAD - lx;
    let side = Style::new(13.5, true, c.text);
    let you = ui.fit(&format!("You play {}", side_name(s.side)), side, room);
    ui.text(&you, lx, 64.0, side);
    let (turn, ink) = if !s.watching {
        ("Not watching", c.dim)
    } else if s.my_turn {
        ("Your move", c.accent)
    } else {
        ("Their move", c.dim)
    };
    let turn_style = Style::new(13.0, true, ink);
    let turn = ui.fit(turn, turn_style, room);
    ui.text(&turn, lx, 83.0, turn_style);
    let bar = Area::new(PAD, 102.0, w - 2.0 * PAD, 10.0);
    let (mine, theirs) = bar_colors(s.side);
    ui.fill(bar, 5.0, theirs);
    let filled = bar.w * p.shown_eval.clamp(0.0, 1.0);
    if filled > 0.5 {
        ui.fill(Area::new(bar.x, bar.y, filled.max(bar.h), bar.h), 5.0, mine);
    }
    let mid = bar.x + bar.w / 2.0;
    ui.line(
        &[(mid, bar.y + 2.0), (mid, bar.y + bar.h - 2.0)],
        mix(BAR_LIGHT, BAR_DARK, 0.5),
        1.0,
    );
    ui.frame_rgba(bar, 5.0, c.edge, 1.0);
    let tw = (w - 2.0 * PAD - 10.0) / 2.0;
    let (best_name, best_value) = if !s.watching {
        ("Best move", "–".to_string())
    } else if s.my_turn {
        let value = match &s.best {
            Some(best) => best.clone(),
            None if s.thinking => "…".to_string(),
            None => "–".to_string(),
        };
        (
            if p.settings.elo == 0 {
                "Best move"
            } else {
                "Suggested"
            },
            value,
        )
    } else {
        let value = s
            .lines
            .first()
            .and_then(|l| {
                l.moves
                    .split_whitespace()
                    .find(|m| !m.ends_with('.'))
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "–".to_string());
        ("Their best", value)
    };
    tile(ui, Area::new(PAD, 126.0, tw, 58.0), best_name, &best_value);
    tile(
        ui,
        Area::new(PAD + tw + 10.0, 126.0, tw, 58.0),
        "Material",
        &material_label(s.material),
    );
    ui.text("Opening", PAD, 210.0, Style::new(12.0, false, c.dim));
    let name_style = Style::new(13.5, false, c.text);
    match (&s.eco, &s.opening) {
        (Some(eco), Some(name)) => {
            let eco_style = Style::new(13.5, true, c.accent);
            ui.text(eco, PAD, 230.0, eco_style);
            let nx = PAD + ui.width_of(eco, eco_style) + 8.0;
            let name = ui.fit(name, name_style, w - PAD - nx);
            ui.text(&name, nx, 230.0, name_style);
        }
        (None, Some(name)) => {
            let name = ui.fit(name, name_style, w - 2.0 * PAD);
            ui.text(&name, PAD, 230.0, name_style);
        }
        _ => {
            let text = if s.moves.is_empty() {
                "Starting position"
            } else {
                "Not in the opening book"
            };
            ui.text(text, PAD, 230.0, Style::new(13.5, false, c.dim));
        }
    }
    let wdl_bar = Area::new(PAD, 248.0, w - 2.0 * PAD, 8.0);
    let small = Style::new(12.0, false, c.dim);
    match s.wdl {
        Some([win, draw, loss]) => {
            let total = (win + draw + loss).max(1) as f32;
            ui.fill(wdl_bar, 4.0, theirs);
            let win_w = wdl_bar.w * win as f32 / total;
            let draw_w = wdl_bar.w * draw as f32 / total;
            if win_w + draw_w > 0.5 {
                ui.fill(
                    Area::new(wdl_bar.x, wdl_bar.y, win_w + draw_w, wdl_bar.h),
                    4.0,
                    mix(BAR_LIGHT, BAR_DARK, 0.55),
                );
            }
            if win_w > 0.5 {
                ui.fill(Area::new(wdl_bar.x, wdl_bar.y, win_w, wdl_bar.h), 4.0, mine);
            }
            let pct = |v: u32| format!("{:.0}%", v as f32 * 100.0 / total);
            ui.text(&format!("Win {}", pct(win)), wdl_bar.x, 278.0, small);
            ui.text(
                &format!("Draw {}", pct(draw)),
                wdl_bar.x + wdl_bar.w / 2.0,
                278.0,
                small.align(Align::Center),
            );
            ui.text(
                &format!("Loss {}", pct(loss)),
                wdl_bar.x + wdl_bar.w,
                278.0,
                small.align(Align::Right),
            );
        }
        None => {
            ui.fill_rgba(wdl_bar, 4.0, c.tile_hover);
            ui.text(
                "Win, draw and loss show after a search",
                wdl_bar.x,
                278.0,
                small,
            );
        }
    }
}

fn lines(p: &Panel, ui: &mut Ui, w: f32) {
    let c = ui.c;
    let s = &p.status;
    ui.heading(Icon::Lines, "ENGINE LINES", PAD, TITLE);
    let info = if s.thinking && s.lines.is_empty() {
        "thinking…".to_string()
    } else {
        s.stats
            .map_or(String::new(), |st| format!("depth {}", st.depth))
    };
    right_info(ui, &info, w - PAD, w / 2.0);
    let n = p.settings.lines.clamp(1, MAX_LINES) as usize;
    for i in 0..n {
        let row = Area::new(
            PAD - 4.0,
            44.0 + i as f32 * LINE_ROW,
            w - 2.0 * (PAD - 4.0),
            LINE_ROW - 8.0,
        );
        ui.card(row, 12.0);
        let Some(line) = s.lines.get(i) else {
            ui.text(
                "–",
                row.x + 16.0,
                row.y + 33.0,
                Style::new(14.0, false, c.dim),
            );
            continue;
        };
        let chip = Area::new(row.x + 10.0, row.y + 16.0, 56.0, 24.0);
        let (back, ink) = score_chip(&line.score);
        ui.fill(chip, 8.0, back);
        let score = Style::new(12.5, true, ink).align(Align::Center);
        let text = ui.fit(&line.score, score, chip.w - 6.0);
        ui.text(&text, chip.x + chip.w / 2.0, chip.y + 16.5, score);
        let style = Style::new(13.5, false, c.text);
        let x = row.x + 78.0;
        let (first, second) = ui.wrap(&line.moves, style, row.x + row.w - 12.0 - x);
        match second {
            Some(second) => {
                ui.text(&first, x, row.y + 24.0, style);
                ui.text(&second, x, row.y + 43.0, Style::new(13.5, false, c.dim));
            }
            None => ui.text(&first, x, row.y + 33.0, style),
        }
    }
}

fn engine(p: &Panel, ui: &mut Ui, w: f32) {
    let c = ui.c;
    let s = &p.status;
    let st = &p.settings;
    ui.heading(Icon::Tune, "ENGINE", PAD, TITLE);
    right_info(ui, &s.engine_name, w - PAD, w / 2.0);
    let col = (w - 2.0 * PAD) / 3.0;
    let threads = if st.threads == 0 {
        st.auto_threads
    } else {
        st.threads
    };
    let hash = if st.hash_mb == 0 {
        st.auto_hash_mb
    } else {
        st.hash_mb
    };
    let items = [
        ("Strength", elo_label(st.elo)),
        ("Think time", seconds_label(st.think_ms)),
        (
            "Threads / Hash",
            format!("{threads} / {}", memory_label(hash)),
        ),
    ];
    for (i, (name, value)) in items.iter().enumerate() {
        let x = PAD + i as f32 * col;
        let small = Style::new(12.0, false, c.dim);
        let name = ui.fit(name, small, col - 6.0);
        ui.text(&name, x, 58.0, small);
        let style = Style::new(16.0, true, c.text);
        let value = ui.fit(value, style, col - 8.0);
        ui.text(&value, x, 80.0, style);
    }
    let budget = think_budget(p);
    let seconds = thinking_for(p);
    let (state, fraction) = if s.thinking && budget > 0 {
        (
            format!("Thinking · {seconds:.1} s"),
            Some((seconds * 1000.0 / budget as f32).min(1.0)),
        )
    } else if s.thinking {
        (format!("Thinking · {seconds:.0} s, no limit"), None)
    } else if !s.watching {
        ("Stopped".to_string(), Some(0.0))
    } else if s.stats.is_some() {
        ("Done".to_string(), Some(1.0))
    } else {
        ("Waiting for a position".to_string(), Some(0.0))
    };
    ui.text(&state, PAD, 108.0, Style::new(12.5, true, c.text));
    let track = Area::new(PAD, 116.0, w - 2.0 * PAD, 6.0);
    match fraction {
        Some(fraction) => ui.progress(track, fraction, c.accent),
        None => sweep(ui, track, seconds),
    }
    let tw = (w - 2.0 * PAD - 8.0) / 2.0;
    let stats = s.stats;
    let values = [
        (
            "Depth",
            stats.map(|s| format!("{} / {}", s.depth, s.seldepth.max(s.depth))),
        ),
        ("Nodes", stats.map(|s| count_label(s.nodes))),
        ("Speed", stats.map(|s| format!("{}/s", count_label(s.nps)))),
        ("Hash used", stats.map(|s| hash_label(s.hashfull))),
    ];
    for (i, (name, value)) in values.iter().enumerate() {
        let area = Area::new(
            PAD + (i % 2) as f32 * (tw + 8.0),
            136.0 + (i / 2) as f32 * 72.0,
            tw,
            64.0,
        );
        tile(ui, area, name, value.as_deref().unwrap_or("–"));
    }
}

fn eval_graph(p: &Panel, ui: &mut Ui, area: Area) {
    let c = ui.c;
    ui.card(area, 14.0);
    let mid = area.y + area.h / 2.0;
    let points = &p.status.graph;
    if points.len() < 2 {
        ui.text(
            "The graph fills in as the game goes on",
            area.x + area.w / 2.0,
            mid + 4.0,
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
    for quarter in [0.25, 0.75] {
        let y = area.y + 12.0 + (area.h - 24.0) * quarter;
        ui.fill_rgba(Area::new(area.x + 8.0, y, area.w - 16.0, 1.0), 0.0, c.edge);
    }
    let (mine, theirs) = bar_colors(p.status.side);
    for (better, color) in [(true, mine), (false, theirs)] {
        let mut shape = vec![(x0, mid)];
        shape.extend(
            curve
                .iter()
                .map(|&(x, y)| (x, if better { y.min(mid) } else { y.max(mid) })),
        );
        shape.push((x0 + span, mid));
        ui.polygon_rgba(&shape, rgba(color, 0.42));
    }
    ui.fill_rgba(
        Area::new(area.x + 8.0, mid, area.w - 16.0, 1.0),
        0.0,
        rgba(c.text, 0.3),
    );
    ui.line(&curve, c.accent, 2.0);
    let small = Style::new(10.5, true, c.dim);
    ui.text("You", area.x + 12.0, area.y + 18.0, small);
    ui.text("Them", area.x + 12.0, area.y + area.h - 9.0, small);
    if let Some((x, y)) = curve.last() {
        ui.circle(*x, *y, 4.5, c.accent);
        ui.ring(*x, *y, 6.5, c.text, 1.5);
    }
}

fn tail_rows(ui: &Ui, pairs: &[String], style: Style, max: f32, rows: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut end = pairs.len();
    while end > 0 && out.len() < rows {
        let mut first = end - 1;
        while first > 0 && ui.width_of(&pairs[first - 1..end].join("   "), style) <= max {
            first -= 1;
        }
        out.insert(0, ui.fit(&pairs[first..end].join("   "), style, max));
        end = first;
    }
    out
}

fn game(p: &Panel, ui: &mut Ui, w: f32, h: f32) {
    let c = ui.c;
    let s = &p.status;
    ui.heading(Icon::Chart, "GAME", PAD, TITLE);
    let left = ui.chip(
        w - PAD,
        TITLE - 4.0,
        "Open in lichess",
        start(Action::OpenLichess),
    );
    ui.chip(left - 6.0, TITLE - 4.0, "Copy PGN", start(Action::CopyPgn));
    let graph = Area::new(PAD - 4.0, 46.0, w - 2.0 * (PAD - 4.0), 124.0);
    eval_graph(p, ui, graph);
    ui.caps("MOVES", PAD, 196.0);
    let area = Area::new(PAD - 4.0, 206.0, w - 2.0 * (PAD - 4.0), h - 206.0 - 12.0);
    ui.card(area, 12.0);
    if s.moves.is_empty() {
        ui.text(
            "The moves show here as the game goes on",
            area.x + 14.0,
            area.y + 26.0,
            Style::new(12.5, false, c.dim),
        );
        return;
    }
    let style = Style::new(13.0, false, c.text);
    let rows = tail_rows(ui, &s.moves, style, area.w - 28.0, MOVE_ROWS);
    let count = rows.len();
    for (i, row) in rows.iter().enumerate() {
        let ink = if i + 1 == count { c.text } else { c.dim };
        let baseline = area.y + 24.0 + i as f32 * 20.0;
        ui.text(
            row,
            area.x + 14.0,
            baseline,
            Style::new(13.0, i + 1 == count, ink),
        );
    }
}

fn sparkline(ui: &mut Ui, area: Area, reads: &[f32]) {
    let c = ui.c;
    ui.card(area, 12.0);
    let small = Style::new(11.0, true, c.dim);
    ui.text("Time per read", area.x + 12.0, area.y + 18.0, small);
    if reads.len() < 2 {
        ui.text(
            "Shows once the board is being read",
            area.x + 12.0,
            area.y + 42.0,
            Style::new(12.0, false, c.dim),
        );
        return;
    }
    let top = reads.iter().copied().fold(1.0_f32, f32::max);
    let scale = (top * 1.2).max(20.0);
    ui.text(
        &format!("{top:.0} ms max"),
        area.x + area.w - 12.0,
        area.y + 18.0,
        small.align(Align::Right),
    );
    let x0 = area.x + 10.0;
    let span = area.w - 20.0;
    let bottom = area.y + area.h - 8.0;
    let height = area.h - 32.0;
    let step = span / (reads.len() - 1) as f32;
    let curve: Vec<(f32, f32)> = reads
        .iter()
        .enumerate()
        .map(|(i, v)| (x0 + i as f32 * step, bottom - height * (v / scale).min(1.0)))
        .collect();
    let mut shape = vec![(x0, bottom)];
    shape.extend(curve.iter().copied());
    shape.push((x0 + span, bottom));
    ui.polygon_rgba(&shape, c.wash);
    ui.line(&curve, c.accent, 1.8);
}

fn meter(ui: &mut Ui, area: Area, name: &str, fraction: Option<f32>, value: &str) {
    let c = ui.c;
    ui.text(name, area.x, area.y, Style::new(12.5, false, c.text));
    ui.text(
        value,
        area.x + area.w,
        area.y,
        Style::new(12.5, true, c.text).align(Align::Right),
    );
    let fraction = fraction.unwrap_or(0.0);
    let color = if fraction > 0.9 { ORANGE } else { c.accent };
    ui.progress(
        Area::new(area.x, area.y + 7.0, area.w, 6.0),
        fraction,
        color,
    );
}

fn performance(p: &Panel, ui: &mut Ui, w: f32) {
    let c = ui.c;
    let perf = &p.status.perf;
    ui.heading(Icon::Gauge, "PERFORMANCE", PAD, TITLE);
    if let Some(hz) = p.display_hz {
        let text = format!("{hz} Hz display");
        let width = ui.pill_width(&text, true);
        ui.pill(w - PAD - width, TITLE - 4.0, &text, Some(GREEN));
    }
    let big = Style::new(42.0, true, c.text);
    let fps = perf.fps.map_or("–".to_string(), |f| f.to_string());
    ui.text(&fps, PAD, 86.0, big);
    let fx = PAD + ui.width_of(&fps, big) + 12.0;
    ui.text(
        "board reads per second",
        fx,
        66.0,
        Style::new(12.5, true, c.text),
    );
    let detail = match perf.read_ms {
        Some(ms) => format!("goal {} · {ms:.0} ms per read", perf.target_fps),
        None => format!("goal {} per second", perf.target_fps),
    };
    let detail_style = Style::new(12.0, false, c.dim);
    let detail = ui.fit(&detail, detail_style, w - PAD - fx);
    ui.text(&detail, fx, 84.0, detail_style);
    sparkline(
        ui,
        Area::new(PAD - 4.0, 100.0, w - 2.0 * (PAD - 4.0), 64.0),
        &perf.reads,
    );
    let row = |y: f32| Area::new(PAD, y, w - 2.0 * PAD, 0.0);
    meter(
        ui,
        row(188.0),
        "Rusty-chess CPU",
        perf.cpu_self.map(|v| v / 100.0),
        &percent(perf.cpu_self),
    );
    meter(
        ui,
        row(216.0),
        "Stockfish CPU",
        perf.cpu_engine.map(|v| v / 100.0),
        &percent(perf.cpu_engine),
    );
    let used = perf.ram_self_mb.unwrap_or(0) + perf.ram_engine_mb.unwrap_or(0);
    let (fraction, text) = match perf.ram_total_mb {
        Some(total) if total > 0 => (
            Some(used as f32 / total as f32),
            format!("{} of {}", mb_label(used), mb_label(total)),
        ),
        _ => (None, mb_label(used)),
    };
    meter(ui, row(244.0), "Memory", fraction, &text);
    ui.caps("BOARD READS PER SECOND", PAD, 282.0);
    let options: Vec<(String, Target, bool)> = READ_SPEEDS
        .iter()
        .map(|&n| {
            (
                n.to_string(),
                act(Setting::ReadFps(n)),
                p.settings.read_fps == n,
            )
        })
        .collect();
    ui.segmented(PAD - 2.0, 290.0, w - 2.0 * (PAD - 2.0), &options);
}

fn draw_log(ui: &mut Ui, area: Area, lines: &[LogLine], empty: &str) {
    let edge = ui.c.edge;
    ui.fill_rgba(area, 12.0, rgba(TERMINAL_BACK, 0.86));
    ui.frame_rgba(area, 12.0, edge, 1.0);
    let rows = ((area.h - 18.0) / LOG_ROW).floor().max(1.0) as usize;
    let shown = &lines[lines.len().saturating_sub(rows)..];
    if shown.is_empty() {
        let style = Style::new(LOG_PX, false, TERMINAL_DIM).mono();
        ui.text(empty, area.x + 12.0, area.y + 5.0 + LOG_ROW, style);
        return;
    }
    for (i, line) in shown.iter().enumerate() {
        let (color, text) = match line.source {
            Source::Program => (TERMINAL_TEXT, line.text.clone()),
            Source::Warning => (ORANGE, line.text.clone()),
            Source::ToEngine => (TERMINAL_SENT, format!("> {}", line.text)),
            Source::FromEngine if line.text.starts_with("bestmove") => (GREEN, line.text.clone()),
            Source::FromEngine => (TERMINAL_DIM, line.text.clone()),
        };
        let style = Style::new(LOG_PX, false, color).mono();
        let text = ui.fit(&text, style, area.w - 24.0);
        let baseline = area.y + 5.0 + (i + 1) as f32 * LOG_ROW;
        ui.text(&text, area.x + 12.0, baseline, style);
    }
}

fn terminal(p: &Panel, ui: &mut Ui, w: f32) {
    let c = ui.c;
    let s = &p.status;
    ui.heading(Icon::Prompt, "TERMINAL", PAD, TITLE);
    let live = Style::new(12.0, true, c.dim).align(Align::Right);
    ui.text("live", w - PAD, TITLE, live);
    let live_w = ui.width_of("live", live);
    ui.circle(w - PAD - live_w - 9.0, TITLE - 4.0, 4.0, GREEN);
    ui.caps("RUSTY-CHESS", PAD, 56.0);
    let program = Area::new(PAD - 4.0, 64.0, w - 2.0 * (PAD - 4.0), log_height());
    draw_log(ui, program, &s.log, "Nothing printed yet");
    let label = program.y + program.h + 24.0;
    ui.caps("STOCKFISH", PAD, label);
    let engine = Area::new(PAD - 4.0, label + 8.0, program.w, log_height());
    draw_log(
        ui,
        engine,
        &s.engine_log,
        "Stockfish has not said anything yet",
    );
}

fn music(p: &Panel, ui: &mut Ui, w: f32) {
    let c = ui.c;
    let m = &p.status.media;
    let art = Area::new(PAD, PAD, 64.0, 64.0);
    ui.fill(art, 14.0, mix(c.accent, c.bg, 0.25));
    ui.fill_rgba(
        Area::new(art.x, art.y + art.h / 2.0, art.w, art.h / 2.0),
        14.0,
        rgba(INK, 0.12),
    );
    ui.icon_sized(
        Icon::Note,
        art.x + art.w / 2.0,
        art.y + art.h / 2.0,
        1.7,
        c.on_accent,
    );
    let (state, title, artist) = match m.state {
        MediaState::Missing => (
            "MUSIC",
            "No music control".to_string(),
            "Install playerctl to use this".to_string(),
        ),
        MediaState::Nothing => (
            "MUSIC",
            "Nothing playing".to_string(),
            "Start music in any player".to_string(),
        ),
        state => (
            match state {
                MediaState::Playing => "NOW PLAYING",
                MediaState::Paused => "PAUSED",
                _ => "STOPPED",
            },
            if m.title.is_empty() {
                "Unknown title".to_string()
            } else {
                m.title.clone()
            },
            if m.artist.is_empty() {
                m.player.clone()
            } else {
                m.artist.clone()
            },
        ),
    };
    let tx = art.x + art.w + 14.0;
    let room = w - PAD - tx;
    ui.caps(state, tx, 32.0);
    let title_style = Style::new(15.5, true, c.text);
    let title = ui.fit(&title, title_style, room);
    ui.text(&title, tx, 56.0, title_style);
    let artist_style = Style::new(13.0, false, c.dim);
    let artist = ui.fit(&artist, artist_style, room);
    ui.text(&artist, tx, 75.0, artist_style);
    let track = Area::new(PAD, 96.0, w - 2.0 * PAD, 5.0);
    let fraction = match (m.position_s, m.length_s) {
        (Some(at), Some(length)) if length > 0 => at as f32 / length as f32,
        _ => 0.0,
    };
    ui.progress(track, fraction, c.accent);
    let small = Style::new(11.5, true, c.dim);
    if let Some(at) = m.position_s {
        ui.text(&clock(at), PAD, 120.0, small);
    }
    if let Some(length) = m.length_s {
        ui.text(&clock(length), w - PAD, 120.0, small.align(Align::Right));
    }
    let cx = w / 2.0;
    let cy = 128.0;
    let previous = start(Action::Media(MediaKey::Previous));
    let next = start(Action::Media(MediaKey::Next));
    let play = start(Action::Media(MediaKey::PlayPause));
    ui.icon_button(
        Area::new(cx - 66.0, cy - 18.0, 36.0, 36.0),
        Icon::Previous,
        previous,
    );
    ui.icon_button(
        Area::new(cx + 30.0, cy - 18.0, 36.0, 36.0),
        Icon::Next,
        next,
    );
    let fill = if ui.hovered(play) {
        c.accent_hover
    } else {
        c.accent
    };
    ui.circle(cx, cy, 20.0, fill);
    let icon = if m.state == MediaState::Playing {
        Icon::Pause
    } else {
        Icon::Play
    };
    let nudge = if m.state == MediaState::Playing {
        0.0
    } else {
        1.5
    };
    ui.icon(icon, cx + nudge, cy, c.on_accent);
    ui.targets
        .push((Area::new(cx - 22.0, cy - 22.0, 44.0, 44.0), play));
}

fn toast(p: &Panel, ui: &mut Ui, w: f32, h: f32) {
    let c = ui.c;
    let text = p.status.notice.as_deref().unwrap_or("");
    let problem = is_problem(text);
    let cy = h / 2.0;
    let badge = if problem { ORANGE } else { c.accent };
    ui.circle(36.0, cy, 17.0, badge);
    let ink = if problem { INK } else { c.on_accent };
    if problem {
        ui.icon_sized(Icon::Warning, 36.0, cy, 0.78, ink);
    } else {
        ui.icon(Icon::Check, 36.0, cy, ink);
    }
    let style = Style::new(14.0, true, c.text);
    let (first, second) = ui.wrap(text, style, w - 66.0 - PAD);
    match second {
        Some(second) => {
            ui.text(&first, 66.0, cy - 3.0, style);
            ui.text(&second, 66.0, cy + 16.0, Style::new(14.0, false, c.dim));
        }
        None => ui.text(&first, 66.0, cy + 5.0, style),
    }
}

fn label(ui: &mut Ui, text: &str, x: f32, y: f32) {
    let style = Style::new(14.5, true, ui.c.text);
    ui.text(text, x, y, style);
}

fn note(ui: &mut Ui, text: &str, x: f32, y: f32, w: f32) -> f32 {
    let style = Style::new(12.0, false, ui.c.dim);
    let (first, second) = ui.wrap(text, style, w);
    ui.text(&first, x, y, style);
    match second {
        Some(second) => {
            ui.text(&second, x, y + 18.0, style);
            y + 18.0
        }
        None => y,
    }
}

fn section_icon(section: Section) -> Icon {
    match section {
        Section::Engine => Icon::Tune,
        Section::Board => Icon::Target,
        Section::Widgets => Icon::Grid,
        Section::Look => Icon::Eye,
        Section::Games => Icon::Folder,
    }
}

fn settings(p: &Panel, ui: &mut Ui, w: f32, h: f32, sliders: &mut Vec<(Knob, Area)>) {
    let c = ui.c;
    ui.text("Settings", 24.0, 42.0, Style::new(20.0, true, c.text));
    ui.icon_button(
        Area::new(w - 54.0, 16.0, 38.0, 38.0),
        Icon::Close,
        Target::CloseSettings,
    );
    ui.divider(16.0, w - 16.0, 64.0);
    for (i, (section, name)) in SECTIONS.iter().enumerate() {
        let area = Area::new(12.0, 78.0 + i as f32 * 44.0, NAV_W - 12.0, 38.0);
        let target = Target::Section(*section);
        let on = p.section == *section;
        if on {
            ui.fill_rgba(area, 10.0, c.wash);
        } else if ui.hovered(target) {
            ui.fill_rgba(area, 10.0, c.tile);
        }
        let ink = if on { c.accent } else { c.dim };
        ui.icon(
            section_icon(*section),
            area.x + 20.0,
            area.y + area.h / 2.0,
            ink,
        );
        ui.text(
            name,
            area.x + 40.0,
            area.y + 24.0,
            Style::new(14.0, true, if on { c.text } else { c.dim }),
        );
        ui.targets.push((area, target));
    }
    ui.fill_rgba(Area::new(NAV_W + 4.0, 76.0, 1.0, h - 92.0), 0.0, c.edge);
    let x = NAV_W + 24.0;
    let cw = w - x - 24.0;
    match p.section {
        Section::Engine => engine_section(p, ui, x, cw, sliders),
        Section::Board => board_section(p, ui, x, cw),
        Section::Widgets => widgets_section(p, ui, x, cw),
        Section::Look => look_section(p, ui, x, cw),
        Section::Games => games_section(p, ui, x, cw),
    }
}

fn toggle_chip(ui: &mut Ui, right: f32, cy: f32, text: &str, on: bool, target: Target) {
    if !on {
        ui.chip(right, cy, text, target);
        return;
    }
    let c = ui.c;
    let style = Style::new(11.5, true, c.on_accent);
    let w = ui.width_of(text, style) + 20.0;
    let area = Area::new(right - w, cy - 11.0, w, 22.0);
    let fill = if ui.hovered(target) {
        c.accent_hover
    } else {
        c.accent
    };
    ui.fill(area, 11.0, fill);
    ui.text(text, area.x + 10.0, cy + 4.0, style);
    ui.targets.push((area, target));
}

struct Slider<'a> {
    knob: Knob,
    name: &'a str,
    value: String,
    warn: bool,
    ticks: &'a [(&'a str, f32)],
    chip: Option<(&'a str, bool, Target)>,
    off: bool,
}

fn shown(p: &Panel, knob: Knob) -> Option<Setting> {
    match p.sliding {
        Some((k, index)) if k == knob => Some(knob.setting(index)),
        _ => None,
    }
}

fn slider(p: &Panel, ui: &mut Ui, sl: Slider, x: f32, y: f32, cw: f32) -> Area {
    let c = ui.c;
    label(ui, sl.name, x, y);
    let value_style =
        Style::new(14.5, true, if sl.warn { ORANGE } else { c.accent }).align(Align::Right);
    ui.text(&sl.value, x + cw, y, value_style);
    if let Some((text, on, target)) = sl.chip {
        let right = x + cw - ui.width_of(&sl.value, value_style) - 12.0;
        toggle_chip(ui, right, y - 5.0, text, on, target);
    }
    let track = Area::new(x + 10.0, y + 8.0, cw - 20.0, 30.0);
    let index = match p.sliding {
        Some((k, i)) if k == sl.knob => i,
        _ => sl.knob.index(&p.settings),
    };
    let last = (sl.knob.stops() - 1) as f32;
    let t = index as f32 / last;
    let ty = track.y + track.h / 2.0;
    let sliding = matches!(p.sliding, Some((k, _)) if k == sl.knob);
    let fill = if sl.off && !sliding { c.dim } else { c.accent };
    ui.fill_rgba(
        Area::new(track.x, ty - 3.0, track.w, 6.0),
        3.0,
        c.tile_hover,
    );
    ui.fill(
        Area::new(track.x, ty - 3.0, (track.w * t).max(6.0), 6.0),
        3.0,
        fill,
    );
    let knob = track.x + track.w * t;
    let target = Target::Slider(sl.knob);
    if ui.hovered(target) || sliding {
        ui.fill_rgba(
            Area::new(knob - 15.0, ty - 15.0, 30.0, 30.0),
            15.0,
            c.tile_hover,
        );
    }
    ui.circle(knob, ty, 10.0, WHITE);
    ui.ring(knob, ty, 10.0, fill, 2.0);
    ui.targets.push((
        Area::new(track.x - 12.0, track.y, track.w + 24.0, track.h),
        target,
    ));
    let tiny = Style::new(11.5, false, c.dim).align(Align::Center);
    for (text, index) in sl.ticks {
        ui.text(text, track.x + track.w * (index / last), y + 54.0, tiny);
    }
    track
}

fn engine_section(p: &Panel, ui: &mut Ui, x: f32, cw: f32, sliders: &mut Vec<(Knob, Area)>) {
    let s = &p.settings;
    let elo = match shown(p, Knob::Strength) {
        Some(Setting::Elo(elo)) => elo,
        _ => s.elo,
    };
    let strength = Slider {
        knob: Knob::Strength,
        name: "Strength",
        value: elo_label(elo),
        warn: false,
        ticks: &[("600", 0.0), ("1320", 7.2), ("2000", 14.0), ("Max", 25.0)],
        chip: None,
        off: false,
    };
    let track = slider(p, ui, strength, x, 96.0, cw);
    sliders.push((Knob::Strength, track));
    let think_ms = match shown(p, Knob::Think) {
        Some(Setting::ThinkMs(ms)) => ms,
        _ => s.think_ms,
    };
    let unlimited = s.think_ms == 0;
    let think = Slider {
        knob: Knob::Think,
        name: "Think time",
        value: seconds_label(think_ms),
        warn: false,
        ticks: &[
            ("0.1 s", 0.0),
            ("1 s", 4.0),
            ("5 s", 9.0),
            ("15 s", 12.0),
            ("30 s", 14.0),
            ("1 min", 16.0),
        ],
        chip: Some((
            "No limit",
            unlimited,
            act(Setting::ThinkMs(if unlimited {
                UNLIMITED_OFF_MS
            } else {
                0
            })),
        )),
        off: unlimited,
    };
    let track = slider(p, ui, think, x, 180.0, cw);
    sliders.push((Knob::Think, track));
    let threads = match shown(p, Knob::Threads) {
        Some(Setting::Threads(n)) => n,
        _ => s.effective_threads(),
    };
    let auto_threads = s.threads == 0 && shown(p, Knob::Threads).is_none();
    let threads_slider = Slider {
        knob: Knob::Threads,
        name: "Stockfish threads",
        value: format!(
            "{threads} {}",
            if threads == 1 { "thread" } else { "threads" }
        ),
        warn: threads > s.cpus,
        ticks: &[
            ("1", 0.0),
            ("4", 3.0),
            ("8", 7.0),
            ("12", 11.0),
            ("16", 15.0),
        ],
        chip: Some((
            "Auto",
            auto_threads,
            act(Setting::Threads(if s.threads == 0 {
                s.auto_threads
            } else {
                0
            })),
        )),
        off: false,
    };
    let track = slider(p, ui, threads_slider, x, 264.0, cw);
    sliders.push((Knob::Threads, track));
    let hash = match shown(p, Knob::Memory) {
        Some(Setting::HashMb(mb)) => mb,
        _ => s.effective_hash_mb(),
    };
    let ram = p.status.perf.ram_total_mb;
    let too_much = ram.is_some_and(|total| hash > total / 2);
    let auto_hash = s.hash_mb == 0 && shown(p, Knob::Memory).is_none();
    let memory = Slider {
        knob: Knob::Memory,
        name: "Stockfish memory",
        value: memory_label(hash),
        warn: too_much,
        ticks: &[
            ("256 MB", 0.0),
            ("1 GB", 4.0),
            ("2 GB", 6.0),
            ("4 GB", 8.0),
            ("8 GB", (MEMORY_STOPS.len() - 1) as f32),
        ],
        chip: Some((
            "Auto",
            auto_hash,
            act(Setting::HashMb(if s.hash_mb == 0 {
                s.auto_hash_mb
            } else {
                0
            })),
        )),
        off: false,
    };
    let track = slider(p, ui, memory, x, 348.0, cw);
    sliders.push((Knob::Memory, track));
    label(ui, "Engine lines to show", x, 432.0);
    let lines: Vec<(String, Target, bool)> = (1..=MAX_LINES)
        .map(|n| (n.to_string(), act(Setting::Lines(n)), s.lines == n))
        .collect();
    ui.segmented(x - 2.0, 442.0, cw + 4.0, &lines);
    let y = note(
        ui,
        "Below 1320 Elo the level is approximate. No limit keeps thinking until the position changes (2 s below Max strength).",
        x,
        500.0,
        cw,
    );
    let warning = if too_much {
        ram.map(|total| {
            format!(
                "That is more than half of this PC's {} of memory.",
                memory_label(total)
            )
        })
    } else if threads > s.cpus {
        Some(format!(
            "This PC has {} threads; more than that only slows it down.",
            s.cpus
        ))
    } else {
        None
    };
    if let Some(warning) = warning {
        let style = Style::new(12.0, true, ORANGE);
        let warning = ui.fit(&warning, style, cw);
        ui.text(&warning, x, y + 26.0, style);
    }
}

fn board_section(p: &Panel, ui: &mut Ui, x: f32, cw: f32) {
    let c = ui.c;
    let s = &p.settings;
    label(ui, "Board reads per second", x, 96.0);
    if let Some(hz) = p.display_hz {
        ui.text(
            &format!("Display: {hz} Hz"),
            x + cw,
            96.0,
            Style::new(12.5, true, c.dim).align(Align::Right),
        );
    }
    let speeds: Vec<(String, Target, bool)> = READ_SPEEDS
        .iter()
        .map(|&n| {
            (
                format!("{n} / s"),
                act(Setting::ReadFps(n)),
                s.read_fps == n,
            )
        })
        .collect();
    ui.segmented(x - 2.0, 106.0, cw + 4.0, &speeds);
    note(
        ui,
        "More reads see each move sooner but use more CPU. 4 is plenty for most games; use 15 or 30 for bullet.",
        x,
        158.0,
        cw,
    );
    label(ui, "Move check", x, 214.0);
    let checks: Vec<(String, Target, bool)> = CONFIRM_CHOICES
        .iter()
        .map(|&(n, name)| (name.to_string(), act(Setting::Confirm(n)), s.confirm == n))
        .collect();
    ui.segmented(x - 2.0, 224.0, cw + 4.0, &checks);
    note(
        ui,
        "How many reads in a row must agree before a move counts. Safe ignores more animations.",
        x,
        276.0,
        cw,
    );
    ui.toggle(
        x,
        306.0,
        cw,
        "Score badge on the board",
        s.badge,
        act(Setting::Badge(!s.badge)),
    );
    ui.toggle(
        x,
        346.0,
        cw,
        "Show the hint as an arrow",
        s.arrows,
        act(Setting::Arrows(!s.arrows)),
    );
    ui.button(
        Area::new(x, 394.0, cw, 44.0),
        "Select the board by hand",
        Icon::Grid,
        start(Action::SelectBoard),
        false,
    );
    ui.button(
        Area::new(x, 448.0, cw, 44.0),
        "Find the board again (Calibrate)",
        Icon::Target,
        run(Command::Calibrate),
        false,
    );
    note(
        ui,
        "Select by hand: drag a box around the board when it is not found by itself.",
        x,
        516.0,
        cw,
    );
}

fn widgets_section(p: &Panel, ui: &mut Ui, x: f32, cw: f32) {
    let s = &p.settings;
    label(ui, "Layout", x, 96.0);
    let layouts = vec![
        (
            "Separate widgets".to_string(),
            act(Setting::OnePanel(false)),
            !s.one_panel,
        ),
        (
            "One panel".to_string(),
            act(Setting::OnePanel(true)),
            s.one_panel,
        ),
    ];
    ui.segmented(x - 2.0, 106.0, cw + 4.0, &layouts);
    label(
        ui,
        if s.one_panel {
            "Show these in the panel"
        } else {
            "Show these widgets"
        },
        x,
        172.0,
    );
    let col = (cw - 28.0) / 2.0;
    for (i, widget) in Widget::OPTIONAL.iter().enumerate() {
        let shown = s.shows(*widget);
        ui.toggle(
            x + (i % 2) as f32 * (col + 28.0),
            184.0 + (i / 2) as f32 * 40.0,
            col,
            widget.title(),
            shown,
            act(Setting::Show(*widget, !shown)),
        );
    }
    ui.toggle(
        x,
        354.0,
        cw,
        "Lock in place (no dragging)",
        s.locked,
        act(Setting::Locked(!s.locked)),
    );
    ui.toggle(
        x,
        394.0,
        cw,
        "Start minimized (only the top bar)",
        s.start_folded,
        act(Setting::StartFolded(!s.start_folded)),
    );
    ui.button(
        Area::new(x, 440.0, cw, 44.0),
        "Put everything back in its place",
        Icon::Resync,
        act(Setting::ResetLayout),
        false,
    );
    note(
        ui,
        if s.one_panel {
            "Drag the panel by any empty spot. It grows to more columns when it does not fit."
        } else {
            "Drag a widget by any empty spot. Widgets you have not moved stay around the board."
        },
        x,
        512.0,
        cw,
    );
}

fn look_section(p: &Panel, ui: &mut Ui, x: f32, cw: f32) {
    let c = ui.c;
    let s = &p.settings;
    let current = s.colors;
    label(ui, "Themes", x, 96.0);
    let chip_w = (cw - 4.0 * 8.0) / 5.0;
    for (i, (name, colors)) in THEMES.iter().enumerate() {
        let (col, row) = (i % 5, i / 5);
        let area = Area::new(
            x + col as f32 * (chip_w + 8.0),
            106.0 + row as f32 * 52.0,
            chip_w,
            44.0,
        );
        let target = act(Setting::Colors(*colors));
        ui.fill(area, 10.0, colors.background);
        ui.fill(
            Area::new(area.x + 6.0, area.y + 6.0, area.w - 26.0, 10.0),
            4.0,
            colors.buttons,
        );
        ui.circle(area.x + area.w - 11.0, area.y + 11.0, 4.5, colors.highlight);
        let style = Style::new(11.5, true, colors.text);
        let name = ui.fit(name, style, area.w - 12.0);
        ui.text(&name, area.x + 7.0, area.y + 36.0, style);
        if current == *colors {
            ui.frame(area, 10.0, c.accent, 2.5);
        } else if ui.hovered(target) {
            ui.frame(area, 10.0, c.dim, 1.5);
        } else {
            ui.frame_rgba(area, 10.0, c.edge, 1.0);
        }
        ui.targets.push((area, target));
    }
    label(ui, "Change one part", x, 230.0);
    let parts: Vec<(String, Target, bool)> = PARTS
        .iter()
        .map(|(part, name)| (name.to_string(), Target::Part(*part), p.part == *part))
        .collect();
    ui.segmented(x - 2.0, 240.0, cw + 4.0, &parts);
    let swatch = 26.0;
    let gap = (cw - 8.0 * swatch) / 7.0;
    let chosen = current.get(p.part);
    for (i, color) in PALETTE.iter().enumerate() {
        let (col, row) = (i % 8, i / 8);
        let sx = x + col as f32 * (swatch + gap);
        let sy = 284.0 + row as f32 * 36.0;
        let area = Area::new(sx, sy, swatch, swatch);
        let target = act(Setting::Colors(current.with(p.part, *color)));
        ui.fill(area, 7.0, *color);
        if chosen == *color {
            ui.frame(
                Area::new(sx - 3.5, sy - 3.5, swatch + 7.0, swatch + 7.0),
                9.0,
                c.text,
                2.5,
            );
        } else if ui.hovered(target) {
            ui.frame(
                Area::new(sx - 3.0, sy - 3.0, swatch + 6.0, swatch + 6.0),
                9.0,
                c.dim,
                1.5,
            );
        } else {
            ui.frame_rgba(area, 7.0, c.edge, 1.0);
        }
        ui.targets.push((area, target));
    }
    label(ui, "Card opacity", x, 448.0);
    let opacities: Vec<(String, Target, bool)> = OPACITIES
        .iter()
        .map(|&o| {
            (
                format!("{o}%"),
                act(Setting::CardOpacity(o)),
                s.card_opacity == o,
            )
        })
        .collect();
    ui.segmented(x - 2.0, 458.0, cw + 4.0, &opacities);
    label(ui, "Widget size", x, 514.0);
    let scales: Vec<(String, Target, bool)> = SCALES
        .iter()
        .map(|&z| (format!("{z}%"), act(Setting::Scale(z)), s.scale == z))
        .collect();
    ui.segmented(x - 2.0, 524.0, cw + 4.0, &scales);
}

fn games_section(p: &Panel, ui: &mut Ui, x: f32, cw: f32) {
    let c = ui.c;
    let s = &p.settings;
    ui.toggle(
        x,
        82.0,
        cw,
        "Save every game (PGN)",
        s.save_games,
        act(Setting::SaveGames(!s.save_games)),
    );
    note(
        ui,
        "Games are saved in Documents/Rusty-chess games, one file per game.",
        x,
        134.0,
        cw,
    );
    ui.button(
        Area::new(x, 156.0, cw, 44.0),
        "Open the saved games folder",
        Icon::Folder,
        start(Action::OpenGames),
        false,
    );
    ui.button(
        Area::new(x, 210.0, cw, 44.0),
        "Copy this game (PGN)",
        Icon::Copy,
        start(Action::CopyPgn),
        false,
    );
    ui.button(
        Area::new(x, 264.0, cw, 44.0),
        "Open this game in lichess",
        Icon::External,
        start(Action::OpenLichess),
        false,
    );
    let quit = Area::new(x, 340.0, cw, 44.0);
    ui.wide_button(quit, "Quit Rusty-chess", run(Command::Quit), RED);
    ui.frame(quit, 11.0, RED, 1.5);
    ui.text(
        &format!(
            "Rusty-chess {} · {}",
            env!("CARGO_PKG_VERSION"),
            p.status.engine_name
        ),
        x + cw / 2.0,
        430.0,
        Style::new(12.5, true, c.text).align(Align::Center),
    );
    ui.text(
        "Settings are saved in ~/.config/chess-helper/config.toml",
        x + cw / 2.0,
        450.0,
        Style::new(11.5, false, c.dim).align(Align::Center),
    );
    ui.text(
        "Update with: chess-helper update",
        x + cw / 2.0,
        470.0,
        Style::new(11.5, false, c.dim).align(Align::Center),
    );
}
