use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use fontique::{Collection, CollectionOptions, GenericFamily, SourceCache, SourceCacheOptions};

const SYSTEM_FONT_KEY: &str = "cloudall_system_ui";

const UI_FONT_CANDIDATES: [&str; 10] = [
    "Cantarell",
    "Ubuntu",
    "Adwaita Sans",
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
    "Segoe UI",
    "SF Pro Text",
    "SF Pro Display",
    "Helvetica Neue",
];

/// Installs the OS font fallback provider so glyphs missing from the chosen
/// font (CJK, Arabic, emoji, ...) are resolved from system fonts.
pub fn install_system_font_provider(ctx: &egui::Context) {
    ctx.add_font_provider(Arc::new(
        egui_system_font_provider::SystemFontProvider::new(),
    ));
}

/// Enumerates installed system font families, sorted and de-duplicated.
pub fn list_system_fonts() -> Vec<String> {
    let mut collection = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: true,
    });
    let mut names: Vec<String> = collection.family_names().map(str::to_owned).collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

/// Picks the OS default UI font using the platform's generic family mapping,
/// falling back to common UI font names if the platform exposes none.
pub fn detect_system_ui_font(names: &[String]) -> Option<String> {
    let mut collection = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: true,
    });
    let generics = if cfg!(target_os = "linux") {
        [
            GenericFamily::SansSerif,
            GenericFamily::SystemUi,
            GenericFamily::UiSansSerif,
        ]
    } else {
        [
            GenericFamily::SystemUi,
            GenericFamily::UiSansSerif,
            GenericFamily::SansSerif,
        ]
    };
    for generic in generics {
        let ids: Vec<_> = collection.generic_families(generic).collect();
        for id in ids {
            if let Some(name) = collection.family_name(id) {
                if let Some(found) = names
                    .iter()
                    .find(|candidate| candidate.eq_ignore_ascii_case(name))
                {
                    return Some(found.clone());
                }
            }
        }
    }
    for candidate in UI_FONT_CANDIDATES {
        if let Some(found) = names
            .iter()
            .find(|name| name.eq_ignore_ascii_case(candidate))
        {
            return Some(found.clone());
        }
    }
    names
        .iter()
        .find(|name| {
            let lower = name.to_lowercase();
            lower.contains("sans") && !lower.contains("mono")
        })
        .cloned()
}

/// Loads a system font family into egui as the primary proportional font,
/// keeping egui's bundled fonts as fallbacks for missing glyphs.
pub fn apply_font(ctx: &egui::Context, family: &str) -> bool {
    let Some((bytes, index)) = load_font(family) else {
        return false;
    };
    let mut fonts = FontDefinitions::default();
    let mut data = FontData::from_owned(bytes);
    data.index = index;
    fonts
        .font_data
        .insert(SYSTEM_FONT_KEY.to_owned(), Arc::new(data));
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, SYSTEM_FONT_KEY.to_owned());
    ctx.set_fonts(fonts);
    true
}

fn load_font(family: &str) -> Option<(Vec<u8>, u32)> {
    let mut collection = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: true,
    });
    let id = collection.family_id(family)?;
    let info = collection.family(id)?;
    let font = info.default_font()?;
    let mut cache = SourceCache::new(SourceCacheOptions { shared: false });
    let blob = font.load(Some(&mut cache))?;
    let bytes: &[u8] = blob.as_ref();
    Some((bytes.to_vec(), font.index()))
}
