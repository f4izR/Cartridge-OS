//! Dialogs drawn over the launcher window. Each one takes all input while it is up.

use super::icons::Icon;
use super::music::{self, MusicPanel};
use super::settings::scan_directory_row;
use super::widgets::{drop_shadow, focus_ring, gradient_polygon, picture, text_elided, vertical_gradient, ButtonStyle, Kit};
use super::voice::VoicePanel;
use super::{fonts, update, Cmd};
use crate::input::Action;
use crate::model::Model;
use crate::services::theme::{self, parse_hex, to_hex};
use crate::services::artwork_cache;
use cartridge_core::{AppSettings, Game};
use egui::epaint::Hsva;
use egui::{pos2, vec2, Align2, Color32, Context, CursorIcon, Id, Order, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2};
use image::DynamicImage;

/// Size of the crop window, the shape of a tile's picture.
const CROP: Vec2 = vec2(300.0, 450.0);
const MAX_ZOOM: f32 = 3.0;
const ZOOM_STEP: f32 = 1.1;
/// Points the picture moves per gamepad poll with the stick fully tilted.
const PAN_SPEED: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorSlot {
    Start,
    End,
}

impl ColorSlot {
    pub fn get(self, settings: &AppSettings) -> &String {
        match self {
            Self::Start => &settings.theme_accent_color1,
            Self::End => &settings.theme_accent_color2,
        }
    }

    fn set(self, settings: &mut AppSettings, value: String) {
        match self {
            Self::Start => settings.theme_accent_color1 = value,
            Self::End => settings.theme_accent_color2 = value,
        }
    }
}

pub enum Modal {
    Power,
    /// Options for one game, next to its tile or at the mouse.
    GameMenu { id: i64, at: Option<Pos2> },
    Rename { id: i64, title: String, opened: bool },
    ConfirmRemove { id: i64 },
    Color { slot: ColorSlot, color: Hsva, hex: String, rgb: [String; 3] },
    Crop(Box<Crop>),
    Scan(Scan),
    Music(Box<MusicPanel>),
    Voice(Box<VoicePanel>),
    Update,
}

pub enum Outcome {
    Keep,
    Close,
    Replace(Modal),
}

pub struct Crop {
    id: i64,
    image: DynamicImage,
    texture: Option<TextureHandle>,
    view: CropView,
    accept: bool,
}

pub struct Scan {
    /// What the list below was scanned with.
    directory: Option<String>,
    recursive: bool,
    found: Vec<(Game, bool)>,
    scanning: bool,
}

impl Modal {
    pub fn crop(id: i64, image: DynamicImage) -> Self {
        let view = CropView::new(vec2(image.width() as f32, image.height() as f32));
        Self::Crop(Box::new(Crop { id, image, texture: None, view, accept: false }))
    }

    pub fn scan_results(directory: Option<String>, recursive: bool, found: Vec<Game>) -> Self {
        Self::Scan(Scan { directory, recursive, found: unticked(found), scanning: false })
    }

    pub fn color_picker(slot: ColorSlot, hex: &str) -> Self {
        let color = parse_hex(hex).unwrap_or(Color32::WHITE);
        let (hex, rgb) = color_texts(color);
        Self::Color { slot, color: color.into(), hex, rgb }
    }

    /// Identifies the dialog to the focus system.
    pub fn layer(&self) -> u64 {
        match self {
            Self::Power => 0,
            Self::GameMenu { .. } => 1,
            Self::Rename { .. } => 2,
            Self::ConfirmRemove { .. } => 3,
            Self::Color { .. } => 4,
            Self::Crop(_) => 5,
            Self::Scan(_) => 6,
            Self::Music(_) => 7,
            Self::Voice(_) => 8,
            Self::Update => 9,
        }
    }

    /// Buttons that open a menu also close it.
    pub fn closes_on(&self, action: Action) -> bool {
        matches!(
            (self, action),
            (Self::Power, Action::Power) | (Self::GameMenu { .. }, Action::Menu) | (Self::Music(_), Action::Music | Action::ToggleSearch)
                | (Self::Voice(_), Action::Voice | Action::Menu)
        )
    }

