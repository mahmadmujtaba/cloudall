use std::sync::{LazyLock, RwLock};

use eframe::egui::{self, Color32, FontId, Stroke};

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub top_bg: Color32,
    pub sidebar_bg: Color32,
    pub panel_bg: Color32,
    pub card_bg: Color32,
    pub input_bg: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub accent_dark: Color32,
    pub select_bg: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub green: Color32,
    pub amber: Color32,
    pub red: Color32,
    pub purple: Color32,
    pub white: Color32,
    pub is_dark: bool,
}

pub struct ThemeDef {
    pub name: &'static str,
    pub accent: Color32,
    pub dark_bg: Color32,
    pub dark_panel: Color32,
    pub light_bg: Color32,
    pub light_panel: Color32,
}

pub const ZOOM_LEVELS: [u32; 9] = [80, 90, 95, 100, 105, 110, 120, 150, 200];

pub const THEMES: [ThemeDef; 20] = [
    // Linux (10)
    ThemeDef {
        name: "Breeze",
        accent: rgb(61, 174, 233),
        dark_bg: rgb(17, 21, 26),
        dark_panel: rgb(27, 33, 41),
        light_bg: rgb(239, 241, 244),
        light_panel: rgb(252, 253, 254),
    },
    ThemeDef {
        name: "Adwaita",
        accent: rgb(53, 132, 228),
        dark_bg: rgb(24, 24, 26),
        dark_panel: rgb(35, 35, 38),
        light_bg: rgb(246, 245, 244),
        light_panel: rgb(255, 255, 255),
    },
    ThemeDef {
        name: "Arc",
        accent: rgb(82, 148, 226),
        dark_bg: rgb(38, 42, 51),
        dark_panel: rgb(48, 53, 64),
        light_bg: rgb(244, 245, 247),
        light_panel: rgb(255, 255, 255),
    },
    ThemeDef {
        name: "Materia",
        accent: rgb(0, 150, 136),
        dark_bg: rgb(33, 33, 33),
        dark_panel: rgb(48, 48, 48),
        light_bg: rgb(236, 239, 241),
        light_panel: rgb(255, 255, 255),
    },
    ThemeDef {
        name: "Numix",
        accent: rgb(240, 84, 76),
        dark_bg: rgb(45, 45, 45),
        dark_panel: rgb(58, 58, 58),
        light_bg: rgb(245, 245, 245),
        light_panel: rgb(255, 255, 255),
    },
    ThemeDef {
        name: "Pop!_OS",
        accent: rgb(72, 185, 199),
        dark_bg: rgb(34, 34, 38),
        dark_panel: rgb(46, 46, 51),
        light_bg: rgb(242, 243, 245),
        light_panel: rgb(255, 255, 255),
    },
    ThemeDef {
        name: "Dracula",
        accent: rgb(189, 147, 249),
        dark_bg: rgb(40, 42, 54),
        dark_panel: rgb(46, 49, 66),
        light_bg: rgb(243, 242, 246),
        light_panel: rgb(255, 255, 255),
    },
    ThemeDef {
        name: "Nord",
        accent: rgb(136, 192, 208),
        dark_bg: rgb(46, 52, 64),
        dark_panel: rgb(59, 66, 82),
        light_bg: rgb(236, 239, 244),
        light_panel: rgb(255, 255, 255),
    },
    ThemeDef {
        name: "Gruvbox",
        accent: rgb(254, 128, 25),
        dark_bg: rgb(40, 40, 40),
        dark_panel: rgb(60, 56, 54),
        light_bg: rgb(251, 241, 199),
        light_panel: rgb(253, 244, 215),
    },
    ThemeDef {
        name: "Catppuccin",
        accent: rgb(203, 166, 247),
        dark_bg: rgb(30, 30, 46),
        dark_panel: rgb(49, 50, 68),
        light_bg: rgb(239, 241, 245),
        light_panel: rgb(255, 255, 255),
    },
    // Windows (5)
    ThemeDef {
        name: "Windows 11",
        accent: rgb(0, 120, 212),
        dark_bg: rgb(16, 20, 24),
        dark_panel: rgb(28, 28, 30),
        light_bg: rgb(243, 243, 243),
        light_panel: rgb(255, 255, 255),
    },
    ThemeDef {
        name: "Windows 10",
        accent: rgb(0, 120, 215),
        dark_bg: rgb(16, 16, 16),
        dark_panel: rgb(31, 31, 31),
        light_bg: rgb(230, 230, 230),
        light_panel: rgb(246, 246, 246),
    },
    ThemeDef {
        name: "Windows 8.1",
        accent: rgb(30, 144, 255),
        dark_bg: rgb(24, 26, 31),
        dark_panel: rgb(35, 39, 46),
        light_bg: rgb(228, 228, 228),
        light_panel: rgb(255, 255, 255),
    },
    ThemeDef {
        name: "Windows 7",
        accent: rgb(45, 137, 239),
        dark_bg: rgb(15, 27, 42),
        dark_panel: rgb(22, 38, 59),
        light_bg: rgb(220, 231, 245),
        light_panel: rgb(243, 248, 254),
    },
    ThemeDef {
        name: "Windows XP",
        accent: rgb(36, 94, 220),
        dark_bg: rgb(27, 42, 74),
        dark_panel: rgb(36, 58, 99),
        light_bg: rgb(236, 233, 216),
        light_panel: rgb(255, 255, 255),
    },
    // macOS (5)
    ThemeDef {
        name: "macOS Sequoia",
        accent: rgb(0, 122, 255),
        dark_bg: rgb(28, 28, 30),
        dark_panel: rgb(44, 44, 46),
        light_bg: rgb(242, 242, 247),
        light_panel: rgb(255, 255, 255),
    },
    ThemeDef {
        name: "macOS Sonoma",
        accent: rgb(0, 122, 255),
        dark_bg: rgb(30, 30, 30),
        dark_panel: rgb(45, 45, 45),
        light_bg: rgb(236, 236, 238),
        light_panel: rgb(255, 255, 255),
    },
    ThemeDef {
        name: "macOS Ventura",
        accent: rgb(10, 132, 255),
        dark_bg: rgb(31, 31, 33),
        dark_panel: rgb(46, 46, 48),
        light_bg: rgb(240, 240, 242),
        light_panel: rgb(255, 255, 255),
    },
    ThemeDef {
        name: "macOS Monterey",
        accent: rgb(0, 122, 255),
        dark_bg: rgb(32, 33, 36),
        dark_panel: rgb(47, 48, 51),
        light_bg: rgb(232, 232, 234),
        light_panel: rgb(250, 250, 250),
    },
    ThemeDef {
        name: "macOS Big Sur",
        accent: rgb(0, 122, 255),
        dark_bg: rgb(29, 29, 31),
        dark_panel: rgb(44, 44, 46),
        light_bg: rgb(229, 229, 231),
        light_panel: rgb(245, 245, 247),
    },
];

