use egui::{
    Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Image, Pos2,
    Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub panel_alt: Color32,
    pub toolbar: Color32,
    pub border: Color32,
    pub separator: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_fill: Color32,
    pub danger: Color32,
    pub danger_fill: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub input: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub meter_off: Color32,
    pub waveform_idle: Color32,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            bg: Color32::from_rgb(28, 28, 30),
            panel: Color32::from_rgb(36, 36, 38),
            panel_alt: Color32::from_rgb(44, 44, 46),
            toolbar: Color32::from_rgb(34, 34, 36),
            border: Color32::from_rgb(58, 58, 60),
            separator: Color32::from_rgb(56, 56, 58),
            text: Color32::from_rgb(245, 245, 247),
            muted: Color32::from_rgb(161, 161, 166),
            accent: Color32::from_rgb(10, 132, 255),
            accent_soft: Color32::from_rgb(20, 52, 92),
            accent_fill: Color32::from_rgb(11, 99, 206),
            danger: Color32::from_rgb(255, 105, 97),
            danger_fill: Color32::from_rgb(179, 38, 30),
            success: Color32::from_rgb(48, 209, 88),
            warning: Color32::from_rgb(255, 214, 10),
            input: Color32::from_rgb(22, 22, 24),
            control: Color32::from_rgb(44, 44, 46),
            control_hover: Color32::from_rgb(58, 58, 60),
            meter_off: Color32::from_rgb(58, 58, 60),
            waveform_idle: Color32::from_rgb(72, 72, 74),
        }
    }

    pub fn light() -> Self {
        Self {
            bg: Color32::from_rgb(236, 236, 238),
            panel: Color32::from_rgb(255, 255, 255),
            panel_alt: Color32::from_rgb(242, 242, 244),
            toolbar: Color32::from_rgb(242, 242, 244),
            border: Color32::from_rgb(209, 209, 214),
            separator: Color32::from_rgb(209, 209, 214),
            text: Color32::from_rgb(28, 28, 30),
            muted: Color32::from_rgb(99, 99, 102),
            accent: Color32::from_rgb(0, 102, 204),
            accent_soft: Color32::from_rgb(227, 240, 255),
            accent_fill: Color32::from_rgb(0, 102, 204),
            danger: Color32::from_rgb(198, 40, 40),
            danger_fill: Color32::from_rgb(198, 40, 40),
            success: Color32::from_rgb(31, 122, 53),
            warning: Color32::from_rgb(138, 90, 0),
            input: Color32::from_rgb(255, 255, 255),
            control: Color32::from_rgb(255, 255, 255),
            control_hover: Color32::from_rgb(242, 242, 244),
            meter_off: Color32::from_rgb(209, 209, 214),
            waveform_idle: Color32::from_rgb(199, 199, 204),
        }
    }

    pub fn for_theme(theme: egui::Theme) -> Self {
        match theme {
            egui::Theme::Dark => Self::dark(),
            egui::Theme::Light => Self::light(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppIcon {
    Radio,
    Stations,
    Servers,
    Encoders,
    Player,
    Scheduler,
    Effects,
    Mixer,
    Settings,
    Play,
    Pause,
    Stop,
    Record,
    Folder,
    Help,
    Log,
    Scissors,
    Live,
    Refresh,
    Mute,
    Volume,
}

impl AppIcon {
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Self::Radio => include_bytes!("../assets/icons/radio.svg"),
            Self::Stations => include_bytes!("../assets/icons/stations.svg"),
            Self::Servers => include_bytes!("../assets/icons/servers.svg"),
            Self::Encoders => include_bytes!("../assets/icons/encoders.svg"),
            Self::Player => include_bytes!("../assets/icons/player.svg"),
            Self::Scheduler => include_bytes!("../assets/icons/scheduler.svg"),
            Self::Effects => include_bytes!("../assets/icons/effects.svg"),
            Self::Mixer => include_bytes!("../assets/icons/mixer.svg"),
            Self::Settings => include_bytes!("../assets/icons/settings.svg"),
            Self::Play => include_bytes!("../assets/icons/play.svg"),
            Self::Pause => include_bytes!("../assets/icons/pause.svg"),
            Self::Stop => include_bytes!("../assets/icons/stop.svg"),
            Self::Record => include_bytes!("../assets/icons/record.svg"),
            Self::Folder => include_bytes!("../assets/icons/folder.svg"),
            Self::Help => include_bytes!("../assets/icons/help.svg"),
            Self::Log => include_bytes!("../assets/icons/log.svg"),
            Self::Scissors => include_bytes!("../assets/icons/scissors.svg"),
            Self::Live => include_bytes!("../assets/icons/live.svg"),
            Self::Refresh => include_bytes!("../assets/icons/refresh.svg"),
            Self::Mute => include_bytes!("../assets/icons/mute.svg"),
            Self::Volume => include_bytes!("../assets/icons/volume.svg"),
        }
    }

    pub fn uri(self) -> &'static str {
        match self {
            Self::Radio => "bytes://icons/radio.svg",
            Self::Stations => "bytes://icons/stations.svg",
            Self::Servers => "bytes://icons/servers.svg",
            Self::Encoders => "bytes://icons/encoders.svg",
            Self::Player => "bytes://icons/player.svg",
            Self::Scheduler => "bytes://icons/scheduler.svg",
            Self::Effects => "bytes://icons/effects.svg",
            Self::Mixer => "bytes://icons/mixer.svg",
            Self::Settings => "bytes://icons/settings.svg",
            Self::Play => "bytes://icons/play.svg",
            Self::Pause => "bytes://icons/pause.svg",
            Self::Stop => "bytes://icons/stop.svg",
            Self::Record => "bytes://icons/record.svg",
            Self::Folder => "bytes://icons/folder.svg",
            Self::Help => "bytes://icons/help.svg",
            Self::Log => "bytes://icons/log.svg",
            Self::Scissors => "bytes://icons/scissors.svg",
            Self::Live => "bytes://icons/live.svg",
            Self::Refresh => "bytes://icons/refresh.svg",
            Self::Mute => "bytes://icons/mute.svg",
            Self::Volume => "bytes://icons/volume.svg",
        }
    }
}

