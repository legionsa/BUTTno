use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Margin, Painter, Pos2, Rect, Response, Sense,
    Stroke, Ui, Vec2,
};

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub panel_alt: Color32,
    pub toolbar: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub input: Color32,
    pub meter_off: Color32,
    pub waveform_idle: Color32,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            bg: Color32::from_rgb(0, 8, 20),
            panel: Color32::from_rgb(1, 13, 30),
            panel_alt: Color32::from_rgb(0, 21, 51),
            toolbar: Color32::from_rgb(1, 13, 30),
            border: Color32::from_rgb(17, 38, 59),
            text: Color32::WHITE,
            muted: Color32::from_rgb(204, 206, 208),
            accent: Color32::from_rgb(28, 108, 255),
            accent_hover: Color32::from_rgb(61, 125, 255),
            accent_soft: Color32::from_rgb(13, 42, 102),
            danger: Color32::from_rgb(255, 68, 51),
            danger_soft: Color32::from_rgb(58, 23, 23),
            success: Color32::from_rgb(0, 204, 75),
            warning: Color32::from_rgb(255, 204, 2),
            input: Color32::from_rgb(0, 5, 14),
            meter_off: Color32::from_rgb(17, 38, 59),
            waveform_idle: Color32::from_rgb(38, 70, 112),
        }
    }

    pub fn light() -> Self {
        Self {
            bg: Color32::from_rgb(245, 247, 251),
            panel: Color32::WHITE,
            panel_alt: Color32::from_rgb(238, 242, 248),
            toolbar: Color32::WHITE,
            border: Color32::from_rgb(216, 224, 234),
            text: Color32::from_rgb(11, 18, 32),
            muted: Color32::from_rgb(93, 107, 126),
            accent: Color32::from_rgb(28, 108, 255),
            accent_hover: Color32::from_rgb(22, 87, 214),
            accent_soft: Color32::from_rgb(232, 239, 255),
            danger: Color32::from_rgb(217, 45, 32),
            danger_soft: Color32::from_rgb(254, 228, 226),
            success: Color32::from_rgb(6, 118, 71),
            warning: Color32::from_rgb(181, 71, 8),
            input: Color32::from_rgb(248, 250, 253),
            meter_off: Color32::from_rgb(226, 232, 240),
            waveform_idle: Color32::from_rgb(176, 190, 211),
        }
    }

    pub fn for_theme(theme: egui::Theme) -> Self {
        match theme {
            egui::Theme::Dark => Self::dark(),
            egui::Theme::Light => Self::light(),
        }
    }
}

pub fn frame(fill: Color32, border: Color32, radius: u8, margin: i8) -> Frame {
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(radius))
        .inner_margin(Margin::same(margin))
}

pub fn toolbar_button(
    ui: &mut Ui,
    icon: ToolbarIcon,
    label: &str,
    selected: bool,
    palette: Palette,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(100.0, 74.0), Sense::click());
    let fill = if selected {
        palette.accent
    } else if response.hovered() {
        palette.panel_alt
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(14), fill);
    }
    let color = if selected {
        Color32::WHITE
    } else {
        palette.muted
    };
    draw_icon(
        ui.painter(),
        rect.center_top() + Vec2::new(0.0, 25.0),
        icon,
        color,
    );
    ui.painter().text(
        rect.center_top() + Vec2::new(0.0, 49.0),
        Align2::CENTER_TOP,
        label,
        FontId::proportional(12.5),
        color,
    );
    response
}

#[derive(Clone, Copy)]
pub enum ToolbarIcon {
    Settings,
    Player,
    Scheduler,
    Stations,
    Servers,
    Encoders,
    Effects,
    Mixer,
}

