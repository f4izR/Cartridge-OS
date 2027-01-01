//! The Discord panel: servers, their voice channels, and the call the user is in.

use super::covers::Covers;
use super::fonts;
use super::modals::{Modal, Outcome};
use super::music::{label, square_picture};
use super::widgets::{appear, glyph_button, text_elided, ButtonStyle, Kit};
use crate::model::Model;
use crate::services::discord_voice::{Call, Channel, Member, Status};
use crate::services::theme;
use egui::{pos2, vec2, Align2, Color32, CursorIcon, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::time::{Duration, Instant};

pub const BLURPLE: Color32 = Color32::from_rgb(0x58, 0x65, 0xF2);
/// Who is in the listed channels is looked up again this often.
const REFRESH: Duration = Duration::from_secs(5);
const MAX_SHOWN: usize = 8;
/// The height of the card on Home.
pub const CARD: f32 = 124.0;
const CARD_FACES: usize = 5;

pub struct VoicePanel {
    covers: Covers,
    refreshed: Instant,
    /// When the list last changed between servers and channels.
    turned: Instant,
}

impl VoicePanel {
    pub fn open(model: &mut Model) -> Modal {
        model.voice.switch_to = None;
        model.voice.error = None;
        model.discord.open();
        Modal::Voice(Box::new(Self { covers: Covers::default(), refreshed: Instant::now(), turned: Instant::now() }))
    }

    pub fn show(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model) -> Outcome {
        let mut outcome = Outcome::Keep;
        let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        let mark = pos2(header.left() + 12.0, header.center().y);
        ui.painter().circle_filled(mark, 12.0, BLURPLE);
        ui.painter().text(mark, Align2::CENTER_CENTER, "\u{E95B}", fonts::icon(13.0), theme::TEXT);
        ui.painter().text(mark + vec2(23.0, 0.0), Align2::LEFT_CENTER, "Discord", fonts::semibold(18.0), theme::TEXT);
        let close = Rect::from_center_size(header.right_center() - vec2(12.0, 0.0), Vec2::splat(32.0));
        if glyph_button(ui, "close", close, "\u{E711}", 13.0, theme::TEXT_SOFT, Some(theme::HOVER)).on_hover_text("Close").clicked() {
            outcome = Outcome::Close;
        }
        ui.add_space(16.0);
        if let Some(error) = &model.voice.error {
            label(ui, error, 14.0, theme::ERROR);
            ui.add_space(10.0);
        }
        match model.voice.status {
            Status::Connecting => label(ui, "Connecting to Discord…", 14.5, theme::TEXT_SECONDARY),
            Status::Starting => label(ui, "Starting Discord…", 14.5, theme::TEXT_SECONDARY),
            Status::NotRunning => {
                label(ui, "Discord isn't running.", 14.5, theme::TEXT_SECONDARY);
                ui.add_space(12.0);
                if kit.button(ui, "Start Discord", ButtonStyle::Primary) {
                    model.discord.start_discord();
                }
            }
            Status::NeedsPermission => {
                label(ui, "Join voice channels from here", 16.0, theme::TEXT);
                ui.add_space(4.0);
                label(ui, "Discord will ask you once whether Cartridge OS may do that. The call itself stays in your Discord app.", 14.0, theme::TEXT_SECONDARY);
                ui.add_space(14.0);
                if kit.button(ui, "Connect Discord", ButtonStyle::Primary) {
                    model.discord.ask_permission();
                }
            }
            Status::Asking => {
                label(ui, "Click Authorize in the Discord window.", 14.5, theme::TEXT);
                ui.add_space(12.0);
                if kit.button(ui, "Cancel", ButtonStyle::Secondary) {
                    model.discord.cancel();
                }
            }
            Status::Ready => self.ready(ui, kit, model),
        }
        outcome
    }

    fn ready(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model) {
        if let Some(call) = model.voice.current.clone() {
            self.call(ui, kit, model, &call);
            ui.add_space(16.0);
        }
        if let Some(channel) = model.voice.switch_to.clone() {
            label(ui, &format!("Leave the call you're in and join {}?", channel.name), 14.5, theme::TEXT);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if kit.button(ui, "Switch", ButtonStyle::Primary) {
                    model.discord.join(&channel, true);
                }
                if kit.button(ui, "Stay", ButtonStyle::Secondary) {
                    model.voice.switch_to = None;
                }
            });
            ui.add_space(16.0);
        }

        // A fixed height, so the panel doesn't jump about while things load.
        let taken = if model.voice.current.is_some() { 500.0 } else { 260.0 };
        let height = (ui.ctx().content_rect().height() - taken).clamp(180.0, 480.0);
        let scroll = egui::ScrollArea::vertical().max_height(height).auto_shrink([false, false]);
        match model.voice.open.clone() {
            None => {
                label(ui, "Servers", 15.0, theme::TEXT);
                ui.add_space(8.0);
                scroll.id_salt("servers").show(ui, |ui| {
                    appear(ui, self.turned, 0.22);
                    self.servers(ui, kit, model);
                });
            }
            Some((id, channels)) => {
                let name = model.voice.servers.iter().find(|s| s.id == id).map_or("Server", |s| &s.name);
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
                let (response, back) = kit.interact(ui, ui.id().with("back"), row, 10.0);
                if response.hovered() {
                    ui.painter().rect_filled(row, 10.0, theme::HOVER);
                }
                ui.painter().text(row.left_center() + vec2(16.0, 0.0), Align2::CENTER_CENTER, "\u{E72B}", fonts::icon(13.0), theme::TEXT_SOFT);
                text_elided(ui.painter(), row.left_center() + vec2(34.0, 0.0), Align2::LEFT_CENTER, name, fonts::semibold(15.0), theme::TEXT, row.width() - 44.0);
                response.on_hover_text("All servers");
                ui.add_space(8.0);
                scroll.id_salt(&id).show(ui, |ui| {
                    appear(ui, self.turned, 0.22);
                    self.channels(ui, kit, model, channels.as_deref());
                });
                if back {
                    self.turned = Instant::now();
                    model.voice.open = None;
                } else if self.refreshed.elapsed() >= REFRESH {
                    self.refreshed = Instant::now();
                    model.discord.show_server(&id);
                }
                ui.ctx().request_repaint_after(REFRESH);
            }
        }
        ui.add_space(12.0);
        if kit.button(ui, "Disconnect", ButtonStyle::Secondary) {
            model.discord.sign_out();
        }
    }

    fn servers(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model) {
        let mut open = None;
        for server in &model.voice.servers {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 12.0, 54.0), Sense::hover());
            let (response, clicked) = kit.interact(ui, ui.id().with(&server.id), rect.shrink(4.0), 10.0);
            if response.hovered() {
                ui.painter().rect_filled(rect.shrink(2.0), 10.0, theme::HOVER);
            }
            let icon = server.icon.as_ref().and_then(|url| self.covers.get(ui.ctx(), model, url));
            round_picture(ui.painter(), icon, &server.name, rect.left_center() + vec2(30.0, 0.0), 19.0);
            text_elided(ui.painter(), rect.left_center() + vec2(62.0, 0.0), Align2::LEFT_CENTER, &server.name, fonts::semibold(15.0), theme::TEXT, rect.width() - 76.0);
            if clicked {
                open = Some(server.id.clone());
            }
        }
        if model.voice.servers.is_empty() {
            label(ui, "You aren't in any servers.", 14.5, theme::TEXT_SECONDARY);
        }
        if let Some(id) = open {
            self.refreshed = Instant::now();
            self.turned = Instant::now();
            model.discord.show_server(&id);
            model.voice.open = Some((id, None));
        }
    }

    fn channels(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model, channels: Option<&[Channel]>) {
        let Some(channels) = channels else { return label(ui, "Loading…", 14.5, theme::TEXT_SECONDARY) };
        if channels.is_empty() {
            label(ui, "No voice channels here.", 14.5, theme::TEXT_SECONDARY);
        }
        for channel in channels {
            let here = model.voice.current.as_ref().is_some_and(|c| c.channel.id == channel.id);
            let people = channel.members.len();
            let height = if people > 0 { 76.0 } else { 46.0 };
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 12.0, height), Sense::hover());
            let (response, clicked) = kit.interact(ui, ui.id().with(&channel.id), rect.shrink(4.0), 10.0);
            if response.hovered() {
                ui.painter().rect_filled(rect.shrink(2.0), 10.0, theme::HOVER);
            }
            let color = if here { theme::SUCCESS } else { theme::TEXT };
            let line = pos2(rect.left() + 22.0, rect.top() + 23.0);
            ui.painter().text(line, Align2::CENTER_CENTER, "\u{E767}", fonts::icon(15.0), if here { color } else { theme::TEXT_SOFT });
            text_elided(ui.painter(), line + vec2(20.0, 0.0), Align2::LEFT_CENTER, &channel.name, fonts::semibold(15.0), color, rect.width() - 56.0);
            for (i, member) in channel.members.iter().take(MAX_SHOWN).enumerate() {
                let centre = pos2(rect.left() + 54.0 + i as f32 * 30.0, rect.top() + 53.0);
                let avatar = member.avatar.as_ref().and_then(|url| self.covers.get(ui.ctx(), model, url));
                round_picture(ui.painter(), avatar, &member.name, centre, 13.0);
            }
            if people > MAX_SHOWN {
                let at = pos2(rect.left() + 44.0 + MAX_SHOWN as f32 * 30.0, rect.top() + 53.0);
                ui.painter().text(at, Align2::LEFT_CENTER, format!("+{}", people - MAX_SHOWN), fonts::regular(13.0), theme::TEXT_SECONDARY);
            }
            if people > 0 {
                let names: Vec<&str> = channel.members.iter().map(|m| m.name.as_str()).collect();
                response.on_hover_text(names.join(", "));
            }
            if clicked && !here {
                model.discord.join(channel, false);
            }
        }
    }

    fn call(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model, call: &Call) {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
        text_elided(ui.painter(), row.left_top() + vec2(0.0, 11.0), Align2::LEFT_CENTER, &call.channel.name, fonts::semibold(17.0), theme::SUCCESS, row.width());
        text_elided(ui.painter(), row.left_top() + vec2(0.0, 32.0), Align2::LEFT_CENTER, &call.server, fonts::regular(13.5), theme::TEXT_SECONDARY, row.width());
        ui.add_space(8.0);
        egui::ScrollArea::vertical().id_salt("call").max_height(126.0).show(ui, |ui| {
            for member in &call.channel.members {
                self.member(ui, model, member);
            }
        });
        ui.add_space(12.0);
        let (muted, deafened) = (model.voice.muted || model.voice.deafened, model.voice.deafened);
        ui.horizontal(|ui| {
            let style = |on: bool| if on { ButtonStyle::Solid(theme::ERROR) } else { ButtonStyle::Secondary };
            if kit.button(ui, if muted { "Unmute" } else { "Mute" }, style(muted)) {
                toggle_mute(model);
            }
            if kit.button(ui, if deafened { "Undeafen" } else { "Deafen" }, style(deafened)) {
                model.discord.deafen(!deafened);
            }
            if kit.button(ui, "Leave", ButtonStyle::Secondary) {
                model.discord.leave();
            }
        });
    }

    fn member(&self, ui: &mut Ui, model: &Model, member: &Member) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 12.0, 38.0), Sense::hover());
        let painter = ui.painter();
        let centre = rect.left_center() + vec2(18.0, 0.0);
        let avatar = member.avatar.as_ref().and_then(|url| self.covers.get(ui.ctx(), model, url));
        round_picture(painter, avatar, &member.name, centre, 14.0);
        speaking_ring(painter, member, centre, 14.0);
        let color = if member.speaking { theme::TEXT } else { theme::TEXT_SECONDARY };
        text_elided(painter, centre + vec2(26.0, 0.0), Align2::LEFT_CENTER, &member.name, fonts::regular(14.5), color, rect.width() - 100.0);
        let mut right = rect.right_center() - vec2(10.0, 0.0);
        for (shown, glyph) in [(member.deafened, "\u{E74F}"), (member.muted, "\u{F781}")] {
            if shown {
                painter.text(right, Align2::CENTER_CENTER, glyph, fonts::icon(14.0), theme::ERROR);
                right.x -= 24.0;
            }
        }
    }
}

