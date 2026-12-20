mod classic;
mod editorial;
mod layout;
mod modern;
mod signature;

use crate::theme::Theme;

pub use self::classic::*;
pub use self::editorial::*;
pub use self::layout::*;
pub use self::modern::*;
pub use self::signature::*;
/// Returns the signature default preset shown on first launch.
#[must_use]
pub fn default_preset() -> Theme {
    justclock_signature()
}

/// Returns all 78 handcrafted, modern minimalist clock & calendar designs across center, curved/orbital, edge, corner, and bar layouts.
#[must_use]
pub fn builtin_presets() -> Vec<Theme> {
    vec![
        justclock_signature(),
        editorial_glass(),
        sculptural_poster(),
        solar_arch(),
        halo_crest(),
        left_orbit(),
        corner_arc_tl(),
        zen_ring(),
        split_horizon(),
        top_ribbon(),
        edge_vertical(),
        vertical_calendar(),
        vertical_kinetic(),
        orbit_rim(),
        barcode_minimal(),
        vintage_circle(),
        orbital_hud(),
        precision_dial(),
        roman_skeleton(),
        arc_pulse(),
        tile_calendar(),
        pin_drop(),
        ascii_matrix(),
        ascii_figlet(),
        ascii_slant(),
        ascii_ansi(),
        airy_hairline(),
        feather_thin(),
        anurati_mond(),
        clean_lockscreen(),
        step_cascade(),
        editorial_word(),
        pipe_date(),
        pixel_stack(),
        ember_accent(),
        day_hero(),
        bold_baseline(),
        ghost_numeral(),
        editorial_frame(),
        silk_hairline(),
        duo_hairline(),
        amber_editorial(),
        ink_blossom(),
        ribbon_bars(),
        vertical_duo_hairline(),
        magenta_hairline(),
        corner_block_tr(),
        frosted_cascade(),
        diagonal_blade(),
        sunset_overlap(),
        sidebar_monolith(),
        tokyo_tower(),
        corner_whisper(),
        corner_frame(),
        corner_glass_tile(),
        dock_capsule(),
        ticker_strip(),
        serif_whisper(),
        monolith_atelier(),
        mond_classic(),
        elegance_light(),
        nordic_split(),
        nordic_outline(),
        duotone_stack(),
        braun_flip(),
        frosted_pill(),
        syne_kinetic(),
        mono_telemetry(),
        garamond_atelier(),
        bauhaus_analog(),
        mondaine_railway(),
        leica_chronograph(),
        standby_giant(),
        vogue_serif(),
        nothing_matrix(),
        dieter_minimal(),
        kyoto_print(),
        arcade_pixel(),
    ]
}