    /// True if the dialog used the button itself, so it shouldn't move the focus.
    pub fn handle(&mut self, action: Action) -> bool {
        let Self::Crop(crop) = self else { return false };
        match action {
            Action::Confirm => crop.accept = true,
            Action::Up => crop.view.set_zoom(crop.view.zoom * ZOOM_STEP),
            Action::Down => crop.view.set_zoom(crop.view.zoom / ZOOM_STEP),
            _ => return false,
        }
        true
    }

    pub fn handle_stick(&mut self, x: f32, y: f32) -> bool {
        let Self::Crop(crop) = self else { return false };
        crop.view.pan(vec2(x, -y) * PAN_SPEED);
        true
    }

    pub fn show(&mut self, ctx: &Context, kit: &mut Kit, model: &mut Model, tile: Option<Rect>, cover: Option<egui::TextureId>, commands: &mut Vec<Cmd>) -> Outcome {
        let screen = ctx.content_rect();
        let is_menu = matches!(self, Self::GameMenu { .. });
        let width = match self {
            Self::Power => 400.0,
            Self::GameMenu { .. } => 300.0,
            Self::Rename { .. } | Self::ConfirmRemove { .. } | Self::Update => 440.0,
            Self::Color { .. } => 284.0,
            Self::Crop(_) => CROP.x + 52.0,
            Self::Scan(_) => 620.0,
            Self::Music(_) | Self::Voice(_) => music::WIDTH,
        };
        // The height is only known after a first, invisible pass.
        let id = Id::new(("modal", self.layer()));
        let measured = ctx.data(|d| d.get_temp::<Vec2>(id));
        let size = measured.unwrap_or(vec2(width, 200.0));
        let corner = match self {
            Self::GameMenu { at, .. } => {
                let corner = at.unwrap_or_else(|| tile.map_or(screen.center(), |t| t.right_top() + vec2(8.0, 0.0)));
                // Right of the tile, or left of it when there is no room.
                let left = if corner.x + width > screen.right() - 8.0 { tile.filter(|_| at.is_none()).map_or(corner.x, |t| t.left()) - width - 8.0 } else { corner.x };
                pos2(left.max(8.0), corner.y.min(screen.bottom() - size.y - 8.0).max(8.0))
            }
            // Along the right edge, where their buttons are.
            Self::Music(_) | Self::Voice(_) => pos2(screen.right() - width - 32.0, screen.center().y - size.y / 2.0),
            _ => screen.center() - size / 2.0,
        };
        // Backdrop and dialog share one layer, so nothing can come between or swap them.
        let area = egui::Area::new(Id::new("modal")).order(Order::Foreground).fixed_pos(screen.min).constrain(false);
        area.show(ctx, |ui| {
            let backdrop = ui.allocate_rect(screen, Sense::click());
            if !is_menu {
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(160));
                if matches!(self, Self::Music(_) | Self::Voice(_)) && backdrop.clicked() {
                    return Outcome::Close;
                }
            } else if backdrop.clicked() || backdrop.secondary_clicked() {
                return Outcome::Close;
            }
            let place = Rect::from_min_size(corner.round(), vec2(width, screen.height()));
            let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(place));
            if measured.is_none() {
                ui.set_opacity(0.0);
            }
            let padding = if is_menu { 8 } else { 24 };
            let radius = if is_menu { 16 } else { 20 };
            let frame = egui::Frame::new().fill(theme::SURFACE).stroke(Stroke::new(1.0_f32, theme::HAIRLINE)).corner_radius(radius).inner_margin(padding);
            let body = Rect::from_min_size(place.min, size);
            ui.interact(body, id.with("body"), Sense::click()); // keeps clicks off the backdrop
            drop_shadow(ui.painter(), body, radius);
            let shown = frame.show(&mut ui, |ui| {
                ui.set_width(width - 2.0 * padding as f32 - 2.0);
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                self.contents(ui, kit, model, cover, commands)
            });
            let actual = shown.response.rect.size();
            if measured != Some(actual) {
                ctx.data_mut(|d| d.insert_temp(id, actual));
                ctx.request_repaint();
            }
            shown.inner
        })
        .inner
    }

    fn contents(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model, cover: Option<egui::TextureId>, commands: &mut Vec<Cmd>) -> Outcome {
        match self {
            Self::Power => power(ui, kit, model, commands),
            Self::GameMenu { id, .. } => game_menu(ui, kit, model, *id),
            Self::Rename { id, title, opened } => rename(ui, kit, model, *id, title, opened),
            Self::ConfirmRemove { id } => confirm_remove(ui, kit, model, *id),
            Self::Color { slot, color, hex, rgb } => color_picker(ui, kit, model, *slot, color, hex, rgb),
            Self::Crop(crop) => crop.show(ui, kit, model),
            Self::Scan(scan) => scan.show(ui, kit, model),
            Self::Music(panel) => panel.show(ui, kit, model, cover),
            Self::Voice(panel) => panel.show(ui, kit, model),
            Self::Update => update::show(ui, kit, model, commands),
        }
    }
}

