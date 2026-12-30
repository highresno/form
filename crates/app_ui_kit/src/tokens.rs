//! THE ONLY PLACE with raw colours, sizes, corners and fonts, named for what they are FOR. The values are those of
//! Create. Change one here and it changes everywhere. Dark only, no shadows.

use egui::{Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke, Style};
use std::sync::Arc;

const fn grey(rgb: u32) -> Color32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// Behind the panels.
pub const BG: Color32 = grey(0x11_11_13);
pub const SURFACE: Color32 = grey(0x1C_1C_20);
pub const SURFACE_SUNK: Color32 = grey(0x18_18_1B);
pub const SURFACE_RAISED: Color32 = grey(0x23_23_27);
pub const SURFACE_HOVER: Color32 = grey(0x2B_2B_30);
pub const FLOATING: Color32 = grey(0x23_23_27);
pub const LINE: Color32 = grey(0x34_34_3B);
pub const LINE_SOFT: Color32 = grey(0x2B_2B_30);
pub const EDGE: Color32 = grey(0x4A_4A_52);
pub const BORDER_CONTROL: Color32 = grey(0x78_78_7E);
pub const TEXT: Color32 = grey(0xEE_EE_F2);
pub const TEXT_MUTED: Color32 = grey(0x96_96_A2);
pub const ACCENT: Color32 = grey(0xB9_A5_F6);
pub const ACCENT_FILL: Color32 = grey(0x33_2E_45);
pub const WARN: Color32 = grey(0xE8_A0_3C);
pub const DANGER: Color32 = grey(0xFF_8F_66);
pub const LOCKED: Color32 = grey(0xE8_C5_47);
pub const ON_ACCENT: Color32 = grey(0x1C_1C_20);
pub const AXES: [Color32; 3] = [grey(0xD8_50_5C), grey(0x76_A8_3C), grey(0x4C_86_DC)];
/// Quads that are worked on: faces of four and of three, edges with nothing beside them, and points where three or five
/// edges meet.
pub const MESH_QUADS: Color32 = grey(0x5C_7C_A6);
pub const MESH_TRIANGLES: Color32 = grey(0xD9_84_2E);
pub const MESH_OPEN: Color32 = grey(0xE8_C5_47);
pub const MESH_THREE: Color32 = grey(0x4F_8F_E8);
pub const MESH_FIVE: Color32 = grey(0xEE_4C_5C);
/// How much of the model the quads let through, seen as glass.
pub const MESH_GLASS: f32 = 0.45;
/// Under lines over the picture, so they are seen on anything.
pub const HALO: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 140);
pub const SCRIM: Color32 = Color32::from_rgba_premultiplied(4, 4, 5, 170);
pub const SWATCH_EDGE: Color32 = Color32::from_rgba_premultiplied(41, 41, 41, 41);
/// Behind the model.
pub const VIEW: Color32 = grey(0x15_15_18);
pub const BRAND: [Color32; 4] = [grey(0x29_25_38), grey(0xDC_D2_FB), grey(0x9B_7F_E8), grey(0x64_46_C4)];

pub const DISABLED: f32 = 0.4;

pub const SPACE_1: f32 = 4.0;
pub const SPACE_2: f32 = 8.0;
pub const SPACE_3: f32 = 12.0;
pub const SPACE_4: f32 = 16.0;
pub const SPACE_6: f32 = 24.0;
pub const HAIRLINE: f32 = 1.0;
pub const CONTROL: f32 = 28.0;
pub const CONTROL_SMALL: f32 = 24.0;
pub const TOOL: f32 = 32.0;
pub const ROW: f32 = 32.0;
pub const ICON: f32 = 16.0;
pub const ICON_SMALL: f32 = 14.0;
pub const ICON_LARGE: f32 = 18.0;
pub const TOP_BAR: f32 = 40.0;
pub const VIEW_BAR: f32 = 34.0;
pub const AREA_GAP: f32 = 4.0;
/// Width and height no panel goes under.
pub const AREA_LEAST: [f32; 2] = [180.0, 84.0];
/// The corner of a panel: drag in = split, out = join.
pub const AREA_CORNER: f32 = 14.0;
/// From here an edge jumps to where it fits.
pub const AREA_SNAP: f32 = 14.0;
/// A place to let a panel go.
pub const TILE: f32 = 32.0;
pub const LANDING: f32 = 0.1;
pub const HOVER_LINE: f32 = 0.7;
pub const LIST_WIDTH: f32 = 184.0;
pub const SIDE_WIDTH: f32 = 228.0;
pub const VALUE_WIDTH: f32 = 104.0;
pub const SHELF: f32 = 178.0;
pub const CARD: [f32; 2] = [90.0, 112.0];
/// The rows of what is in a layer, and the small pictures there.
pub const ROW_INSIDE: f32 = 28.0;
pub const THUMB_SMALL: f32 = 20.0;
pub const THUMB: f32 = 26.0;
/// Over what a mask hides, until he picks another.
pub const OVERLAY: [f32; 3] = [1.0, 0.0, 0.0];
pub const SWITCH: [f32; 2] = [32.0, 18.0];
pub const PROGRESS: f32 = 3.0;
pub const PICKER: [f32; 2] = [220.0, 150.0];
pub const MENU_WIDTH: f32 = 190.0;
pub const WINDOW: [f32; 2] = [1440.0, 860.0];
pub const WINDOW_LEAST: [f32; 2] = [900.0, 560.0];

