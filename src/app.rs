use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Rect, RichText, Sense, Stroke, Vec2, ViewportCommand, pos2, vec2};
use squeeze_textures::{
    engine::{Alpha, Options, RULE_SIZES},
    jobs::{self, Event, Finished, Input},
    vault::Vault,
};
use std::{
    path::PathBuf,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

// Colours taken from the logo circle (#CD592F on white).
const EMBER: Color32 = Color32::from_rgb(205, 89, 47);
const EMBER_LIGHT: Color32 = Color32::from_rgb(242, 143, 103);
const RAIL: Color32 = Color32::from_rgb(30, 20, 17);
const CARD: Color32 = Color32::from_rgb(42, 33, 32);
const CONTROL: Color32 = Color32::from_rgb(58, 46, 44);
const EDGE: Color32 = Color32::from_rgb(88, 62, 54);
const INK: Color32 = Color32::from_rgb(250, 245, 243);
const MUTED: Color32 = Color32::from_rgb(194, 176, 170);
const GOOD: Color32 = Color32::from_rgb(110, 214, 154);
const WARN: Color32 = Color32::from_rgb(255, 193, 79);

const SIZES: [u32; 7] = [4096, 2048, 1024, 512, 256, 128, 64];
const CPU: [(f32, &str); 4] = [(1.0, "Maximum (100%)"), (0.75, "High (75%)"), (0.5, "Medium (50%)"), (0.25, "Low (25%)")];
const LIMITS: [(u64, &str); 3] = [(512 << 20, "512 MB"), (2 << 30, "2 GB"), (10 << 30, "10 GB")];

pub fn logo_image() -> egui::ColorImage {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/logo.png")));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let decoded = decoder.read_info().ok().and_then(|mut r| {
        let mut buf = vec![0; r.output_buffer_size()?];
        let info = r.next_frame(&mut buf).ok()?;
        (info.color_type == png::ColorType::Rgba).then(|| egui::ColorImage::from_rgba_unmultiplied([info.width as usize, info.height as usize], &buf[..info.buffer_size()]))
    });
    decoded.unwrap_or_else(|| egui::ColorImage::filled([1, 1], EMBER))
}

fn size_text(n: u64) -> String {
    match n {
        0..1024 => format!("{n} B"),
        1024..1_048_576 => format!("{:.1} KB", n as f64 / 1024.0),
        1_048_576..1_073_741_824 => format!("{:.1} MB", n as f64 / 1_048_576.0),
        _ => format!("{:.2} GB", n as f64 / 1_073_741_824.0),
    }
}

enum State {
    Waiting,
    Working(u8),
    Done(Result<Finished, String>),
}

struct Item {
    id: u64,
    input: Input,
    state: State,
    replaced: bool,
}

#[derive(PartialEq, Clone, Copy)]
enum Panel {
    None,
    Settings,
    Rules,
    Replace,
}

pub struct App {
    vault: Result<Vault, String>,
    opts: Options,
    cpu: f32,
    items: Vec<Item>,
    next_id: u64,
    events: Option<Receiver<Event>>,
    replacing: Option<Receiver<(u64, Result<(), String>)>>,
    backup: bool,
    failed: usize,
    scan: Option<Receiver<(Vec<Input>, usize)>>,
    panel: Panel,
    tag_input: String,
    custom_size: u32,
    custom_target: Option<u32>,
    message: String,
    logo: egui::TextureHandle,
    sys: Option<sysinfo::System>,
    sys_at: Instant,
}