fn dialog_title(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(fonts::semibold(22.0)).color(theme::TEXT));
    ui.add_space(16.0);
}

fn caption(ui: &mut Ui, text: &str, gap: f32) {
    ui.label(egui::RichText::new(text).font(fonts::semibold(13.0)).color(theme::TEXT_SECONDARY));
    ui.add_space(gap);
}

fn paragraph(ui: &mut Ui, text: &str, gap: f32) {
    ui.label(egui::RichText::new(text).font(fonts::regular(14.5)).color(theme::TEXT_SECONDARY));
    ui.add_space(gap);
}

/// Buttons along the right edge, given left to right. Returns the one pressed.
fn buttons(ui: &mut Ui, kit: &mut Kit, labels: [(&str, ButtonStyle); 2]) -> Option<usize> {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
        let mut pressed = None;
        for (i, (text, style)) in labels.into_iter().enumerate().rev() {
            if kit.button(ui, text, style) {
                pressed = Some(i);
            }
        }
        pressed
    })
    .inner
}

fn power(ui: &mut Ui, kit: &mut Kit, model: &Model, commands: &mut Vec<Cmd>) -> Outcome {
    let mut outcome = Outcome::Keep;
    dialog_title(ui, "Power");
    for (i, (icon, color, text, command)) in [
        (Icon::Minimize, theme::TEXT_MUTED, "Minimize", Cmd::Minimize),
        (Icon::ExitToDesktop, theme::INFORMATION, "Exit to Desktop", Cmd::CloseWindow),
        (Icon::Power, model.theme.accent, "Shut Down Cartridge OS", Cmd::ExitApp),
    ]
    .into_iter()
    .enumerate()
    {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
        let id = ui.id().with(text);
        // Leaving for the desktop is what people open this for.
        if i == 1 {
            kit.nav.prefer(id);
        }
        let (response, clicked) = kit.interact(ui, id, rect, 12.0);
        let fill = if response.hovered() { theme::BORDER } else { theme::HOVER };
        ui.painter().rect_filled(rect, 12.0, fill);
        kit.icons.paint(ui.painter(), icon, Rect::from_center_size(rect.left_center() + vec2(24.0, 0.0), Vec2::splat(20.0)), color);
        ui.painter().text(rect.left_center() + vec2(46.0, 0.0), Align2::LEFT_CENTER, text, fonts::semibold(16.0), theme::TEXT);
        if clicked {
            commands.push(command);
            outcome = Outcome::Close;
        }
        ui.add_space(8.0);
    }
    ui.add_space(4.0);
    let hint = format!(
        "{} to choose, {} to cancel",
        model.label(Action::Confirm),
        model.label(Action::Back)
    );
    ui.vertical_centered(|ui| ui.label(egui::RichText::new(hint).font(fonts::regular(14.0)).color(theme::TEXT_MUTED)));
    outcome
}

