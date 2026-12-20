use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::color::{ColorPalette, Rgba};
use crate::error::CoreError;
use crate::theme::{
    CanvasConfig, DisplayElements, FillStyle, Layer, ShapeKind, ShapeLayer, TextAlign, TextLayer,
    Theme, ThemeMeta, VisualEffect,
};

/// Result returned when importing a preset from Rainmeter (`.ini` / `.rmskin`), `.toml`, or `.json`.
#[derive(Debug, Clone)]
pub struct ImportResult {
    pub theme: Theme,
    pub imported_fonts: usize,
    pub source_format: &'static str,
}

/// Imports a clock preset from `.rmskin`, `.ini` (Rainmeter), `.toml` (JustClock), or `.json`.
/// Any bundled `.ttf`/`.otf` fonts discovered alongside the skin are copied into `user_fonts_dir`.
pub fn import_preset_from_path(
    path: &Path,
    user_fonts_dir: &Path,
) -> Result<ImportResult, CoreError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported Clock");

    match ext.as_str() {
        "toml" => {
            let text = read_text_auto_encoding(path)?;
            let mut theme = Theme::from_toml(&text)?;
            theme.meta.id = sanitize_id(&theme.meta.id);
            Ok(ImportResult {
                theme,
                imported_fonts: 0,
                source_format: "JustClock TOML",
            })
        }
        "json" => {
            let text = read_text_auto_encoding(path)?;
            let theme = parse_json_clock_theme(&text, stem)?;
            Ok(ImportResult {
                theme,
                imported_fonts: 0,
                source_format: "JSON Theme",
            })
        }
        "ini" => {
            let text = read_text_auto_encoding(path)?;
            let imported_fonts = copy_nearby_rainmeter_fonts(path, user_fonts_dir);
            let theme = parse_rainmeter_ini(&text, stem)?;
            Ok(ImportResult {
                theme,
                imported_fonts,
                source_format: "Rainmeter INI",
            })
        }
        "rmskin" | "zip" => import_rainmeter_rmskin(path, user_fonts_dir, stem),
        other => Err(CoreError::ImportFailed(format!(
            "unsupported file extension `.{other}` (expected .rmskin, .ini, .toml, or .json)"
        ))),
    }
}

/// Loads all saved user custom themes from `user_themes_dir/*.toml`.
#[must_use]
pub fn load_user_themes(user_themes_dir: &Path) -> Vec<Theme> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(user_themes_dir) else {
        return out;
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"))
        })
        .collect();
    paths.sort();

    for p in paths {
        if let Ok(raw) = fs::read_to_string(&p)
            && let Ok(theme) = Theme::from_toml(&raw)
        {
            out.push(theme);
        }
    }
    out
}

/// Persists a user-imported theme as `<id>.toml` in `user_themes_dir`.
pub fn save_user_theme(user_themes_dir: &Path, theme: &Theme) -> Result<PathBuf, CoreError> {
    fs::create_dir_all(user_themes_dir)?;
    let safe_id = sanitize_id(&theme.meta.id);
    let dest = user_themes_dir.join(format!("{safe_id}.toml"));
    let raw = theme.to_toml()?;
    fs::write(&dest, raw)?;
    Ok(dest)
}

/// Removes a saved user custom theme file by its `theme_id`.
pub fn delete_user_theme(user_themes_dir: &Path, theme_id: &str) -> bool {
    let safe_id = sanitize_id(theme_id);
    let target = user_themes_dir.join(format!("{safe_id}.toml"));
    fs::remove_file(target).is_ok()
}

/// Reads UTF-8, UTF-8 BOM, UTF-16 LE BOM, or UTF-16 BE BOM text files cleanly
/// (many Windows Rainmeter `.ini` skins are saved as UTF-16 LE).
fn read_text_auto_encoding(path: &Path) -> Result<String, CoreError> {
    let bytes = fs::read(path)?;
    Ok(decode_text_bytes(&bytes))
}

fn decode_text_bytes(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    let slice = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    String::from_utf8_lossy(slice).into_owned()
}