static ACTIVE_PALETTE: LazyLock<RwLock<Palette>> =
    LazyLock::new(|| RwLock::new(theme_palette(0, true)));

pub fn palette() -> Palette {
    *ACTIVE_PALETTE.read().expect("palette lock poisoned")
}

pub fn set_palette(p: Palette) {
    *ACTIVE_PALETTE.write().expect("palette lock poisoned") = p;
}

pub fn theme_palette(theme_idx: usize, dark: bool) -> Palette {
    let def = THEMES
        .get(theme_idx)
        .or_else(|| THEMES.first())
        .expect("THEMES is non-empty");
    if dark {
        let bg = def.dark_bg;
        let panel = def.dark_panel;
        let accent = def.accent;
        Palette {
            bg,
            top_bg: mix(bg, Color32::BLACK, 0.15),
            sidebar_bg: mix(bg, Color32::BLACK, 0.08),
            panel_bg: panel,
            card_bg: lighten(panel, 0.06),
            input_bg: mix(bg, Color32::BLACK, 0.18),
            border: lighten(panel, 0.12),
            accent,
            accent_dark: darken(accent, 0.25),
            select_bg: mix(panel, accent, 0.38),
            text: rgb(232, 237, 245),
            muted: rgb(148, 163, 184),
            green: rgb(34, 197, 94),
            amber: rgb(245, 158, 11),
            red: rgb(239, 68, 68),
            purple: rgb(139, 92, 246),
            white: rgb(248, 250, 252),
            is_dark: true,
        }
    } else {
        let bg = def.light_bg;
        let panel = def.light_panel;
        let accent = darken(def.accent, 0.06);
        Palette {
            bg,
            top_bg: panel,
            sidebar_bg: mix(panel, bg, 0.35),
            panel_bg: panel,
            card_bg: mix(panel, bg, 0.25),
            input_bg: panel,
            border: darken(bg, 0.16),
            accent,
            accent_dark: darken(accent, 0.28),
            select_bg: mix(panel, accent, 0.22),
            text: rgb(31, 41, 55),
            muted: rgb(100, 116, 139),
            green: rgb(22, 163, 74),
            amber: rgb(217, 119, 6),
            red: rgb(220, 38, 38),
            purple: rgb(124, 58, 237),
            white: rgb(255, 255, 255),
            is_dark: false,
        }
    }
}

pub fn configure_base_style(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        style.text_styles.insert(
            egui::TextStyle::Body,
            FontId::new(12.0, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            FontId::new(11.5, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Small,
            FontId::new(10.0, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Heading,
            FontId::new(18.0, egui::FontFamily::Proportional),
        );
    });
}

pub fn apply_palette(ctx: &egui::Context, pal: Palette) {
    set_palette(pal);
    let visuals = visuals_from_palette(pal);
    ctx.set_theme(if pal.is_dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.visuals = visuals.clone();
    });
    ctx.style_mut_of(egui::Theme::Light, |style| {
        style.visuals = visuals;
    });
}

fn visuals_from_palette(pal: Palette) -> egui::Visuals {
    let mut v = if pal.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = pal.bg;
    v.window_fill = pal.panel_bg;
    v.extreme_bg_color = pal.input_bg;
    v.faint_bg_color = pal.card_bg;
    v.hyperlink_color = pal.accent;
    v.override_text_color = Some(pal.text);
    v.selection.bg_fill = pal.select_bg;
    v.selection.stroke = Stroke::new(1.0, pal.accent);

    v.widgets.noninteractive.bg_fill = pal.card_bg;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, pal.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, pal.text);

    v.widgets.inactive.bg_fill = pal.card_bg;
    v.widgets.inactive.weak_bg_fill = pal.card_bg;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, pal.border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, pal.text);

    v.widgets.hovered.bg_fill = mix(pal.card_bg, pal.accent, 0.16);
    v.widgets.hovered.weak_bg_fill = mix(pal.card_bg, pal.accent, 0.16);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, pal.accent);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, pal.text);

    v.widgets.active.bg_fill = pal.accent_dark;
    v.widgets.active.weak_bg_fill = pal.accent_dark;
    v.widgets.active.bg_stroke = Stroke::new(1.0, pal.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0, pal.white);

    v
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgb(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
    )
}

fn darken(c: Color32, amount: f32) -> Color32 {
    mix(c, Color32::BLACK, amount)
}

fn lighten(c: Color32, amount: f32) -> Color32 {
    mix(c, Color32::WHITE, amount)
}