fn game_menu(ui: &mut Ui, kit: &mut Kit, model: &mut Model, id: i64) -> Outcome {
    let Some(tile) = model.library.get(id) else { return Outcome::Close };
    let title = tile.game.title.clone();
    let (can_revert_art, can_revert_background) = (tile.previous_artwork.is_some(), tile.game.custom_background_path.is_some());
    let mut item = |ui: &mut Ui, text: &str, enabled: bool| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
        let color = if enabled { theme::TEXT } else { theme::TEXT_MUTED };
        let clicked = enabled && {
            let (response, clicked) = kit.interact(ui, ui.id().with(text), rect.shrink2(vec2(2.0, 1.0)), 8.0);
            if response.hovered() {
                ui.painter().rect_filled(rect.shrink2(vec2(2.0, 1.0)), 8.0, theme::HOVER);
            }
            clicked
        };
        ui.painter().text(rect.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, text, fonts::regular(15.0), color);
        clicked
    };
    let line = |ui: &mut Ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
        ui.painter().hline(rect.x_range().shrink(10.0), rect.center().y, Stroke::new(1.0_f32, theme::BORDER));
    };

    let mut outcome = Outcome::Keep;
    if item(ui, "Rename Game", true) {
        outcome = Outcome::Replace(Modal::Rename { id, title: title.clone(), opened: false });
    }
    if item(ui, "Change Wallpaper", true) {
        model.change_artwork_with_dialog(id);
        outcome = Outcome::Close;
    }
    if item(ui, "Search Artwork Online", true) {
        model.search_images(&format!("{title} box art"));
        outcome = Outcome::Close;
    }
    if item(ui, "Revert to Previous Artwork", can_revert_art) {
        model.revert_artwork(id);
        outcome = Outcome::Close;
    }
    line(ui);
    if item(ui, "Change Home Background", true) {
        model.change_background_with_dialog(id);
        outcome = Outcome::Close;
    }
    if item(ui, "Search Home Background Online", true) {
        model.search_images(&format!("{title} wallpaper"));
        outcome = Outcome::Close;
    }
    if item(ui, "Revert Home Background", can_revert_background) {
        model.set_custom_background(id, None);
        outcome = Outcome::Close;
    }
    line(ui);
    if item(ui, "Delete Game", true) {
        outcome = Outcome::Replace(Modal::ConfirmRemove { id });
    }
    outcome
}

fn rename(ui: &mut Ui, kit: &mut Kit, model: &mut Model, id: i64, title: &mut String, opened: &mut bool) -> Outcome {
    dialog_title(ui, "Rename Game");
    let width = ui.available_width();
    let response = kit.text_field(ui, "title", title, width);
    if !std::mem::replace(opened, true) {
        response.request_focus();
        // Start with everything selected, ready to be typed over.
        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), response.id).unwrap_or_default();
        let end = egui::text::CCursor::new(title.chars().count());
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
        state.store(ui.ctx(), response.id);
    }
    let entered = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    ui.add_space(16.0);
    match buttons(ui, kit, [("Cancel", ButtonStyle::Secondary), ("Rename", ButtonStyle::Primary)]) {
        Some(0) => Outcome::Close,
        pressed if pressed.is_some() || entered => {
            model.rename_game(id, title);
            Outcome::Close
        }
        _ => Outcome::Keep,
    }
}