pub fn icon_image(icon: AppIcon, size: f32, color: Color32) -> Image<'static> {
    Image::from_bytes(icon.uri(), icon.bytes())
        .fit_to_exact_size(Vec2::splat(size))
        .tint(color)
}

pub fn icon(ui: &mut Ui, icon: AppIcon, size: f32, color: Color32) -> Response {
    ui.add(icon_image(icon, size, color))
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    if let Ok(bytes) = std::fs::read("/System/Library/Fonts/SFNS.ttf") {
        fonts
            .font_data
            .insert("SF Pro".into(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "SF Pro".into());
    }
    if let Ok(bytes) = std::fs::read("/System/Library/Fonts/SFNSMono.ttf") {
        fonts
            .font_data
            .insert("SF Mono".into(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "SF Mono".into());
    }
    ctx.set_fonts(fonts);
}

pub fn sidebar_item(
    ui: &mut Ui,
    icon_kind: AppIcon,
    label: &str,
    selected: bool,
    palette: Palette,
) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::click());
    let fill = if selected {
        palette.accent_soft
    } else if response.hovered() {
        palette.panel_alt
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.5_f32, palette.accent),
            StrokeKind::Inside,
        );
    }
    let icon_color = if selected {
        palette.accent
    } else {
        palette.muted
    };
    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 19.0, rect.center().y),
        Vec2::splat(18.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(icon_rect), |ui| {
        ui.add(icon_image(icon_kind, 18.0, icon_color));
    });
    ui.painter().text(
        Pos2::new(rect.left() + 36.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        palette.text,
    );
    response
}

pub fn list_row(ui: &mut Ui, label: &str, selected: bool, palette: Palette) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click());
    let fill = if selected {
        palette.accent_soft
    } else if response.hovered() {
        palette.panel_alt
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.5_f32, palette.accent),
            StrokeKind::Inside,
        );
    }
    ui.painter().text(
        Pos2::new(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        palette.text,
    );
    response
}