pub fn draw_icon(painter: &Painter, center: Pos2, icon: ToolbarIcon, color: Color32) {
    let stroke = Stroke::new(1.6_f32, color);
    match icon {
        ToolbarIcon::Settings => {
            painter.circle_stroke(center, 9.0, stroke);
            painter.circle_stroke(center, 3.0, stroke);
            for index in 0..8 {
                let angle = index as f32 * std::f32::consts::TAU / 8.0;
                let direction = Vec2::new(angle.cos(), angle.sin());
                painter.line_segment(
                    [center + direction * 9.0, center + direction * 13.0],
                    stroke,
                );
            }
        }
        ToolbarIcon::Player => {
            painter.line_segment(
                [center + Vec2::new(3.0, -12.0), center + Vec2::new(3.0, 5.0)],
                stroke,
            );
            painter.line_segment(
                [
                    center + Vec2::new(3.0, -12.0),
                    center + Vec2::new(12.0, -9.0),
                ],
                stroke,
            );
            painter.circle_filled(center + Vec2::new(-1.0, 6.0), 4.5, color);
            painter.circle_filled(center + Vec2::new(8.0, 3.0), 4.5, color);
        }
        ToolbarIcon::Scheduler => {
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::splat(24.0)),
                CornerRadius::same(3),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    center + Vec2::new(-12.0, -5.0),
                    center + Vec2::new(12.0, -5.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    center + Vec2::new(-6.0, -15.0),
                    center + Vec2::new(-6.0, -9.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    center + Vec2::new(6.0, -15.0),
                    center + Vec2::new(6.0, -9.0),
                ],
                stroke,
            );
            painter.circle_filled(center + Vec2::new(0.0, 4.0), 2.0, color);
        }
        ToolbarIcon::Stations => {
            for (x, y) in [(-10.0, -9.0), (5.0, -9.0), (-2.5, 7.0)] {
                painter.rect_stroke(
                    Rect::from_center_size(center + Vec2::new(x, y), Vec2::splat(11.0)),
                    CornerRadius::same(2),
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
            painter.line_segment(
                [
                    center + Vec2::new(-4.0, -9.0),
                    center + Vec2::new(-1.0, 2.0),
                ],
                stroke,
            );
            painter.line_segment(
                [center + Vec2::new(9.0, -9.0), center + Vec2::new(2.0, 2.0)],
                stroke,
            );
        }
        ToolbarIcon::Servers => {
            for y in [-9.0, 3.0] {
                painter.rect_stroke(
                    Rect::from_center_size(center + Vec2::new(0.0, y), Vec2::new(28.0, 9.0)),
                    CornerRadius::same(2),
                    stroke,
                    egui::StrokeKind::Inside,
                );
                painter.circle_filled(center + Vec2::new(-9.0, y), 1.8, color);
                painter.line_segment(
                    [center + Vec2::new(-4.0, y), center + Vec2::new(9.0, y)],
                    stroke,
                );
            }
        }
        ToolbarIcon::Encoders => {
            for index in 0..7 {
                let x = -12.0 + index as f32 * 4.0;
                let height = 5.0 + ((index * 7) % 17) as f32;
                painter.line_segment(
                    [
                        center + Vec2::new(x, -height / 2.0),
                        center + Vec2::new(x, height / 2.0),
                    ],
                    stroke,
                );
            }
        }
        ToolbarIcon::Effects => {
            let points = [
                center + Vec2::new(0.0, -13.0),
                center + Vec2::new(3.0, -3.0),
                center + Vec2::new(13.0, 0.0),
                center + Vec2::new(3.0, 3.0),
                center + Vec2::new(0.0, 13.0),
                center + Vec2::new(-3.0, 3.0),
                center + Vec2::new(-13.0, 0.0),
                center + Vec2::new(-3.0, -3.0),
            ];
            for index in 0..points.len() {
                painter.line_segment([points[index], points[(index + 1) % points.len()]], stroke);
            }
            painter.circle_filled(center + Vec2::new(12.0, -11.0), 2.0, color);
        }
        ToolbarIcon::Mixer => {
            for x in [-9.0, 0.0, 9.0] {
                let y = ((x + 9.0) / 9.0 - 1.0) * 5.0;
                painter.line_segment(
                    [center + Vec2::new(x, -12.0), center + Vec2::new(x, 12.0)],
                    stroke,
                );
                painter.rect_filled(
                    Rect::from_center_size(center + Vec2::new(x, y), Vec2::new(9.0, 4.0)),
                    CornerRadius::same(1),
                    color,
                );
            }
        }
    }
}

pub fn vu_meter(ui: &mut Ui, peak_db: f32, rms_db: f32, height: f32, palette: Palette) {
    let width = 92.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(8), palette.input);
    let levels = [peak_db, rms_db];
    for (channel, level) in levels.into_iter().enumerate() {
        let x = rect.left() + 15.0 + channel as f32 * 48.0;
        let segment_height = 5.0;
        let gap = 3.0;
        let count = ((height - 16.0) / (segment_height + gap)) as i32;
        for index in 0..count {
            let y = rect.bottom() - 8.0 - (index + 1) as f32 * (segment_height + gap);
            let db = -54.0 + index as f32 * 54.0 / count.max(1) as f32;
            let color = if db > -3.0 {
                palette.danger
            } else if db > -12.0 {
                palette.warning
            } else {
                palette.success
            };
            let fill = if level >= db {
                color
            } else {
                palette.meter_off
            };
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(x, y), Vec2::new(30.0, segment_height)),
                CornerRadius::same(1),
                fill,
            );
        }
    }
    painter.text(
        rect.center_bottom() + Vec2::new(0.0, -3.0),
        Align2::CENTER_BOTTOM,
        "LUFS",
        FontId::proportional(11.0),
        palette.muted,
    );
}

pub fn waveform(ui: &mut Ui, width: f32, height: f32, seed: u64, progress: f32, palette: Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(10), palette.input);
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
            .size(16.0)
            .strong()
            .color(palette.text),
    );
}

pub fn status_dot(ui: &mut Ui, connected: bool, palette: Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
    ui.painter().circle_filled(
        rect.center(),
        5.0,
        if connected {
            palette.success
        } else {
            palette.muted
        },
    );
}

pub fn vertical_fader(ui: &mut Ui, value: &mut f32, min: f32, max: f32, height: f32) -> Response {
    ui.add_sized(
        Vec2::new(38.0, height),
        egui::Slider::new(value, min..=max)
            .vertical()
            .show_value(false),
    )
}