fn confirm_remove(ui: &mut Ui, kit: &mut Kit, model: &mut Model, id: i64) -> Outcome {
    let Some(tile) = model.library.get(id) else { return Outcome::Close };
    dialog_title(ui, "Remove Game");
    ui.label(egui::RichText::new(format!("Remove “{}” from Cartridge OS?", tile.game.title)).font(fonts::semibold(15.0)).color(theme::TEXT));
    ui.add_space(8.0);
    paragraph(ui, "This only removes it from the library — the game itself isn't touched.", 18.0);
    match buttons(ui, kit, [("Remove", ButtonStyle::Solid(theme::ERROR)), ("Cancel", ButtonStyle::Secondary)]) {
        Some(0) => {
            model.remove_game(id);
            Outcome::Close
        }
        Some(_) => Outcome::Close,
        None => Outcome::Keep,
    }
}

fn color_texts(color: Color32) -> (String, [String; 3]) {
    (to_hex(color), [color.r(), color.g(), color.b()].map(|c| c.to_string()))
}

fn color_picker(ui: &mut Ui, kit: &mut Kit, model: &mut Model, slot: ColorSlot, color: &mut Hsva, hex: &mut String, rgb: &mut [String; 3]) -> Outcome {
    const SIDE: f32 = 200.0;
    dialog_title(ui, if slot == ColorSlot::Start { "Start color" } else { "End color" });
    let hue = |h: f32| Color32::from(Hsva::new(h, 1.0, 1.0, 1.0));
    let mut moved = false;

    let (square, _) = ui.allocate_exact_size(vec2(ui.available_width(), SIDE), Sense::hover());
    let strip = Rect::from_min_size(square.min + vec2(SIDE + 10.0, 0.0), vec2(24.0, SIDE));
    let square = Rect::from_min_size(square.min, Vec2::splat(SIDE));

    let id = ui.id().with("square");
    let response = ui.interact(square, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::Crosshair);
    if let Some(at) = response.interact_pointer_pos() {
        color.s = ((at.x - square.left()) / SIDE).clamp(0.0, 1.0);
        color.v = 1.0 - ((at.y - square.top()) / SIDE).clamp(0.0, 1.0);
        moved = true;
    }
    let painter = ui.painter();
    painter.rect_filled(square, 0.0, hue(color.h));
    painter.add(super::widgets::horizontal_gradient(square, Color32::WHITE, Color32::TRANSPARENT));
    painter.add(vertical_gradient(square, Color32::TRANSPARENT, Color32::BLACK));
    let knob = pos2(square.left() + color.s * SIDE, square.top() + (1.0 - color.v) * SIDE);
    painter.circle_stroke(knob, 7.5, Stroke::new(1.0_f32, Color32::BLACK));
    painter.circle_stroke(knob, 6.0, Stroke::new(2.0_f32, Color32::WHITE));

    let id = ui.id().with("hue");
    let response = ui.interact(strip, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::Crosshair);
    if let Some(at) = response.interact_pointer_pos() {
        color.h = ((at.y - strip.top()) / SIDE).clamp(0.0, 0.999);
        moved = true;
    }
    // Left/Right turn the hue, so a controller can pick a colour too.
    kit.nav.item(ui, id, strip, true);
    let turn = kit.nav.adjustment(id);
    if turn != 0.0 {
        color.h = (color.h + turn / 36.0).rem_euclid(1.0);
        moved = true;
    }
    if kit.nav.shows_focus(id) {
        focus_ring(ui.painter(), strip, 4.0, kit.theme.accent);
    }
    for i in 0..6 {
        let at = |i: i32| strip.top() + SIDE * i as f32 / 6.0;
        let band = Rect::from_x_y_ranges(strip.x_range(), at(i)..=at(i + 1));
        ui.painter().add(vertical_gradient(band, hue(i as f32 / 6.0), hue((i + 1) as f32 / 6.0 % 1.0)));
    }
    let mark = Rect::from_center_size(pos2(strip.center().x, strip.top() + color.h * SIDE), vec2(24.0, 4.0));
    ui.painter().rect_stroke(mark, 0.0, Stroke::new(2.0_f32, Color32::WHITE), StrokeKind::Inside);
    ui.add_space(14.0);

    let (swatch, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    ui.painter().rect(swatch, 6.0, *color, Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);
    ui.add_space(14.0);
    if moved {
        (*hex, *rgb) = color_texts((*color).into());
    }

    let mut typed = None;
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 16.0) / 3.0;
        for (i, name) in ["R", "G", "B"].into_iter().enumerate() {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(name).font(fonts::regular(11.0)).color(theme::TEXT_SECONDARY));
                ui.add_space(4.0);
                if kit.text_field(ui, name, &mut rgb[i], width).changed() {
                    let parts = [0, 1, 2].map(|i| rgb[i].trim().parse::<u8>().ok());
                    if let [Some(r), Some(g), Some(b)] = parts {
                        let color = Color32::from_rgb(r, g, b);
                        *hex = to_hex(color);
                        typed = Some(color);
                    }
                }
            });
        }
    });
    ui.add_space(10.0);
    caption(ui, "Hex", 6.0);
    let width = ui.available_width();
    if kit.text_field(ui, "hex", hex, width).changed() {
        if let Some(color) = parse_hex(hex) {
            rgb.clone_from(&color_texts(color).1);
            typed = Some(color);
        }
    }
    if let Some(typed) = typed {
        *color = typed.into();
    }
    ui.add_space(16.0);
    match buttons(ui, kit, [("Cancel", ButtonStyle::Secondary), ("Select", ButtonStyle::Primary)]) {
        Some(0) => Outcome::Close,
        Some(_) => {
            slot.set(&mut model.settings, to_hex((*color).into()));
            model.settings_changed();
            Outcome::Close
        }
        None => Outcome::Keep,
    }
}

