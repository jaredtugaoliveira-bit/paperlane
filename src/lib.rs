//! Paperlane — a calm, local-first PDF reader.
//!
//! This library holds the whole application. The desktop executable in `main.rs` and the
//! Android package both start it from here.

pub mod app;
#[cfg(target_os = "android")]
pub mod android_bridge;
pub mod pdf;
pub mod printing;
pub mod scanfix;
pub mod scanpdf;
pub mod search;
pub mod theme;
pub mod updater;

/// Entry point for the Android build (GameActivity + winit's `android_main` glue).
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "C" fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use std::sync::OnceLock;

    static LOGGER: OnceLock<()> = OnceLock::new();
    LOGGER.get_or_init(|| {
        android_logger::init_once(
            android_logger::Config::default()
                .with_max_level(log::LevelFilter::Info)
                .with_tag("Paperlane"),
        );
    });
    log::info!("Paperlane starting on Android");
    android_bridge::remember_app(&app);

    let options = eframe::NativeOptions {
        android_app: Some(app),
        viewport: egui::ViewportBuilder::default()
            .with_title("Paperlane")
            .with_app_id("com.paperlane.reader"),
        ..Default::default()
    };

    let result = eframe::run_native(
        "Paperlane",
        options,
        Box::new(|cc| {
            theme::install_fonts_and_style(&cc.egui_ctx);
            let options = app::StartupOptions {
                enable_auto_update: true,
                ..app::StartupOptions::default()
            };
            let app = app::PaperlaneApp::new(cc, options);
            Ok(Box::new(app))
        }),
    );
    if let Err(err) = result {
        log::error!("Paperlane could not start: {err}");
    }
}