pub fn tab_button(ui: &mut Ui, label: &str, selected: bool, palette: Palette) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(54.0, 20.0), Sense::click());
    let fill = if selected {
        palette.accent_soft
    } else if response.hovered() {
        palette.panel_alt
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.0),
        if selected {
            palette.text
        } else {
            palette.muted
        },
    );
    response
}

pub fn icon_button(
    ui: &mut Ui,
    icon_kind: AppIcon,
    tooltip: &str,
    selected: bool,
    palette: Palette,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let fill = if selected {
        palette.accent_soft
    } else if response.hovered() {
        palette.panel_alt
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.5_f32, palette.accent),
            StrokeKind::Inside,
        );
    }
    let color = if selected {
        palette.accent
    } else if response.hovered() {
        palette.text
    } else {
        palette.muted
    };
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(18.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(icon_rect), |ui| {
        ui.add(icon_image(icon_kind, 18.0, color));
    });
    response.on_hover_text(tooltip)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Destructive,
    Quiet,
}

pub fn button_with_icon(
    ui: &mut Ui,
    icon_kind: Option<AppIcon>,
    label: &str,
    kind: ButtonKind,
    palette: Palette,
) -> Response {
    let mut button = match kind {
        ButtonKind::Primary => {
            let text = egui::RichText::new(label).size(13.0).color(Color32::WHITE);
            if let Some(icon_kind) = icon_kind {
                egui::Button::image_and_text(icon_image(icon_kind, 15.0, Color32::WHITE), text)
                    .fill(palette.accent_fill)
                    .image_tint_follows_text_color(true)
            } else {
                egui::Button::new(text).fill(palette.accent_fill)
            }
        }
        ButtonKind::Destructive => {
            let text = egui::RichText::new(label).size(13.0).color(Color32::WHITE);
            if let Some(icon_kind) = icon_kind {
                egui::Button::image_and_text(icon_image(icon_kind, 15.0, Color32::WHITE), text)
                    .fill(palette.danger_fill)
                    .image_tint_follows_text_color(true)
            } else {
                egui::Button::new(text).fill(palette.danger_fill)
            }
        }
        ButtonKind::Secondary => {
            let text = egui::RichText::new(label).size(13.0).color(palette.text);
            if let Some(icon_kind) = icon_kind {
                egui::Button::image_and_text(icon_image(icon_kind, 15.0, palette.text), text)
                    .image_tint_follows_text_color(true)
            } else {
                egui::Button::new(text)
            }
        }
        ButtonKind::Quiet => {
            let text = egui::RichText::new(label).size(13.0).color(palette.text);
            if let Some(icon_kind) = icon_kind {
                egui::Button::image_and_text(icon_image(icon_kind, 15.0, palette.text), text)
                    .image_tint_follows_text_color(true)
                    .frame(false)
            } else {
                egui::Button::new(text).frame(false)
            }
        }
    };
    button = button.min_size(Vec2::new(0.0, 26.0));
    ui.add(button)
}

pub fn vu_meter(ui: &mut Ui, peak_db: f32, rms_db: f32, width: f32, palette: Palette, solid: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(5), palette.input);
    let inner = rect.shrink2(Vec2::new(5.0, 4.0));
    let bar_height = 5.0;
    let gap = 4.0;
    for (index, level) in [peak_db, rms_db].into_iter().enumerate() {
        let y = inner.top() + index as f32 * (bar_height + gap);
        let track = Rect::from_min_size(
            Pos2::new(inner.left(), y),
            Vec2::new(inner.width(), bar_height),
        );
        painter.rect_filled(track, CornerRadius::same(3), palette.meter_off);
        let normalized = ((level + 60.0) / 60.0).clamp(0.0, 1.0);
        if normalized <= 0.0 {
            continue;
        }
        if solid {
            let color = if level > -1.0 {
                palette.danger
            } else if level > -9.0 {
                palette.warning
            } else {
                palette.success
            };
            let fill =
                Rect::from_min_size(track.min, Vec2::new(track.width() * normalized, bar_height));
            painter.rect_filled(fill, CornerRadius::same(3), color);
        } else {
            let segments = 24;
            let segment_width = inner.width() / segments as f32;
            for segment in 0..segments {
                let start = segment as f32 / segments as f32;
                if start > normalized {
                    break;
                }
                let db = -60.0 + start * 60.0;
                let color = if db > -3.0 {
                    palette.danger
                } else if db > -12.0 {
                    palette.warning
                } else {
                    palette.success
                };
                let segment_rect = Rect::from_min_size(
                    Pos2::new(track.left() + segment as f32 * segment_width, y),
                    Vec2::new((segment_width - 1.0).max(1.0), bar_height),
                );
                painter.rect_filled(segment_rect, CornerRadius::same(2), color);
            }
        }
    }
}