/// Which part of a picture shows through the crop window. The picture always covers it completely.
#[derive(Debug, Clone, Copy, PartialEq)]
struct CropView {
    picture: Vec2,
    /// Points per picture pixel.
    zoom: f32,
    fill: f32,
    /// The picture's top-left corner, relative to the window's.
    corner: Vec2,
}

impl CropView {
    fn new(picture: Vec2) -> Self {
        let fill = (CROP.x / picture.x).max(CROP.y / picture.y);
        Self { picture, zoom: fill, fill, corner: (CROP - picture * fill) / 2.0 }
    }

    /// Zooms around the middle of the window.
    fn set_zoom(&mut self, zoom: f32) {
        let zoom = zoom.clamp(self.fill, self.fill * MAX_ZOOM);
        let middle = (CROP / 2.0 - self.corner) / self.zoom;
        self.zoom = zoom;
        self.corner = CROP / 2.0 - middle * zoom;
        self.pan(Vec2::ZERO);
    }

    fn pan(&mut self, by: Vec2) {
        let lowest = (CROP - self.picture * self.zoom).min(Vec2::ZERO);
        self.corner = (self.corner + by).clamp(lowest, Vec2::ZERO);
    }

    /// Left, top, width and height in picture pixels.
    fn pixels(&self) -> (u32, u32, u32, u32) {
        let (max_width, max_height) = (self.picture.x as u32, self.picture.y as u32);
        let width = ((CROP.x / self.zoom).round() as u32).clamp(1, max_width);
        let height = ((CROP.y / self.zoom).round() as u32).clamp(1, max_height);
        let x = ((-self.corner.x / self.zoom).round().max(0.0) as u32).min(max_width - width);
        let y = ((-self.corner.y / self.zoom).round().max(0.0) as u32).min(max_height - height);
        (x, y, width, height)
    }
}