fn threads(cpu: f32) -> usize {
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    ((cores as f32 * cpu).round() as usize).max(1)
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        let ctx = &cc.egui_ctx;
        let mut fonts = egui::FontDefinitions::default();
        for (name, family, bytes) in [
            ("open", FontFamily::Proportional, &include_bytes!("../assets/OpenSans-Regular.ttf")[..]),
            ("semi", FontFamily::Name("semi".into()), &include_bytes!("../assets/OpenSans-Semibold.ttf")[..]),
        ] {
            fonts.font_data.insert(name.into(), egui::FontData::from_static(bytes).into());
            let mut list = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
            list.insert(0, name.into());
            fonts.families.insert(family, list);
        }
        ctx.set_fonts(fonts);
        ctx.set_theme(egui::Theme::Dark);
        ctx.all_styles_mut(|s| {
            s.spacing.button_padding = vec2(12.0, 6.0);
            s.spacing.item_spacing = vec2(8.0, 8.0);
            s.spacing.interact_size.y = 30.0;
            s.interaction.selectable_labels = false;
            let v = &mut s.visuals;
            v.override_text_color = Some(INK);
            v.window_fill = CARD;
            v.panel_fill = CARD;
            v.extreme_bg_color = RAIL;
            v.window_stroke = Stroke::new(1.0, EDGE);
            v.selection.bg_fill = EMBER;
            v.selection.stroke = Stroke::new(1.0, INK);
            for (w, fill, line) in [
                (&mut v.widgets.inactive, CONTROL, EDGE),
                (&mut v.widgets.hovered, EDGE, EMBER),
                (&mut v.widgets.active, EMBER, EMBER_LIGHT),
                (&mut v.widgets.open, CONTROL, EMBER),
            ] {
                w.weak_bg_fill = fill;
                w.bg_fill = fill;
                w.bg_stroke = Stroke::new(1.0, line);
                w.corner_radius = CornerRadius::same(6);
            }
        });
        App {
            vault: Vault::open().map_err(|e| format!("Cannot create the temporary folder: {e}")),
            opts: Options::default(),
            cpu: 0.5,
            items: Vec::new(),
            next_id: 0,
            events: None,
            replacing: None,
            backup: true,
            failed: 0,
            scan: None,
            panel: Panel::None,
            tag_input: String::new(),
            custom_size: 1536,
            custom_target: None,
            message: String::new(),
            logo: ctx.load_texture("logo", logo_image(), egui::TextureOptions::LINEAR),
            sys: sysinfo::System::new().ok(),
            sys_at: Instant::now(),
        }
    }

    fn busy(&self) -> bool {
        self.events.is_some() || self.replacing.is_some()
    }

    /// Items with a compressed copy that has not replaced its original yet.
    fn replaceable(&self) -> Vec<(u64, Input, Finished)> {
        self.items
            .iter()
            .filter_map(|i| match &i.state {
                State::Done(Ok(done)) if !i.replaced => Some((i.id, i.input.clone(), done.clone())),
                _ => None,
            })
            .collect()
    }

    fn replace(&mut self, ctx: &egui::Context) {
        let list = self.replaceable();
        let Ok(vault) = self.vault.clone() else { return };
        if list.is_empty() || self.busy() {
            return;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        jobs::replace(list, vault, self.backup, tx, move || ctx.request_repaint());
        self.replacing = Some(rx);
        self.failed = 0;
        self.message = "Replacing originals…".into();
    }

    fn receive_replaced(&mut self) {
        let Some(rx) = &self.replacing else { return };
        loop {
            match rx.try_recv() {
                Ok((id, result)) => {
                    let Some(item) = self.items.iter_mut().find(|i| i.id == id) else { continue };
                    match result {
                        Ok(()) => item.replaced = true,
                        Err(why) => {
                            self.failed += 1;
                            if let State::Done(Ok(done)) = &mut item.state {
                                done.note = format!("Not replaced: {why}");
                            }
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.replacing = None;
                    let done = self.items.iter().filter(|i| i.replaced).count();
                    self.message = format!("Originals replaced: {done}.");
                    if self.failed > 0 {
                        self.message += &format!(" Not replaced: {}. Close the game or FiveM and try again.", self.failed);
                    }
                    if self.backup
                        && done > 0
                        && let Ok(v) = &self.vault
                    {
                        self.message += &format!(" Backups are in {}.", v.backups().display());
                    }
                    break;
                }
            }
        }
    }

    fn add(&mut self, ctx: &egui::Context, roots: Vec<PathBuf>) {
        if roots.is_empty() || self.busy() || self.scan.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let (limit, ctx) = (self.opts.max_input, ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(jobs::collect(&roots, limit));
            ctx.request_repaint();
        });
        self.scan = Some(rx);
        self.message = "Reading folders…".into();
    }

    fn receive(&mut self) {
        if let Some((found, skipped)) = self.scan.as_ref().and_then(|r| r.try_recv().ok()) {
            self.scan = None;
            let mut known: std::collections::HashSet<PathBuf> = self.items.iter().map(|i| i.input.path.clone()).collect();
            for input in found {
                if self.items.len() < jobs::MAX_FILES && known.insert(input.path.clone()) {
                    self.next_id += 1;
                    self.items.push(Item {
                        id: self.next_id,
                        input,
                        state: State::Waiting,
                        replaced: false,
                    });
                }
            }
            self.message = if skipped > 0 {
                format!("Skipped {skipped} files that are not .ytd or are over the size limit.")
            } else {
                String::new()
            };
        }
        self.receive_replaced();
        let Some(rx) = &self.events else { return };
        let mut index: Option<std::collections::HashMap<u64, usize>> = None;
        loop {
            match rx.try_recv() {
                Ok(event) => {
                    let index = index.get_or_insert_with(|| self.items.iter().enumerate().map(|(n, i)| (i.id, n)).collect());
                    let (id, state) = match event {
                        Event::Progress(id, p) => (id, State::Working(p)),
                        Event::Done(id, r) => (id, State::Done(r)),
                    };
                    if let Some(&n) = index.get(&id) {
                        self.items[n].state = state;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.events = None;
                    self.message = "Done. Press Replace originals, or copy the new files out. Closing the app deletes them.".into();
                    break;
                }
            }
        }
    }

    fn compress(&mut self, ctx: &egui::Context) {
        let Ok(vault) = self.vault.clone() else { return };
        if !self.items.iter().any(|i| matches!(i.state, State::Waiting)) {
            for item in &mut self.items {
                item.state = State::Waiting;
                item.replaced = false;
                // A replaced original is now smaller than when it was added.
                item.input.size = std::fs::metadata(&item.input.path).map_or(item.input.size, |m| m.len());
            }
        }
        let queue: Vec<(u64, Input)> = self.items.iter().filter(|i| matches!(i.state, State::Waiting)).map(|i| (i.id, i.input.clone())).collect();
        let mut opts = self.opts.clone();
        opts.custom = self.custom_target.map(|t| (self.custom_size, t));
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        jobs::start(queue, opts, vault, threads(self.cpu), tx, move || ctx.request_repaint());
        self.events = Some(rx);
        self.message = "Compressing…".into();
    }

    fn open_output(&mut self) {
        let Ok(vault) = &self.vault else { return };
        // Full paths where the system has one, so a planted program on PATH is never run.
        let program = if cfg!(windows) {
            PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("explorer.exe")
        } else if cfg!(target_os = "macos") {
            "/usr/bin/open".into()
        } else {
            "/usr/bin/xdg-open".into()
        };
        if std::process::Command::new(program).arg(vault.output()).spawn().is_err() {
            self.message = "Could not open the folder.".into();
        }
    }
}

fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, EDGE))
        .corner_radius(10)
        .inner_margin(14)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