pub const RADIUS: CornerRadius = CornerRadius::same(3);
pub const RADIUS_SMALL: CornerRadius = CornerRadius::same(2);
pub const RADIUS_FLOATING: CornerRadius = CornerRadius::same(6);
pub const RADIUS_PILL: CornerRadius = CornerRadius::same(9);

pub const TOOLTIP_DELAY: f32 = 0.35;
pub const DRAG_STARTS: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Small,
    Label,
    Strong,
    Heading,
    Large,
    Number,
    NumberThin,
}

const SANS: &str = "sans";
const STRONG: &str = "sans_strong";
const BOLD: &str = "sans_bold";
const CODE: &str = "code";

impl Type {
    pub fn font(self) -> FontId {
        let (size, family) = match self {
            Self::Small => (11.0, SANS),
            Self::Label => (12.5, SANS),
            Self::Strong => (12.5, STRONG),
            Self::Heading => (12.5, BOLD),
            Self::Large => (17.0, STRONG),
            Self::Number => (12.0, CODE),
            Self::NumberThin => (11.0, CODE),
        };
        FontId::new(size, FontFamily::Name(family.into()))
    }
}

pub fn mix(top: Color32, amount: f32, under: Color32) -> Color32 {
    under.lerp_to_gamma(top, amount)
}

pub fn color(c: [f32; 3]) -> Color32 {
    let [r, g, b] = c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
    Color32::from_rgb(r, g, b)
}

pub fn install(ctx: &Context) {
    ctx.set_fonts(fonts());
    ctx.all_styles_mut(style);
    ctx.options_mut(|o| {
        o.input_options.max_click_dist = DRAG_STARTS;
        o.input_options.max_click_duration = f64::INFINITY;
        o.zoom_with_keyboard = false;
    });
}

fn fonts() -> FontDefinitions {
    let sans: &'static [u8] = include_bytes!("../assets/magnus-sans-numbers.ttf");
    let code: &'static [u8] = include_bytes!("../assets/google-sans-code.ttf");
    let mut fonts = FontDefinitions::empty();
    for (name, bytes, weight) in [(SANS, sans, 400.0), (STRONG, sans, 500.0), (BOLD, sans, 700.0), (CODE, code, 450.0)]
    {
        let mut data = FontData::from_static(bytes);
        data.tweak.coords = egui::epaint::text::VariationCoords::new([("wght", weight), ("opsz", 12.0)]);
        fonts.font_data.insert(name.to_owned(), Arc::new(data));
        let other = if name == CODE { SANS } else { CODE };
        fonts.families.insert(FontFamily::Name(name.into()), vec![name.to_owned(), other.to_owned()]);
    }
    fonts.families.insert(FontFamily::Proportional, vec![SANS.to_owned()]);
    fonts.families.insert(FontFamily::Monospace, vec![CODE.to_owned()]);
    fonts
}

fn style(style: &mut Style) {
    style.interaction.tooltip_delay = TOOLTIP_DELAY;
    style.interaction.selectable_labels = false;
    style.interaction.show_tooltips_only_when_still = false;
    style.spacing.item_spacing = egui::Vec2::ZERO;
    // A menu may be as tall as the window lets it.
    style.spacing.default_area_size = egui::vec2(600.0, 2000.0);
    style.spacing.menu_margin = Margin::same(4);
    style.spacing.scroll = egui::style::ScrollStyle::floating();
    style.animation_time = 0.12;
    let look = &mut style.visuals;
    *look = egui::Visuals::dark();
    look.text_options.color_transfer_function = egui::epaint::FontColorTransferFunction::Off;
    look.override_text_color = Some(TEXT);
    look.window_shadow = egui::Shadow::NONE;
    look.popup_shadow = egui::Shadow::NONE;
    look.window_fill = FLOATING;
    look.panel_fill = BG;
    look.extreme_bg_color = SURFACE_SUNK;
    look.text_edit_bg_color = Some(Color32::TRANSPARENT);
    look.window_stroke = Stroke::new(HAIRLINE, EDGE);
    look.menu_corner_radius = RADIUS_FLOATING;
    look.selection.bg_fill = mix(ACCENT, 0.35, SURFACE);
    look.selection.stroke = Stroke::new(HAIRLINE, TEXT);
    look.text_cursor.stroke = Stroke::new(HAIRLINE, TEXT);
    look.window_corner_radius = RADIUS;
}