fn channel_luminance(channel: u8) -> f32 {
    let value = channel as f32 / 255.0;
    if value <= 0.03928 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

pub fn color_luminance(color: Color32) -> f32 {
    0.2126 * channel_luminance(color.r())
        + 0.7152 * channel_luminance(color.g())
        + 0.0722 * channel_luminance(color.b())
}

pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let la = color_luminance(a);
    let lb = color_luminance(b);
    let (light, dark) = if la > lb { (la, lb) } else { (lb, la) };
    (light + 0.05) / (dark + 0.05)
}

pub fn readable_color(color: Color32, background: Color32, min_ratio: f32) -> Color32 {
    let mut candidate = color;
    let target = if color_luminance(background) > 0.5 {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    for _ in 0..80 {
        if contrast_ratio(candidate, background) >= min_ratio {
            return candidate;
        }
        let mix = |a: u8, b: u8| ((a as f32 * 0.92) + (b as f32 * 0.08)).round() as u8;
        candidate = Color32::from_rgb(
            mix(candidate.r(), target.r()),
            mix(candidate.g(), target.g()),
            mix(candidate.b(), target.b()),
        );
    }
    target
}

pub fn parse_hex_color(value: &str) -> Option<Color32> {
    let value = value.trim().trim_start_matches('#');
    if value.len() == 6 {
        let r = u8::from_str_radix(&value[0..2], 16).ok()?;
        let g = u8::from_str_radix(&value[2..4], 16).ok()?;
        let b = u8::from_str_radix(&value[4..6], 16).ok()?;
        Some(Color32::from_rgb(r, g, b))
    } else {
        None
    }
}

pub fn waveform(ui: &mut Ui, width: f32, height: f32, seed: u64, progress: f32, palette: Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), palette.input);
    let bars = (width / 4.0).max(20.0) as usize;
    let mut state = seed.max(1);
    for index in 0..bars {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let random = ((state >> 33) % 1000) as f32 / 1000.0;
        let envelope = 0.25
            + 0.75
                * (index as f32 / bars as f32 * std::f32::consts::PI)
                    .sin()
                    .abs();
        let bar_height = (8.0 + random * (height - 18.0)) * envelope;
        let x = rect.left() + 4.0 + index as f32 * (width - 8.0) / bars as f32;
        let color = if index as f32 / bars as f32 <= progress {
            palette.accent
        } else {
            palette.waveform_idle
        };
        painter.line_segment(
            [
                Pos2::new(x, rect.center().y - bar_height / 2.0),
                Pos2::new(x, rect.center().y + bar_height / 2.0),
            ],
            Stroke::new(2.0_f32, color),
        );
    }
}

pub fn format_time(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes:02}:{secs:02}")
    }
}

pub fn section_heading(ui: &mut Ui, text: &str, palette: Palette) {
    ui.label(
        egui::RichText::new(text)
            .size(13.0)
            .strong()
            .color(palette.text),
    );
}

pub fn status_dot(ui: &mut Ui, connected: bool, palette: Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    ui.painter().circle_filled(
        rect.center(),
        4.0,
        if connected {
            palette.success
        } else {
            palette.muted
        },
    );
}

pub fn vertical_fader(ui: &mut Ui, value: &mut f32, min: f32, max: f32, height: f32) -> Response {
    ui.add_sized(
        Vec2::new(30.0, height),
        egui::Slider::new(value, min..=max)
            .vertical()
            .show_value(false),
    )
}