fn semi(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name("semi".into())))
}

fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED).size(12.5)
}

fn column(ui: &mut egui::Ui, label: &str, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(vec2(width, 52.0), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(muted(label));
        add(ui);
    });
}

fn size_pick(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, value: &mut Option<u32>, none: &str, below: u32) {
    egui::ComboBox::from_id_salt(id)
        .width(96.0)
        .wrap_mode(egui::TextWrapMode::Extend)
        .selected_text(value.map_or(none.to_string(), |v| v.to_string()))
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, none);
            for s in SIZES.into_iter().filter(|&s| s < below) {
                ui.selectable_value(value, Some(s), s.to_string());
            }
        });
}

fn alpha_text(a: Alpha) -> &'static str {
    match a {
        Alpha::Off => "Leave as is",
        Alpha::Exact => "Remove if fully opaque",
        Alpha::Near => "Remove if nearly opaque",
    }
}

/// The current settings as short (what, result) pairs.
fn plan(o: &Options, custom: Option<(u32, u32)>) -> Vec<(String, String)> {
    let mut list: Vec<(String, String)> = RULE_SIZES
        .iter()
        .zip(o.rules)
        .filter_map(|(from, to)| to.map(|t| (format!("{from} textures"), format!("to {t}"))))
        .collect();
    if let Some((from, to)) = custom {
        list.push((format!("{from} textures"), format!("to {to}")));
    }
    if let Some(m) = o.max {
        list.push(("Nothing above".into(), m.to_string()));
    }
    if let Some(n) = o.normal {
        list.push(("Normal / spec maps".into(), format!("up to {n}")));
    }
    if let (Some(t), false) = (o.tagged, o.tags.is_empty()) {
        list.push((format!("Names with {}", o.tags.join(" or ")), format!("up to {t}")));
    }
    match o.alpha {
        Alpha::Off => {}
        Alpha::Exact => list.push(("Unused alpha".into(), "removed if fully opaque".into())),
        Alpha::Near => list.push(("Unused alpha".into(), "removed if nearly opaque".into())),
    }
    list
}