fn import_rainmeter_rmskin(
    path: &Path,
    user_fonts_dir: &Path,
    fallback_name: &str,
) -> Result<ImportResult, CoreError> {
    let file = File::open(path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| CoreError::ImportFailed(format!("invalid .rmskin archive: {e}")))?;

    let mut imported_fonts = 0_usize;
    let mut best_ini: Option<(i32, String, String)> = None;

    for idx in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(idx) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        let lower = name.to_ascii_lowercase();

        // Extract any bundled .ttf/.otf font straight into user_fonts_dir.
        if (lower.ends_with(".ttf") || lower.ends_with(".otf"))
            && let Some(fname) = Path::new(&name).file_name().and_then(|n| n.to_str())
        {
            let _ = fs::create_dir_all(user_fonts_dir);
            let mut buf = Vec::new();
            if entry.read_to_end(&mut buf).is_ok()
                && fs::write(user_fonts_dir.join(fname), &buf).is_ok()
            {
                imported_fonts += 1;
            }
            continue;
        }

        // Score .ini candidates to locate the main clock skin inside multi-skin .rmskin packs.
        if lower.ends_with(".ini")
            && !lower.ends_with("rmskin.ini")
            && !lower.contains("/settings/")
            && !lower.contains("variables.ini")
        {
            let mut buf = Vec::new();
            if entry.read_to_end(&mut buf).is_ok() {
                let text = decode_text_bytes(&buf);
                let score = score_rainmeter_clock_ini(&name, &text);
                if score > 0 && best_ini.as_ref().is_none_or(|(best, _, _)| score > *best) {
                    let skin_name = Path::new(&name)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or(fallback_name)
                        .to_owned();
                    best_ini = Some((score, skin_name, text));
                }
            }
        }
    }

    let Some((_, skin_name, ini_text)) = best_ini else {
        return Err(CoreError::ImportFailed(
            "no Rainmeter clock skin (.ini with Measure=Time) found inside .rmskin".into(),
        ));
    };

    let theme = parse_rainmeter_ini(&ini_text, &skin_name)?;
    Ok(ImportResult {
        theme,
        imported_fonts,
        source_format: "Rainmeter RMSKIN",
    })
}

fn score_rainmeter_clock_ini(path: &str, text: &str) -> i32 {
    let lower_text = text.to_ascii_lowercase();
    let lower_path = path.to_ascii_lowercase();
    let has_time = lower_text.contains("measure=time") || lower_text.contains("measure = time");
    let has_string =
        lower_text.contains("meter=string") || lower_text.contains("meter = string");
    if !has_string {
        return 0;
    }
    let mut score = 10;
    if has_time {
        score += 50;
    }
    if lower_path.contains("clock") || lower_path.contains("time") {
        score += 30;
    }
    if lower_path.contains("settings") || lower_path.contains("config") {
        score -= 40;
    }
    score
}

/// Copies any `.ttf`/`.otf` fonts found in `@Resources/Fonts` (up to 3 ancestor dirs) or sibling `Fonts`.
fn copy_nearby_rainmeter_fonts(ini_path: &Path, user_fonts_dir: &Path) -> usize {
    let mut copied = 0_usize;
    let mut cur = ini_path.parent();
    for _ in 0..4 {
        let Some(dir) = cur else {
            break;
        };
        for rel in ["@Resources/Fonts", "@Resources", "Fonts"] {
            let cand = dir.join(rel);
            if let Ok(entries) = fs::read_dir(&cand) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    let is_font = p
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf"));
                    if is_font
                        && let Some(fname) = p.file_name()
                    {
                        let _ = fs::create_dir_all(user_fonts_dir);
                        let dest = user_fonts_dir.join(fname);
                        if !dest.exists() && fs::copy(&p, &dest).is_ok() {
                            copied += 1;
                        }
                    }
                }
            }
        }
        cur = dir.parent();
    }
    copied
}