impl Crop {
    fn show(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model) -> Outcome {
        let hint = format!(
            "Drag or use the right stick to move the picture. The slider or D-pad zooms. {} to use it, {} to cancel.",
            model.label(Action::Confirm),
            model.label(Action::Back)
        );
        dialog_title(ui, "Fit Artwork");
        paragraph(ui, &hint, 14.0);
        let texture = self.texture.get_or_insert_with(|| {
            // Plenty for a 300 point window at full zoom, and within every GPU's limit.
            let preview = self.image.thumbnail(2048, 2048).into_rgba8();
            ui.ctx().load_texture("crop", artwork_cache::to_color_image(preview), egui::TextureOptions::LINEAR)
        });
        let (window, response) = ui.allocate_exact_size(CROP, Sense::drag());
        let response = response.on_hover_cursor(CursorIcon::Move);
        if response.dragged() {
            self.view.pan(response.drag_delta());
        }
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if response.contains_pointer() && scroll != 0.0 {
            self.view.set_zoom(self.view.zoom * (scroll / 400.0).exp());
        }
        let place = Rect::from_min_size(window.min + self.view.corner, self.view.picture * self.view.zoom);
        let painter = ui.painter().with_clip_rect(window);
        picture(&painter, texture.id(), place.size(), place, 0.0, true, 1.0, Color32::WHITE);
        ui.painter().rect_stroke(window, 0.0, Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Outside);
        ui.add_space(12.0);
        let mut zoom = self.view.zoom as f64;
        let range = self.view.fill as f64..=(self.view.fill * MAX_ZOOM) as f64;
        if kit.slider(ui, "zoom", &mut zoom, range, 0.0, CROP.x) {
            self.view.set_zoom(zoom as f32);
        }
        ui.add_space(16.0);
        let pressed = buttons(ui, kit, [("Cancel", ButtonStyle::Secondary), ("Use This Crop", ButtonStyle::Primary)]);
        if pressed == Some(0) {
            return Outcome::Close;
        }
        if pressed.is_none() && !std::mem::take(&mut self.accept) {
            return Outcome::Keep;
        }
        let (x, y, width, height) = self.view.pixels();
        match artwork_cache::save_crop(&self.image, x, y, width, height) {
            Ok(path) => model.set_artwork(self.id, &path.to_string_lossy()),
            Err(error) => model.show_error(format!("Couldn't save the crop: {error}")),
        }
        Outcome::Close
    }
}

fn unticked(found: Vec<Game>) -> Vec<(Game, bool)> {
    found.into_iter().map(|game| (game, false)).collect()
}

impl Scan {
    fn rescan(&mut self, model: &Model) {
        self.directory = model.scan_directory.clone();
        self.recursive = model.recursive_scan;
        self.scanning = true;
        let wanted = (self.directory.clone(), self.recursive);
        model.scan_candidates(wanted.0.clone(), wanted.1, move |app, found| {
            let Some((_, state)) = app.launcher_ui() else { return };
            // Unless it was closed, or another folder was picked in the meantime.
            if let Some(Modal::Scan(scan)) = state.modal_mut() {
                if (&scan.directory, scan.recursive) == (&wanted.0, wanted.1) {
                    scan.found = unticked(found);
                    scan.scanning = false;
                }
            }
        });
    }