/// One readable tag per setting, wrapping onto as many lines as needed.
fn plan_tags(ui: &mut egui::Ui, list: &[(String, String)]) {
    if list.is_empty() {
        ui.label(muted("Choose a max size or a rule to start shrinking."));
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (what, result) in list {
            let mut job = egui::text::LayoutJob::default();
            job.append(what, 0.0, egui::TextFormat::simple(FontId::proportional(12.5), MUTED));
            job.append(result, 6.0, egui::TextFormat::simple(FontId::new(13.0, FontFamily::Name("semi".into())), INK));
            let text = ui.painter().layout_job(job);
            let (rect, _) = ui.allocate_exact_size(text.size() + vec2(18.0, 8.0), Sense::hover());
            ui.painter().rect(rect, 6, CONTROL, Stroke::new(1.0, EDGE), egui::StrokeKind::Inside);
            ui.painter().galley(rect.center() - text.size() / 2.0, text, INK);
        }
    });
}

/// Frameless window: move from the top strip, resize from the edges.
fn window_chrome(ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let full = ui.max_rect();
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let drag = ui.interact(
        Rect::from_min_size(full.min, vec2(full.width() - 140.0, 36.0)),
        ui.scope_id().with("drag"),
        Sense::click_and_drag(),
    );
    if drag.double_clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if drag.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    for (n, hint) in ["Close", "Maximise", "Minimise"].iter().enumerate() {
        let r = Rect::from_min_size(pos2(full.right() - 46.0 * (n as f32 + 1.0), full.top()), vec2(46.0, 34.0));
        let hit = ui.interact(r, ui.scope_id().with(hint), Sense::click()).on_hover_text(*hint);
        if hit.hovered() || hit.has_focus() {
            ui.painter().rect_filled(r, 0, if n == 0 { Color32::from_rgb(196, 43, 28) } else { CONTROL });
        }
        let (p, c, line) = (ui.painter(), r.center(), Stroke::new(1.2, INK));
        match n {
            0 => {
                p.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], line);
                p.line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], line);
            }
            1 => {
                p.rect_stroke(Rect::from_center_size(c, vec2(10.0, 10.0)), 0, line, egui::StrokeKind::Middle);
            }
            _ => {
                p.line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], line);
            }
        }
        if hit.clicked() {
            ctx.send_viewport_cmd(match n {
                0 => ViewportCommand::Close,
                1 => ViewportCommand::Maximized(!maximized),
                _ => ViewportCommand::Minimized(true),
            });
        }
    }
    let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    let e = 5.0;
    let (w, ea, n, s) = (p.x < full.left() + e, p.x > full.right() - e, p.y < full.top() + e, p.y > full.bottom() - e);
    use egui::{CursorIcon as C, ResizeDirection as D};
    let edge = match (n, s, w, ea) {
        (true, _, true, _) => Some((D::NorthWest, C::ResizeNorthWest)),
        (true, _, _, true) => Some((D::NorthEast, C::ResizeNorthEast)),
        (_, true, true, _) => Some((D::SouthWest, C::ResizeSouthWest)),
        (_, true, _, true) => Some((D::SouthEast, C::ResizeSouthEast)),
        (true, ..) => Some((D::North, C::ResizeNorth)),
        (_, true, ..) => Some((D::South, C::ResizeSouth)),
        (_, _, true, _) => Some((D::West, C::ResizeWest)),
        (_, _, _, true) => Some((D::East, C::ResizeEast)),
        _ => None,
    };
    if let Some((direction, cursor)) = edge.filter(|_| !maximized) {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}