fn toggle_mute(model: &mut Model) {
    // Discord also stops deafening when you unmute.
    if model.voice.deafened {
        model.discord.deafen(false);
    }
    model.discord.mute(!(model.voice.muted || model.voice.deafened));
}

/// Green around whoever is talking.
fn speaking_ring(painter: &Painter, member: &Member, centre: Pos2, radius: f32) {
    let t = painter.ctx().animate_bool_with_time(Id::new(("speaking", &member.id)), member.speaking, 0.12);
    if t > 0.0 {
        painter.circle_stroke(centre, radius + 2.5 * t, Stroke::new(2.0_f32, theme::SUCCESS.gamma_multiply(t)));
    }
}

/// The call the user is in, on Home. True when it was clicked, which opens the panel.
pub fn call_card(ui: &Ui, painter: &Painter, rect: Rect, k: f32, model: &mut Model, covers: &Covers, call: &Call, active: bool) -> bool {
    let sense = if active { Sense::click() } else { Sense::hover() };
    // The buttons come after this one, so they win where they overlap.
    let card = ui.interact(rect, ui.id().with("call card"), sense).on_hover_cursor(CursorIcon::PointingHand);
    painter.rect(rect, 18.0 * k, theme::GLASS, Stroke::new(1.0_f32, theme::HAIRLINE), StrokeKind::Inside);
    if card.hovered() && active {
        painter.rect_filled(rect, 18.0 * k, theme::HAIRLINE);
    }
    let inset = 16.0 * k;
    let mark = rect.min + vec2(inset + 16.0 * k, 34.0 * k);
    painter.circle_filled(mark, 16.0 * k, BLURPLE);
    painter.text(mark, Align2::CENTER_CENTER, "\u{E95B}", fonts::icon(16.0 * k), theme::TEXT);
    let left = mark.x + 28.0 * k;
    let width = rect.right() - inset - left;
    text_elided(painter, pos2(left, rect.top() + 25.0 * k), Align2::LEFT_CENTER, &call.channel.name, fonts::semibold(17.0 * k), theme::SUCCESS, width);
    text_elided(painter, pos2(left, rect.top() + 46.0 * k), Align2::LEFT_CENTER, &call.server, fonts::regular(14.0 * k), theme::TEXT_SOFT, width);

    let y = rect.bottom() - inset - 18.0 * k;
    let members = &call.channel.members;
    // The last place counts the rest, unless there is no rest.
    let faces = if members.len() > CARD_FACES { CARD_FACES - 1 } else { members.len() };
    for (i, member) in members.iter().take(faces).enumerate() {
        let centre = pos2(rect.left() + inset + (16.0 + 39.0 * i as f32) * k, y);
        let avatar = member.avatar.as_ref().and_then(|url| covers.get(ui.ctx(), model, url));
        round_picture(painter, avatar, &member.name, centre, 15.0 * k);
        speaking_ring(painter, member, centre, 15.0 * k);
        if member.muted || member.deafened {
            let badge = centre + vec2(11.0, 11.0) * k;
            painter.circle_filled(badge, 7.5 * k, theme::BACKGROUND);
            painter.text(badge, Align2::CENTER_CENTER, if member.deafened { "\u{E74F}" } else { "\u{F781}" }, fonts::icon(9.0 * k), theme::ERROR);
        }
    }
    if members.len() > faces {
        let centre = pos2(rect.left() + inset + (16.0 + 39.0 * faces as f32) * k, y);
        painter.circle_filled(centre, 15.0 * k, theme::PILL);
        painter.text(centre, Align2::CENTER_CENTER, format!("+{}", members.len() - faces), fonts::semibold(12.0 * k), theme::TEXT);
    }

    let (muted, deafened) = (model.voice.muted || model.voice.deafened, model.voice.deafened);
    let mut pressed = None;
    for (i, (glyph, on, hint)) in [
        (if muted { "\u{F781}" } else { "\u{E720}" }, muted, if muted { "Unmute" } else { "Mute" }),
        ("\u{E7F6}", deafened, if deafened { "Undeafen" } else { "Deafen" }),
        ("\u{E778}", false, "Leave the call"),
    ]
    .into_iter()
    .enumerate()
    {
        let centre = pos2(rect.right() - inset - (18.0 + 44.0 * (2 - i) as f32) * k, y);
        let button = ui.interact(Rect::from_center_size(centre, Vec2::splat(36.0 * k)), ui.id().with(("call", i)), sense).on_hover_cursor(CursorIcon::PointingHand);
        let lit = ui.ctx().animate_bool_with_time(button.id.with("on"), on, 0.14);
        let pressing = ui.ctx().animate_bool_with_time(button.id.with("pressed"), button.is_pointer_button_down_on(), 0.08);
        let radius = 18.0 * k * (1.0 - 0.1 * pressing);
        painter.circle_filled(centre, radius, if button.hovered() { Color32::from_white_alpha(0x4A) } else { theme::PILL });
        painter.circle_filled(centre, radius, theme::ERROR.gamma_multiply(lit));
        painter.text(centre, Align2::CENTER_CENTER, glyph, fonts::icon(15.0 * k), if i == 2 { theme::ERROR } else { theme::TEXT });
        if button.on_hover_text(hint).clicked() {
            pressed = Some(i);
        }
    }
    match pressed {
        Some(0) => toggle_mute(model),
        Some(1) => model.discord.deafen(!deafened),
        Some(_) => model.discord.leave(),
        None => return card.on_hover_text(format!("Open Discord ({})", model.label(crate::input::Action::Voice))).clicked(),
    }
    false
}

/// An avatar or server icon, or its first letter while there is none.
fn round_picture(painter: &Painter, texture: Option<egui::TextureId>, name: &str, centre: Pos2, radius: f32) {
    match texture {
        Some(texture) => square_picture(painter, texture, Rect::from_center_size(centre, Vec2::splat(2.0 * radius)), radius),
        None => {
            painter.circle_filled(centre, radius, theme::BORDER);
            let letter = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            painter.text(centre, Align2::CENTER_CENTER, letter, fonts::semibold(radius * 0.95), theme::TEXT);
        }
    }
}