/// Parses a Rainmeter `.ini` clock skin into a clean, editable JustClock `Theme`.
pub fn parse_rainmeter_ini(ini_text: &str, skin_name: &str) -> Result<Theme, CoreError> {
    let mut sections: Vec<(String, HashMap<String, String>)> = Vec::new();
    let mut current_name: Option<String> = None;
    let mut current_map: HashMap<String, String> = HashMap::new();

    for raw_line in ini_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if let Some(name) = current_name.take() {
                sections.push((name, std::mem::take(&mut current_map)));
            }
            current_name = Some(line[1..line.len() - 1].trim().to_owned());
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_owned();
            current_map.insert(key, val);
        }
    }
    if let Some(name) = current_name {
        sections.push((name, current_map));
    }

    // 1. Collect [Variables] for #Var# expansion.
    let mut vars: HashMap<String, String> = HashMap::new();
    for (name, map) in &sections {
        if name.eq_ignore_ascii_case("Variables") {
            for (k, v) in map {
                vars.insert(k.to_ascii_lowercase(), v.clone());
            }
        }
    }

    // Expand nested variables twice so references inside [Variables] resolve too.
    for _ in 0..2 {
        let snapshot = vars.clone();
        for val in vars.values_mut() {
            *val = expand_rainmeter_vars(val, &snapshot);
        }
    }

    // 2. Collect Measure=Time formats.
    let mut time_measures: HashMap<String, String> = HashMap::new();
    for (name, map) in &sections {
        if map
            .get("measure")
            .is_some_and(|m| m.eq_ignore_ascii_case("time"))
        {
            let fmt = map
                .get("format")
                .map(|v| expand_rainmeter_vars(v, &vars))
                .unwrap_or_else(|| "%H:%M".to_owned());
            time_measures.insert(name.to_ascii_lowercase(), rainmeter_format_to_tokens(&fmt));
        }
    }

    // 3. Collect MeterStyle templates.
    let mut styles: HashMap<String, HashMap<String, String>> = HashMap::new();
    for (name, map) in &sections {
        if !map.contains_key("meter") && !map.contains_key("measure") {
            styles.insert(name.to_ascii_lowercase(), map.clone());
        }
    }

    // 4. Optional Rainmeter background ([Rainmeter] BackgroundMode=2 + SolidColor).
    let mut bg_color: Option<Rgba> = None;
    for (name, map) in &sections {
        if name.eq_ignore_ascii_case("Rainmeter")
            && map.get("backgroundmode").map(String::as_str) == Some("2")
            && let Some(raw_col) = map.get("solidcolor")
        {
            let expanded = expand_rainmeter_vars(raw_col, &vars);
            bg_color = parse_rainmeter_color(&expanded);
        }
    }

    // 5. Parse all visible Meter=String layers.
    struct ParsedMeter {
        id: String,
        content: String,
        font: String,
        size: f32,
        weight: u16,
        italic: bool,
        uppercase: bool,
        align: TextAlign,
        y: f32,
        letter_spacing: f32,
        color: Rgba,
        has_shadow: bool,
    }

    let mut meters: Vec<ParsedMeter> = Vec::new();
    let mut prev_x = 0.0_f32;
    let mut prev_y = 0.0_f32;
    let mut prev_h = 0.0_f32;

    for (name, raw_map) in &sections {
        if !raw_map
            .get("meter")
            .is_some_and(|m| m.eq_ignore_ascii_case("string"))
        {
            continue;
        }
        // Merge inherited MeterStyle keys first, then override with meter's own keys.
        let mut map: HashMap<String, String> = HashMap::new();
        if let Some(style_list) = raw_map.get("meterstyle") {
            for st_name in style_list.split('|').map(str::trim) {
                if let Some(st) = styles.get(&st_name.to_ascii_lowercase()) {
                    for (k, v) in st {
                        map.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        for (k, v) in raw_map {
            map.insert(k.clone(), v.clone());
        }

        if map.get("hidden").map(String::as_str) == Some("1") {
            continue;
        }

        let get = |k: &str| map.get(k).map(|v| expand_rainmeter_vars(v, &vars));

        // Resolve text / MeasureName(s).
        let mut measure_vals: Vec<String> = Vec::new();
        if let Some(m1) = get("measurename")
            && let Some(tok) = time_measures.get(&m1.to_ascii_lowercase())
        {
            measure_vals.push(tok.clone());
        }
        for idx in 2..=5 {
            if let Some(mn) = get(&format!("measurename{idx}"))
                && let Some(tok) = time_measures.get(&mn.to_ascii_lowercase())
            {
                measure_vals.push(tok.clone());
            }
        }

        let mut content = if let Some(txt) = get("text") {
            let mut resolved = txt;
            for (i, mv) in measure_vals.iter().enumerate() {
                resolved = resolved.replace(&format!("%{}", i + 1), mv);
            }
            for (m_name, tok) in &time_measures {
                let bracketed = format!("[{m_name}]");
                resolved = replace_case_insensitive(&resolved, &bracketed, tok);
            }
            resolved
        } else if !measure_vals.is_empty() {
            measure_vals.join(" ")
        } else {
            continue;
        };

        content = content.trim().to_owned();
        if content.is_empty() {
            continue;
        }

        let font = get("fontface")
            .filter(|f| !f.trim().is_empty())
            .unwrap_or_else(|| "Plus Jakarta Sans".to_owned());

        let pt_size = get("fontsize")
            .and_then(|s| parse_simple_f32(&s))
            .unwrap_or(28.0)
            .clamp(8.0, 220.0);
        // Rainmeter FontSize is in Windows points (1pt ~= 1.333px at 96 DPI).
        let px_size = (pt_size * 1.33).clamp(11.0, 180.0);

        let style_str = get("stringstyle")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let italic = style_str.contains("italic");
        let weight = get("fontweight")
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(if style_str.contains("bold") { 700 } else { 400 })
            .clamp(100, 900);

        let uppercase = get("stringcase")
            .is_some_and(|c| c.eq_ignore_ascii_case("upper"));

        let align_str = get("stringalign")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let align = if align_str.contains("right") {
            TextAlign::Right
        } else if align_str.contains("center") {
            TextAlign::Center
        } else {
            TextAlign::Left
        };

        let x = resolve_rainmeter_coord(get("x").as_deref(), prev_x, 0.0);
        let y = resolve_rainmeter_coord(get("y").as_deref(), prev_y, prev_h);

        let color = get("fontcolor")
            .and_then(|c| parse_rainmeter_color(&c))
            .unwrap_or(Rgba::WHITE);

        let mut letter_spacing = 0.0_f32;
        let mut has_shadow = get("stringeffect")
            .is_some_and(|e| e.eq_ignore_ascii_case("shadow"));
        for (k, v) in &map {
            if k.starts_with("inlinesetting") {
                let low = expand_rainmeter_vars(v, &vars).to_ascii_lowercase();
                if low.starts_with("characterspacing")
                    && let Some(num) = low.split('|').nth(1).and_then(|s| parse_simple_f32(s.trim()))
                {
                    letter_spacing = num.clamp(-4.0, 24.0);
                }
                if low.starts_with("shadow") {
                    has_shadow = true;
                }
            }
        }

        prev_x = x;
        prev_y = y;
        prev_h = px_size * 1.18;

        meters.push(ParsedMeter {
            id: sanitize_id(name),
            content,
            font,
            size: px_size,
            weight,
            italic,
            uppercase,
            align,
            y,
            letter_spacing,
            color,
            has_shadow,
        });
    }

    if meters.is_empty() {
        return Err(CoreError::ImportFailed(
            "no visible Meter=String clock elements found in Rainmeter .ini".into(),
        ));
    }

    // Normalize layout cleanly onto a well-proportioned JustClock canvas.
    let min_y = meters
        .iter()
        .map(|m| m.y)
        .fold(f32::INFINITY, f32::min);
    let max_bottom = meters
        .iter()
        .map(|m| m.y + m.size * 1.24)
        .fold(0.0_f32, f32::max);

    let max_est_w = meters
        .iter()
        .map(|m| {
            let sample_len = estimate_display_chars(&m.content) as f32;
            sample_len * (m.size * 0.62 + m.letter_spacing.max(0.0))
        })
        .fold(320.0_f32, f32::max);

    let pad = 24.0_f32;
    let canvas_w = (max_est_w + pad * 2.0).clamp(360.0, 760.0).round() as u32;
    let content_h = (max_bottom - min_y).max(80.0);
    let canvas_h = (content_h + pad * 2.0).clamp(110.0, 480.0).round() as u32;

    // Pick palette colors from the largest (primary) & secondary meters.
    let primary_col = meters
        .iter()
        .max_by(|a, b| a.size.total_cmp(&b.size))
        .map_or(Rgba::WHITE, |m| m.color);
    let secondary_col = meters
        .iter()
        .find(|m| m.color != primary_col)
        .map_or(Rgba::rgb(203, 213, 225), |m| m.color);

    let surface_hex = bg_color.map_or_else(|| "#16161A00".to_owned(), Rgba::to_hex);
    let palette = ColorPalette::from_pairs([
        ("primary", &primary_col.to_hex()),
        ("secondary", &secondary_col.to_hex()),
        ("accent", &secondary_col.to_hex()),
        ("surface", &surface_hex),
        ("border", "#FFFFFF28"),
        ("glow", &secondary_col.to_hex()),
        ("muted", &secondary_col.to_hex()),
    ]);

    let has_seconds = meters.iter().any(|m| m.content.contains("{second}"));
    let mut layers: Vec<Layer> = Vec::new();

    if let Some(bg) = bg_color
        && bg.a > 5
    {
        layers.push(Layer::Shape(Box::new(ShapeLayer {
            id: "custom_bg".into(),
            visible: true,
            kind: ShapeKind::RoundedRect,
            x: 8.0,
            y: 8.0,
            w: (canvas_w as f32 - 16.0).max(40.0),
            h: (canvas_h as f32 - 16.0).max(40.0),
            radius: 14.0,
            fill_color: Some("@surface".into()),
            stroke_color: Some("@border".into()),
            stroke_width: 1.0,
            rotation_deg: 0.0,
            opacity: 1.0,
            effects: Vec::new(),
        })));
    }

    let primary_idx = meters
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.size.total_cmp(&b.size))
        .map(|(i, _)| i)
        .unwrap_or(0);

    for (idx, m) in meters.into_iter().enumerate() {
        let color_spec = if idx == primary_idx || m.color == primary_col {
            "@primary".to_owned()
        } else {
            "@secondary".to_owned()
        };
        let norm_y = (m.y - min_y) + pad;
        let effects = if m.has_shadow {
            vec![VisualEffect::SoftShadow {
                dx: 0.0,
                dy: 4.0,
                blur: 12.0,
                color: "#00000080".into(),
            }]
        } else {
            Vec::new()
        };

        layers.push(Layer::Text(Box::new(TextLayer {
            id: format!("rm_{}", m.id),
            visible: true,
            content: m.content,
            font: m.font,
            weight: m.weight,
            italic: m.italic,
            size: m.size,
            x: pad,
            y: norm_y,
            width: Some((canvas_w as f32 - pad * 2.0).max(80.0)),
            align: if m.align == TextAlign::Left && meters_should_center(&m.id) {
                TextAlign::Center
            } else {
                m.align
            },
            letter_spacing: m.letter_spacing,
            rotation_deg: 0.0,
            arc_radius: 0.0,
            uppercase: m.uppercase,
            opacity: 1.0,
            fill: FillStyle::Solid { color: color_spec },
            stroke: None,
            effects,
        })));
    }

    let clean_name = prettify_name(skin_name);
    let theme = Theme {
        meta: ThemeMeta {
            id: format!("imported_{}", sanitize_id(&clean_name)),
            name: clean_name,
            author: "Rainmeter Import".into(),
            description: "Imported from Rainmeter skin.".into(),
            version: 1,
        },
        canvas: CanvasConfig {
            width: canvas_w,
            height: canvas_h,
            padding: 16,
            flip_x: false,
            flip_y: false,
        },
        palette,
        display: DisplayElements {
            show_hours: true,
            show_minutes: true,
            show_seconds: has_seconds,
            show_day: true,
            show_date: true,
        },
        layers,
    };
    theme.validate()?;
    Ok(theme)
}

fn meters_should_center(_id: &str) -> bool {
    false
}

/// Imports either a native JustClock JSON theme or a generic clock preset JSON object.
fn parse_json_clock_theme(raw: &str, fallback_name: &str) -> Result<Theme, CoreError> {
    if let Ok(mut theme) = serde_json::from_str::<Theme>(raw) {
        theme.meta.id = sanitize_id(&theme.meta.id);
        theme.validate()?;
        return Ok(theme);
    }

    let val: serde_json::Value = serde_json::from_str(raw)
        .map_err(|e| CoreError::ImportFailed(format!("invalid JSON file: {e}")))?;
    let Some(obj) = val.as_object() else {
        return Err(CoreError::ImportFailed(
            "JSON theme must be an object".into(),
        ));
    };

    let get_str = |keys: &[&str]| -> Option<String> {
        for &k in keys {
            if let Some(s) = obj.get(k).and_then(|v| v.as_str())
                && !s.trim().is_empty()
            {
                return Some(s.trim().to_owned());
            }
        }
        None
    };

    let name = get_str(&["name", "title", "presetName"])
        .unwrap_or_else(|| prettify_name(fallback_name));
    let font = get_str(&["font", "fontFamily", "font_family", "fontFace"])
        .unwrap_or_else(|| "Outfit".to_owned());
    let primary = get_str(&["color", "textColor", "primary", "primaryColor"])
        .and_then(|c| parse_rainmeter_color(&c))
        .unwrap_or(Rgba::WHITE);
    let accent = get_str(&["accent", "accentColor", "secondaryColor", "secondary"])
        .and_then(|c| parse_rainmeter_color(&c))
        .unwrap_or(Rgba::rgb(148, 163, 184));
    let bg = get_str(&["background", "backgroundColor", "surface", "bgColor"])
        .and_then(|c| parse_rainmeter_color(&c));

    let show_seconds = obj
        .get("showSeconds")
        .or_else(|| obj.get("show_seconds"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let use_24h = obj
        .get("use24h")
        .or_else(|| obj.get("is24h"))
        .or_else(|| obj.get("hour24"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    let size = obj
        .get("fontSize")
        .or_else(|| obj.get("size"))
        .and_then(serde_json::Value::as_f64)
        .map_or(112.0, |v| (v as f32).clamp(24.0, 170.0));

    let hour_tok = if use_24h { "{hour_24}" } else { "{hour_12}" };
    let mut layers = Vec::new();
    let surface_hex = bg.map_or_else(|| "#16161A00".to_owned(), Rgba::to_hex);

    if let Some(bg_col) = bg
        && bg_col.a > 5
    {
        layers.push(Layer::Shape(Box::new(ShapeLayer {
            id: "custom_bg".into(),
            visible: true,
            kind: ShapeKind::RoundedRect,
            x: 8.0,
            y: 8.0,
            w: 484.0,
            h: 204.0,
            radius: 16.0,
            fill_color: Some("@surface".into()),
            stroke_color: Some("@border".into()),
            stroke_width: 1.0,
            rotation_deg: 0.0,
            opacity: 0.95,
            effects: Vec::new(),
        })));
    }

    layers.push(Layer::Text(Box::new(TextLayer {
        id: "json_time".into(),
        visible: true,
        content: format!("{hour_tok}:{{minute}}"),
        font: font.clone(),
        weight: 600,
        italic: false,
        size,
        x: 20.0,
        y: 26.0,
        width: Some(460.0),
        align: TextAlign::Center,
        letter_spacing: 1.0,
        rotation_deg: 0.0,
        arc_radius: 0.0,
        uppercase: false,
        opacity: 1.0,
        fill: FillStyle::Solid {
            color: "@primary".into(),
        },
        stroke: None,
        effects: vec![VisualEffect::SoftShadow {
            dx: 0.0,
            dy: 5.0,
            blur: 14.0,
            color: "#00000078".into(),
        }],
    })));
    layers.push(Layer::Text(Box::new(TextLayer {
        id: "json_date".into(),
        visible: true,
        content: "{day_name}  •  {date} {month_name} {year}".into(),
        font,
        weight: 400,
        italic: false,
        size: 15.0,
        x: 20.0,
        y: 168.0,
        width: Some(460.0),
        align: TextAlign::Center,
        letter_spacing: 2.0,
        rotation_deg: 0.0,
        arc_radius: 0.0,
        uppercase: true,
        opacity: 0.9,
        fill: FillStyle::Solid {
            color: "@secondary".into(),
        },
        stroke: None,
        effects: Vec::new(),
    })));

    let theme = Theme {
        meta: ThemeMeta {
            id: format!("imported_{}", sanitize_id(&name)),
            name,
            author: "JSON Import".into(),
            description: "Imported from JSON theme.".into(),
            version: 1,
        },
        canvas: CanvasConfig {
            width: 500,
            height: 220,
            padding: 16,
            flip_x: false,
            flip_y: false,
        },
        palette: ColorPalette::from_pairs([
            ("primary", &primary.to_hex()),
            ("secondary", &accent.to_hex()),
            ("accent", &accent.to_hex()),
            ("surface", &surface_hex),
            ("border", "#FFFFFF28"),
            ("glow", &accent.to_hex()),
            ("muted", &accent.to_hex()),
        ]),
        display: DisplayElements {
            show_hours: true,
            show_minutes: true,
            show_seconds,
            show_day: true,
            show_date: true,
        },
        layers,
    };
    theme.validate()?;
    Ok(theme)
}

fn expand_rainmeter_vars(input: &str, vars: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('#') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('#') {
            let key = &after[..end];
            if let Some(val) = vars.get(&key.to_ascii_lowercase()) {
                out.push_str(val);
            } else {
                out.push('#');
                out.push_str(key);
                out.push('#');
            }
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

fn rainmeter_format_to_tokens(fmt: &str) -> String {
    let mut out = fmt.to_owned();
    for (from, to) in [
        ("%#H", "{hour_24}"),
        ("%#I", "{hour_12}"),
        ("%#d", "{date}"),
        ("%H", "{hour_24}"),
        ("%I", "{hour_12}"),
        ("%M", "{minute}"),
        ("%S", "{second}"),
        ("%p", "{ampm}"),
        ("%A", "{day_name}"),
        ("%a", "{day_short}"),
        ("%B", "{month_name}"),
        ("%b", "{month_short}"),
        ("%d", "{date}"),
        ("%e", "{date}"),
        ("%Y", "{year}"),
        ("%y", "{year}"),
        ("%R", "{hour_24}:{minute}"),
        ("%T", "{hour_24}:{minute}:{second}"),
        ("%X", "{hour_24}:{minute}:{second}"),
    ] {
        out = out.replace(from, to);
    }
    out
}

fn parse_rainmeter_color(spec: &str) -> Option<Rgba> {
    let s = spec.trim();
    if s.is_empty() {
        return None;
    }
    // Format 1: R,G,B or R,G,B,A
    if s.contains(',') {
        let nums: Vec<u8> = s
            .split(',')
            .filter_map(|p| parse_simple_f32(p.trim()).map(|v| v.round().clamp(0.0, 255.0) as u8))
            .collect();
        return match nums.len() {
            3 => Some(Rgba::rgb(nums[0], nums[1], nums[2])),
            4 => Some(Rgba::new(nums[0], nums[1], nums[2], nums[3])),
            _ => None,
        };
    }
    // Format 2: Hex (#RRGGBB, RRGGBB, RRGGBBAA)
    Rgba::parse_hex(s).ok()
}

fn resolve_rainmeter_coord(raw: Option<&str>, prev: f32, prev_span: f32) -> f32 {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return prev + prev_span;
    };
    if let Some(num) = s.strip_suffix('r') {
        return prev + parse_simple_f32(num).unwrap_or(0.0);
    }
    if let Some(num) = s.strip_suffix('R') {
        return prev + prev_span + parse_simple_f32(num).unwrap_or(0.0);
    }
    parse_simple_f32(s).unwrap_or(prev + prev_span)
}

fn parse_simple_f32(raw: &str) -> Option<f32> {
    let s = raw.trim().trim_matches(|c| c == '(' || c == ')').trim();
    if let Ok(v) = s.parse::<f32>() {
        return Some(v);
    }
    // Handle simple Rainmeter expressions like "60*1.2" or "200/2".
    if let Some((a, b)) = s.split_once('*')
        && let (Ok(fa), Ok(fb)) = (a.trim().parse::<f32>(), b.trim().parse::<f32>())
    {
        return Some(fa * fb);
    }
    if let Some((a, b)) = s.split_once('/')
        && let (Ok(fa), Ok(fb)) = (a.trim().parse::<f32>(), b.trim().parse::<f32>())
        && fb.abs() > 0.0001
    {
        return Some(fa / fb);
    }
    None
}

fn replace_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    let lower_h = haystack.to_ascii_lowercase();
    let lower_n = needle.to_ascii_lowercase();
    if !lower_h.contains(&lower_n) {
        return haystack.to_owned();
    }
    let mut out = String::with_capacity(haystack.len());
    let mut idx = 0;
    while let Some(pos) = lower_h[idx..].find(&lower_n) {
        out.push_str(&haystack[idx..idx + pos]);
        out.push_str(replacement);
        idx += pos + needle.len();
    }
    out.push_str(&haystack[idx..]);
    out
}

fn estimate_display_chars(template: &str) -> usize {
    template
        .replace("{hour_24}", "22")
        .replace("{hour_12}", "10")
        .replace("{minute}", "45")
        .replace("{second}", "30")
        .replace("{day_name}", "Wednesday")
        .replace("{day_upper}", "WEDNESDAY")
        .replace("{day_short}", "Wed")
        .replace("{month_name}", "December")
        .replace("{month_short}", "Dec")
        .replace("{date}", "16")
        .replace("{year}", "2026")
        .replace("{ampm}", "PM")
        .chars()
        .count()
        .max(4)
}

fn sanitize_id(raw: &str) -> String {
    let mut out: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    while out.contains("__") {
        out = out.replace("__", "_");
    }
    let trimmed = out.trim_matches('_').to_owned();
    if trimmed.is_empty() {
        "custom_clock".to_owned()
    } else {
        trimmed
    }
}

fn prettify_name(raw: &str) -> String {
    let cleaned = raw.replace(['_', '-'], " ");
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "Imported Clock".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_rainmeter_mond_style_ini() {
        let ini = r#"
[Rainmeter]
Update=1000

[Variables]
Font=Outfit
MainColor=245,245,247,255
SubColor=200,205,215

[MeasureDay]
Measure=Time
Format=%A

[MeasureDate]
Measure=Time
Format=%d %B, %Y

[MeasureTime]
Measure=Time
Format=%H:%M

[MeterDay]
Meter=String
MeasureName=MeasureDay
FontFace=#Font#
FontSize=42
FontColor=#MainColor#
StringAlign=Center
StringCase=Upper
InlineSetting=CharacterSpacing | 10
X=260
Y=10

[MeterDate]
Meter=String
MeasureName=MeasureDate
FontFace=#Font#
FontSize=14
FontColor=#SubColor#
StringAlign=Center
X=0r
Y=12R

[MeterTime]
Meter=String
MeasureName=MeasureTime
FontFace=#Font#
FontSize=24
FontColor=#MainColor#
StringStyle=Bold
StringAlign=Center
X=0r
Y=10R
"#;
        let theme = parse_rainmeter_ini(ini, "Mond_Clock");
        assert!(theme.is_ok(), "rainmeter parse failed: {:?}", theme.err());
        if let Ok(t) = theme {
            assert_eq!(t.meta.name, "Mond Clock");
            assert_eq!(t.layers.len(), 3);
            assert_eq!(t.primary_font(), "Outfit");
            assert!(t.validate().is_ok());
        }
    }

    #[test]
    fn parses_generic_json_clock_theme() {
        let json = r##"{
            "name": "Clean Neon",
            "fontFamily": "Space Grotesk",
            "textColor": "#F8FAFC",
            "accentColor": "#38BDF8",
            "backgroundColor": "#111318D0",
            "showSeconds": true,
            "use24h": true
        }"##;
        let theme = parse_json_clock_theme(json, "fallback");
        assert!(theme.is_ok(), "json parse failed: {:?}", theme.err());
        if let Ok(t) = theme {
            assert_eq!(t.meta.name, "Clean Neon");
            assert!(t.display.show_seconds);
            assert!(t.has_visible_background());
        }
    }
}