impl App {
    fn rail(&mut self, ui: &mut egui::Ui, full: Rect) {
        let rail = Rect::from_min_size(full.min, vec2(60.0, full.height()));
        ui.painter().rect_filled(rail, 0, RAIL);
        let logo = Rect::from_center_size(pos2(rail.center().x, rail.top() + 30.0), Vec2::splat(36.0));
        // White disc behind the mark, as its cut-outs are meant to read as white.
        ui.painter().circle_filled(logo.center(), 17.0, Color32::WHITE);
        ui.painter().image(self.logo.id(), logo, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        let cog = Rect::from_center_size(pos2(rail.center().x, rail.bottom() - 30.0), Vec2::splat(40.0));
        let hit = ui.interact(cog, ui.scope_id().with("cog"), Sense::click()).on_hover_text("Settings");
        if hit.hovered() || hit.has_focus() || self.panel == Panel::Settings {
            ui.painter().rect_filled(cog, 8, CONTROL);
        }
        let (c, line) = (cog.center(), Stroke::new(2.0, INK));
        ui.painter().circle_stroke(c, 7.0, line);
        ui.painter().circle_stroke(c, 2.5, line);
        for k in 0..8 {
            let d = Vec2::angled(k as f32 * std::f32::consts::FRAC_PI_4);
            ui.painter().line_segment([c + d * 7.5, c + d * 11.0], Stroke::new(3.0, INK));
        }
        if hit.clicked() {
            self.panel = Panel::Settings;
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let (ready, busy) = (!self.items.is_empty() && self.scan.is_none() && self.vault.is_ok(), self.busy());
        let done = !self.items.is_empty() && self.items.iter().all(|i| matches!(i.state, State::Done(_)));
        card(ui, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                egui::Grid::new("sizes").num_columns(5).spacing([12.0, 8.0]).show(ui, |ui| {
                    column(ui, "Max size", 104.0, |ui| size_pick(ui, "max", &mut self.opts.max, "Off", u32::MAX));
                    for (i, from) in RULE_SIZES.into_iter().enumerate() {
                        column(ui, &format!("{from} textures"), 104.0, |ui| {
                            size_pick(ui, ("rule", from), &mut self.opts.rules[i], "Unchanged", from)
                        });
                        // Max size and 4096 to 512 make the first row.
                        if i == 3 {
                            ui.end_row();
                        }
                    }
                    column(ui, "Custom size", 170.0, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.add_sized([52.0, 30.0], egui::DragValue::new(&mut self.custom_size).range(16..=16384))
                                .on_hover_text("Textures of exactly this size. Click to type.");
                            size_pick(ui, "custom", &mut self.custom_target, "Unchanged", self.custom_size);
                        });
                    });
                    column(ui, "Normal / spec", 104.0, |ui| size_pick(ui, "normal", &mut self.opts.normal, "Unchanged", 4096));
                    column(ui, "Unused alpha", 140.0, |ui| {
                        let short = match self.opts.alpha {
                            Alpha::Off => "Leave as is",
                            Alpha::Exact => "If fully opaque",
                            Alpha::Near => "If nearly opaque",
                        };
                        egui::ComboBox::from_id_salt("alpha")
                            .width(130.0)
                            .wrap_mode(egui::TextWrapMode::Extend)
                            .selected_text(short)
                            .show_ui(ui, |ui| {
                                for a in [Alpha::Off, Alpha::Exact, Alpha::Near] {
                                    ui.selectable_value(&mut self.opts.alpha, a, alpha_text(a));
                                }
                            });
                    });
                    ui.end_row();
                });
            });
            ui.separator();
            plan_tags(ui, &plan(&self.opts, self.custom_target.map(|t| (self.custom_size, t))));
            ui.horizontal(|ui| {
                ui.set_height(36.0);
                let label = if self.opts.tags.is_empty() {
                    "Exclusions".to_string()
                } else {
                    format!("Exclusions ({})", self.opts.tags.len())
                };
                if ui.button(label).clicked() {
                    self.panel = Panel::Rules;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if busy {
                        "Working…"
                    } else if done {
                        "Compress again"
                    } else {
                        "Compress"
                    };
                    let button = egui::Button::new(semi(label, 14.0)).fill(EMBER).min_size(vec2(132.0, 36.0));
                    if ui.add_enabled(ready && !busy, button).clicked() {
                        self.compress(ui.ctx());
                    }
                });
            });
        });
    }

    fn progress_card(&self, ui: &mut egui::Ui) {
        let (mut before, mut after, mut smaller, mut finished) = (0u64, 0u64, 0, 0.0f32);
        for item in &self.items {
            match &item.state {
                State::Done(r) => {
                    finished += 1.0;
                    if let Ok(done) = r {
                        before += item.input.size;
                        after += done.size;
                        smaller += 1;
                    }
                }
                State::Working(p) => finished += *p as f32 / 100.0,
                State::Waiting => {}
            }
        }
        let saved = if before > 0 { 100.0 * (1.0 - after as f64 / before as f64) } else { 0.0 };
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 130.0);
                    let text = match &self.vault {
                        Err(e) => e.clone(),
                        Ok(_) if smaller > 0 => format!(
                            "{} became {} across {smaller} {}",
                            size_text(before),
                            size_text(after),
                            if smaller == 1 { "file" } else { "files" }
                        ),
                        Ok(_) => "Compressed files are held in a temporary folder until you close the app.".into(),
                    };
                    ui.add(egui::Label::new(text).truncate());
                    let fraction = finished / self.items.len().max(1) as f32;
                    ui.add(egui::ProgressBar::new(fraction).desired_height(8.0).fill(EMBER));
                });
                ui.with_layout(Layout::top_down(Align::Max), |ui| {
                    ui.label(semi(format!("{saved:.0}%"), 22.0).color(EMBER_LIGHT));
                    ui.label(muted("smaller on disk"));
                });
            });
        });
    }

    fn file_list(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy();
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(semi(format!("All files ({})", self.items.len()), 14.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Open folder").clicked() {
                        self.open_output();
                    }
                    if ui.add_enabled(!busy && !self.items.is_empty(), egui::Button::new("Clear list")).clicked() {
                        self.items.clear();
                        self.message.clear();
                    }
                    let count = self.replaceable().len();
                    ui.add_enabled_ui(!busy && self.scan.is_none(), |ui| {
                        if ui.button("Add folder").clicked()
                            && let Some(dirs) = rfd::FileDialog::new().pick_folders()
                        {
                            self.add(ui.ctx(), dirs);
                        }
                        if ui.button("Add files").clicked()
                            && let Some(files) = rfd::FileDialog::new().add_filter("Texture dictionary", &["ytd"]).pick_files()
                        {
                            self.add(ui.ctx(), files);
                        }
                        if count > 0 && ui.add(egui::Button::new(semi(format!("Replace originals ({count})"), 13.0)).fill(EMBER)).clicked() {
                            self.panel = Panel::Replace;
                        }
                    });
                });
            });
        });
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        if self.items.is_empty() {
            card(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(36.0);
                    ui.label(semi("Drop .ytd files or a vehicle pack folder here", 17.0));
                    ui.label(muted("Every .ytd in every subfolder is found. Originals change only if you press Replace originals."));
                    ui.add_space(36.0);
                });
            });
            return;
        }
        let mut remove = None;
        ui.spacing_mut().item_spacing.y = 8.0;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 58.0, self.items.len(), |ui, rows| {
            for n in rows {
                let item = &self.items[n];
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
                let p = ui.painter_at(rect);
                p.rect_filled(rect, 10, CARD);
                let name = item.input.rel.file_name().unwrap_or_default().to_string_lossy();
                let folder = item
                    .input
                    .rel
                    .parent()
                    .map(|f| f.iter().map(|c| c.to_string_lossy()).collect::<Vec<_>>().join(" / "))
                    .unwrap_or_default();
                let size = item.input.size;
                // `ratio` is the size now as a share of the original; `working` is job progress.
                let (right, colour, sub, ratio, working) = match &item.state {
                    State::Waiting => (size_text(size), MUTED, folder, 1.0, None),
                    State::Working(pc) => (format!("Compressing {pc}%"), EMBER_LIGHT, folder, 1.0, Some(*pc as f32 / 100.0)),
                    State::Done(Ok(done)) => (
                        format!("{} to {}{}", size_text(size), size_text(done.size), if item.replaced { ", replaced" } else { "" }),
                        GOOD,
                        done.note.clone(),
                        done.size as f32 / size.max(1) as f32,
                        None,
                    ),
                    State::Done(Err(why)) => (format!("{}, not changed", size_text(size)), WARN, why.clone(), 1.0, None),
                };
                p.text(rect.right_top() + vec2(-46.0, 9.0), Align2::RIGHT_TOP, right, FontId::proportional(13.0), colour);
                let shown = ui.ctx().animate_value_with_time(egui::Id::unique(("size", item.id)), ratio, 0.8).clamp(0.0, 1.0);
                let track = Rect::from_min_size(pos2(rect.right() - 196.0, rect.top() + 37.0), vec2(150.0, 7.0));
                p.rect_filled(track, 4, RAIL);
                let fill = if matches!(item.state, State::Done(Ok(_))) { GOOD } else { EDGE };
                p.rect_filled(Rect::from_min_size(track.min, vec2((track.width() * shown).max(3.0), track.height())), 4, fill);
                p.text(
                    pos2(track.left() - 8.0, track.center().y),
                    Align2::RIGHT_CENTER,
                    format!("{:.0}%", shown * 100.0),
                    FontId::new(12.0, FontFamily::Name("semi".into())),
                    colour,
                );
                let text = p.with_clip_rect(Rect::from_min_max(rect.min, pos2(rect.right() - 300.0, rect.bottom())));
                text.text(rect.min + vec2(14.0, 8.0), Align2::LEFT_TOP, name, FontId::new(14.0, FontFamily::Name("semi".into())), INK);
                text.text(rect.min + vec2(14.0, 31.0), Align2::LEFT_TOP, sub, FontId::proportional(12.0), MUTED);
                if let Some(done) = working {
                    let line = Rect::from_min_size(pos2(rect.left() + 14.0, rect.bottom() - 6.0), vec2((rect.width() - 28.0) * done, 3.0));
                    p.rect_filled(line, 2, EMBER);
                }
                if !busy {
                    let x = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), Vec2::splat(28.0));
                    let hit = ui.interact(x, ui.scope_id().with(("remove", item.id)), Sense::click()).on_hover_text("Remove from list");
                    if hit.hovered() || hit.has_focus() {
                        p.rect_filled(x, 6, CONTROL);
                    }
                    p.text(x.center(), Align2::CENTER_CENTER, "×", FontId::proportional(17.0), INK);
                    if hit.clicked() {
                        remove = Some(n);
                    }
                }
            }
        });
        if let Some(n) = remove {
            self.items.remove(n);
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if self.panel == Panel::None {
            return;
        }
        if self.panel == Panel::Replace {
            return self.confirm_replace(ctx);
        }
        let busy = self.busy();
        let modal = egui::Modal::new(egui::Id::unique("panel")).show(ctx, |ui| {
            ui.set_width(440.0);
            let settings = self.panel == Panel::Settings;
            ui.label(semi(if settings { "Settings" } else { "Exclusions" }, 18.0));
            ui.add_enabled_ui(!busy, |ui| {
                egui::ScrollArea::vertical()
                    .max_height((ui.ctx().content_rect().height() - 180.0).max(200.0))
                    .show(ui, |ui| if settings { self.settings_ui(ui) } else { self.rules_ui(ui) });
            });
            ui.separator();
            ui.button("Done").clicked()
        });
        if modal.inner || modal.should_close() {
            self.panel = Panel::None;
        }
    }

    fn confirm_replace(&mut self, ctx: &egui::Context) {
        let count = self.replaceable().len();
        let modal = egui::Modal::new(egui::Id::unique("replace")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(semi("Replace original files", 18.0));
            ui.label(format!(
                "This overwrites {count} original .ytd {} with the compressed version, where it is now.",
                if count == 1 { "file" } else { "files" }
            ));
            ui.checkbox(&mut self.backup, "Keep a backup of the originals");
            let note = match &self.vault {
                Ok(v) if self.backup => format!("Backups are saved in {}.", v.backups().display()),
                _ => "Without a backup this cannot be undone.".into(),
            };
            ui.label(muted(note));
            ui.separator();
            ui.horizontal(|ui| {
                let cancel = ui.button("Cancel").clicked();
                let confirm = ui.add(egui::Button::new("Replace originals").fill(EMBER)).clicked();
                (cancel, confirm)
            })
            .inner
        });
        let (cancel, confirm) = modal.inner;
        if confirm {
            self.replace(ctx);
        }
        if confirm || cancel || modal.should_close() {
            self.panel = Panel::None;
        }
    }

    fn settings_ui(&mut self, ui: &mut egui::Ui) {
        if self.sys_at.elapsed() > Duration::from_secs(1) {
            if let Some(sys) = &mut self.sys {
                sys.refresh_cpu_usage();
            }
            self.sys_at = Instant::now();
        }
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        egui::Grid::new("settings").num_columns(2).spacing([24.0, 10.0]).show(ui, |ui| {
            ui.label("CPU usage");
            let current = CPU.iter().find(|c| c.0 == self.cpu).map_or("", |c| c.1);
            egui::ComboBox::from_id_salt("cpu").width(180.0).selected_text(current).show_ui(ui, |ui| {
                for (v, name) in CPU {
                    ui.selectable_value(&mut self.cpu, v, name);
                }
            });
            ui.end_row();
            ui.label("Largest file to accept");
            let current = LIMITS.iter().find(|l| l.0 == self.opts.max_input).map_or("", |l| l.1);
            egui::ComboBox::from_id_salt("limit").width(180.0).selected_text(current).show_ui(ui, |ui| {
                for (v, name) in LIMITS {
                    ui.selectable_value(&mut self.opts.max_input, v, name);
                }
            });
            ui.end_row();
        });
        ui.label(muted(format!(
            "Threads in use: {}. PC CPU at {:.0}%. Very large files need a lot of free memory.",
            threads(self.cpu),
            self.sys.as_ref().map_or(0.0, |s| s.global_cpu_usage())
        )));
        ui.add_space(10.0);
        ui.label(muted(
            "Works offline. Compressed files are temporary and deleted on close. Originals are overwritten only when you confirm Replace.",
        ));
        ui.label(muted(concat!("Version ", env!("CARGO_PKG_VERSION"), ". Copyright © 2026 Lemon.")));
    }

    fn rules_ui(&mut self, ui: &mut egui::Ui) {
        ui.label("Names containing any of these words");
        let entry = ui.add(egui::TextEdit::singleline(&mut self.tag_input).hint_text("Type a word, then press Enter").char_limit(64));
        if (entry.lost_focus() || self.tag_input.contains(',')) && !self.tag_input.trim().is_empty() {
            for word in self.tag_input.split(',').map(|w| w.trim().to_lowercase()) {
                if !word.is_empty() && self.opts.tags.len() < 32 && !self.opts.tags.contains(&word) {
                    self.opts.tags.push(word);
                }
            }
            self.tag_input.clear();
        }
        let mut drop = None;
        ui.horizontal_wrapped(|ui| {
            for (n, tag) in self.opts.tags.iter().enumerate() {
                if ui.button(format!("{tag}  ×")).clicked() {
                    drop = Some(n);
                }
            }
        });
        if let Some(n) = drop {
            self.opts.tags.remove(n);
        }
        ui.horizontal(|ui| {
            ui.label("become at most");
            size_pick(ui, "tagged", &mut self.opts.tagged, "Unchanged", 4096);
        });
        ui.separator();
        plan_tags(ui, &plan(&self.opts, self.custom_target.map(|t| (self.custom_size, t))));
    }
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Ok(vault) = &self.vault {
            vault.clean_up();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive();
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        self.add(&ctx, dropped);

        let full = ui.max_rect();
        // Ember-to-charcoal wash behind the cards, with a faint logo watermark.
        let mut mesh = egui::Mesh::default();
        for (pos, colour) in [
            (full.left_top(), Color32::from_rgb(168, 67, 31)),
            (full.right_top(), Color32::from_rgb(112, 47, 28)),
            (full.right_bottom(), Color32::from_rgb(37, 24, 21)),
            (full.left_bottom(), Color32::from_rgb(96, 40, 24)),
        ] {
            mesh.colored_vertex(pos, colour);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(mesh);
        let mark = Rect::from_center_size(full.center() + vec2(30.0, 40.0), Vec2::splat(420.0));
        ui.painter()
            .image(self.logo.id(), mark, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::from_white_alpha(14));

        self.rail(ui, full);
        let body = Rect::from_min_max(full.min + vec2(60.0 + 22.0, 42.0), full.max - vec2(22.0, 16.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            self.toolbar(ui);
            self.progress_card(ui);
            self.file_list(ui);
        });
        window_chrome(ui);
        self.dialogs(&ctx);
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            ui.painter().rect_stroke(full.shrink(6.0), 8, Stroke::new(3.0, EMBER_LIGHT), egui::StrokeKind::Inside);
        }
    }
}