    fn show(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model) -> Outcome {
        dialog_title(ui, "Possible Games Found");
        paragraph(ui, "These look like games but weren't found through a launcher — check the ones that actually are games before adding.", 12.0);
        scan_directory_row(kit, ui, model, |_, _| {});
        ui.add_space(12.0);
        kit.toggle(ui, "Scan whole drive (finds games installed a few folders deep — slower)", 14.0, &mut model.recursive_scan);
        ui.add_space(14.0);
        // Covers the list, the toggle and the Browse button alike.
        if (&self.directory, self.recursive) != (&model.scan_directory, model.recursive_scan) {
            self.rescan(model);
        }
        ui.horizontal(|ui| {
            for (text, tick) in [("Select All", true), ("Unselect All", false)] {
                if kit.button(ui, text, ButtonStyle::Secondary) {
                    self.found.iter_mut().for_each(|(_, ticked)| *ticked = tick);
                }
            }
        });
        ui.add_space(10.0);

        let height = (ui.ctx().content_rect().height() - 380.0).clamp(140.0, 340.0);
        let list = egui::Frame::new().fill(theme::SURFACE).stroke(Stroke::new(1.0_f32, theme::BORDER)).inner_margin(6);
        list.show(ui, |ui| {
            ui.set_min_height(height);
            let message = match (self.scanning, self.found.is_empty()) {
                (true, _) => Some("Scanning…"),
                (false, true) => Some("Nothing new found here."),
                _ => None,
            };
            if let Some(message) = message {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, message, fonts::regular(15.0), theme::TEXT_MUTED);
                return;
            }
            egui::ScrollArea::vertical().max_height(height).auto_shrink([false, false]).show(ui, |ui| {
                for (i, (game, ticked)) in self.found.iter_mut().enumerate() {
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 6.0, 54.0), Sense::hover());
                    let (response, clicked) = kit.interact(ui, ui.id().with(i), rect.shrink(4.0), 6.0);
                    if clicked {
                        *ticked = !*ticked;
                    }
                    if response.hovered() {
                        ui.painter().rect_filled(rect.shrink(2.0), 6.0, theme::HOVER);
                    }
                    let box_rect = Rect::from_center_size(rect.left_center() + vec2(22.0, 0.0), Vec2::splat(18.0));
                    checkbox(ui, box_rect, *ticked, kit.theme.accent);
                    let left = box_rect.right() + 12.0;
                    let width = rect.right() - 8.0 - left;
                    text_elided(ui.painter(), pos2(left, rect.center().y), Align2::LEFT_BOTTOM, &game.title, fonts::semibold(15.0), theme::TEXT, width);
                    text_elided(ui.painter(), pos2(left, rect.center().y + 1.0), Align2::LEFT_TOP, &game.executable_path, fonts::regular(13.0), theme::TEXT_MUTED, width);
                }
            });
        });
        ui.add_space(16.0);
        match buttons(ui, kit, [("Cancel", ButtonStyle::Secondary), ("Add Selected", ButtonStyle::Primary)]) {
            Some(0) => Outcome::Close,
            Some(_) => {
                let picked = std::mem::take(&mut self.found).into_iter().filter(|(_, ticked)| *ticked).map(|(game, _)| game);
                model.import_picked(picked.collect());
                Outcome::Close
            }
            None => Outcome::Keep,
        }
    }
}

fn checkbox(ui: &Ui, rect: Rect, ticked: bool, accent: Color32) {
    let painter = ui.painter();
    if !ticked {
        painter.rect(rect, 4.0, theme::RAISED, Stroke::new(1.5_f32, theme::BORDER), StrokeKind::Inside);
        return;
    }
    painter.add(gradient_polygon(&[rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()], |_| accent));
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * rect.width();
    painter.line(vec![at(0.25, 0.52), at(0.43, 0.7), at(0.77, 0.32)], Stroke::new(2.0_f32, theme::ON_ACCENT));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_covers_the_window_and_stays_inside_the_picture() {
        let mut view = CropView::new(vec2(1920.0, 1080.0));
        assert_eq!(view.pixels(), (600, 0, 720, 1080));
        view.pan(vec2(10_000.0, 50.0));
        assert_eq!(view.pixels(), (0, 0, 720, 1080));
        view.pan(vec2(-10_000.0, 0.0));
        assert_eq!(view.pixels(), (1200, 0, 720, 1080));
        view.set_zoom(100.0);
        assert_eq!((view.pixels().2, view.pixels().3), (240, 360));
        view.set_zoom(0.0);
        assert_eq!(view.pixels().3, 1080);
        assert_eq!(CropView::new(vec2(1.0, 1.0)).pixels(), (0, 0, 1, 1));
    }

    #[test]
    fn colours_survive_the_picker() {
        for hex in ["#51E7ED", "#000000", "#FFFFFF", "#C81E4A"] {
            let Modal::Color { color, hex: text, rgb, .. } = Modal::color_picker(ColorSlot::Start, hex) else { panic!() };
            assert_eq!(to_hex(color.into()), hex);
            assert_eq!(text, hex);
            assert!(rgb.iter().all(|c| c.parse::<u8>().is_ok()));
        }
    }
}
