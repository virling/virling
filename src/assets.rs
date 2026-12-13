//! Shared with the site worker, which renders some of the same templates.

/// The dashboard stylesheet, kept in parts under assets/app and served as one file.
pub const APP_CSS: &str = concat!(
    include_str!("../assets/app/01-base.css"),
    include_str!("../assets/app/02-dashboard.css"),
    include_str!("../assets/app/03-journeys.css"),
    include_str!("../assets/app/04-reports-globe.css"),
    include_str!("../assets/app/05-redesign.css"),
    include_str!("../assets/app/06-vx.css"),
);

/// The dashboard script, kept in parts under assets/app and served as one file.
pub const APP_JS: &str = concat!(
    include_str!("../assets/app/01-controls.js"),
    include_str!("../assets/app/02-dashboard.js"),
    include_str!("../assets/app/03-theme.js"),
);

/// The globe page script, kept in parts under assets/globe and served as one file.
pub const GLOBE_JS: &str = concat!(
    include_str!("../assets/globe/01-scene.js"),
    include_str!("../assets/globe/02-controls.js"),
);

/// Changes whenever app.css, app.js or globe.js change, so browsers fetch the new files after an update.
pub fn asset_v() -> &'static str {
    static V: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let h = APP_CSS
            .bytes()
            .chain(APP_JS.bytes())
            .chain(GLOBE_JS.bytes())
            .fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
                (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
            });
        format!("{:08x}", h as u32)
    });
    &V
}
