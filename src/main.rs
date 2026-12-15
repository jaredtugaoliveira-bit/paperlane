//! Paperlane — a calm, local-first PDF reader for the desktop.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use paperlane_core::app::{PaperlaneApp, StartupOptions};
use paperlane_core::theme;
use paperlane_core::updater;

fn print_help() {
    println!(
        "Paperlane — PDF reader\n\n\
         Usage: paperlane [PDF] [--screenshot <file.png>]\n\n\
         Options:\n\
           --screenshot <file.png>   Open without focus, draw the window, save a PNG and exit\n\
           --open <PDF>              Open a PDF file on launch\n\
           --show-print-dialog       Open the Print dialog on launch\n\
           --show-updates            Open the Updates dialog on launch and check GitHub\n\
           --check-updates <file>    Check GitHub without opening a window, write the result\n\
           --phone                   Preview the phone layout in a 412x900 window\n\
           --show-pages              Open the pages panel/sheet on launch\n\
           --search <text>           Open the find bar and search for text on launch\n\
           --search-case             Make the launch search match upper/lower case\n\
           --show-bookmarks          Open the bookmarks tab on launch\n\
           --bookmark-pages <list>   Add bookmarks on launch, e.g. \"1=Cover,3=Notes\"\n\
           -h, --help                Show this help\n\n\
         Without arguments Paperlane opens its built-in sample guide."
    );
}

/// Checks GitHub Releases from the command line and writes a plain-text answer.
fn run_update_check(output: &std::path::Path) -> i32 {
    let current = updater::current_version();
    let (ok, text) = match updater::check_for_update(&current) {
        Ok(updater::CheckOutcome::UpToDate { latest }) => (
            true,
            format!("Paperlane is up to date (v{current}; newest release is v{latest}).\n"),
        ),
        Ok(updater::CheckOutcome::Available(release)) => {
            let asset = release
                .install_asset()
                .map(|asset| format!(" Automatic installer: {}.", asset.name))
                .unwrap_or_default();
            (
                true,
                format!(
                    "Update available: Paperlane v{} (you have v{current}).{asset}\nRelease page: {}\n",
                    release.version, release.html_url
                ),
            )
        }
        Err(message) => (false, format!("Update check failed: {message}\n")),
    };
    if let Err(error) = std::fs::write(output, &text) {
        eprintln!("Paperlane: couldn't write {}: {error}", output.display());
        return 1;
    }
    print!("{text}");
    if ok {
        0
    } else {
        1
    }
}

/// Parses `--bookmark-pages "1=Cover, 3=Five ways, 5"` into zero-based (page, label) pairs.
fn parse_bookmark_specs(spec: &str) -> Result<Vec<(usize, Option<String>)>, String> {
    let mut out = Vec::new();
    for part in spec.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (page_part, label_part) = match part.split_once('=') {
            Some((page, label)) => (page.trim(), Some(label.trim().to_owned())),
            None => (part, None),
        };
        let page: usize = page_part
            .parse()
            .map_err(|_| format!("--bookmark-pages: \"{page_part}\" is not a page number"))?;
        if page == 0 {
            return Err("--bookmark-pages: pages are numbered from 1".to_owned());
        }
        out.push((page - 1, label_part.filter(|l| !l.is_empty())));
    }
    Ok(out)
}

fn parse_args() -> Result<(StartupOptions, bool, Option<PathBuf>), String> {
    let mut options = StartupOptions::default();
    let mut explicit_open: Option<PathBuf> = None;
    let mut help = false;
    let mut check_updates: Option<PathBuf> = None;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        match arg.as_str() {
            "-h" | "--help" => {
                help = true;
                i += 1;
            }
            "--screenshot" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--screenshot needs a file path, for example --screenshot shots/now.png".to_owned())?;
                options.screenshot_path = Some(PathBuf::from(value));
                i += 2;
            }
            "--open" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--open needs a PDF file path".to_owned())?;
                explicit_open = Some(PathBuf::from(value));
                i += 2;
            }
            "--show-print-dialog" => {
                options.open_print_dialog = true;
                i += 1;
            }
            "--show-updates" => {
                options.open_update_dialog = true;
                i += 1;
            }
            "--check-updates" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--check-updates needs a file path for the result, for example update-check.txt".to_owned())?;
                check_updates = Some(PathBuf::from(value));
                i += 2;
            }
            "--phone" => {
                options.compact = true;
                i += 1;
            }
            "--show-pages" => {
                options.open_pages = true;
                i += 1;
            }
            "--show-bookmarks" => {
                options.show_bookmarks = true;
                i += 1;
            }
            "--search-case" => {
                options.search_case = true;
                i += 1;
            }
            "--search" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--search needs some text to look for".to_owned())?;
                options.search = Some(value.clone());
                i += 2;
            }
            "--bookmark-pages" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--bookmark-pages needs a list such as \"1=Cover,3=Notes\"".to_owned())?;
                options.bookmark_specs.extend(parse_bookmark_specs(value)?);
                i += 2;
            }
            other if other.starts_with("--search=") => {
                let value = &other["--search=".len()..];
                if value.is_empty() {
                    return Err("--search needs some text to look for".to_owned());
                }
                options.search = Some(value.to_owned());
                i += 1;
            }
            other if other.starts_with("--bookmark-pages=") => {
                let value = &other["--bookmark-pages=".len()..];
                options.bookmark_specs.extend(parse_bookmark_specs(value)?);
                i += 1;
            }
            other if other.starts_with("--screenshot=") => {
                let value = &other["--screenshot=".len()..];
                if value.is_empty() {
                    return Err("--screenshot needs a file path".to_owned());
                }
                options.screenshot_path = Some(PathBuf::from(value));
                i += 1;
            }
            other if other.starts_with("--open=") => {
                let value = &other["--open=".len()..];
                if value.is_empty() {
                    return Err("--open needs a PDF file path".to_owned());
                }
                explicit_open = Some(PathBuf::from(value));
                i += 1;
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown option: {other}"));
            }
            other => {
                explicit_open = Some(PathBuf::from(other));
                i += 1;
            }
        }
    }
    options.open_path = explicit_open;
    Ok((options, help, check_updates))
}

fn main() {
    let (mut options, help, check_updates) = match parse_args() {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("Paperlane: {message}\n");
            print_help();
            std::process::exit(2);
        }
    };
    if help {
        print_help();
        return;
    }
    if let Some(output) = check_updates {
        std::process::exit(run_update_check(&output));
    }

    let screenshot_mode = options.screenshot_path.is_some();
    // Screenshot runs stay deterministic and offline unless the Updates dialog was explicitly
    // requested; normal launches check GitHub quietly a moment after opening.
    if screenshot_mode {
        options.enable_auto_update = false;
    }
    let (size, min_size) = if options.compact {
        ([412.0, 900.0], [320.0, 480.0])
    } else {
        ([1360.0, 860.0], [1180.0, 680.0])
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Paperlane — PDF Reader")
        .with_inner_size(size)
        .with_min_inner_size(min_size)
        .with_app_id("paperlane")
        .with_icon(theme::app_icon());

    if screenshot_mode {
        // Open without stealing focus; on Windows stay behind other windows while still drawing.
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }

    let native_options = eframe::NativeOptions {
        viewport,
        centered: true,
        persist_window: !screenshot_mode,
        // Screenshot runs always start from a clean slate so a saved window size or recent
        // file list from earlier launches can't change the requested window size or picture.
        persistence_path: if screenshot_mode {
            Some(std::env::temp_dir().join("paperlane-screenshot-state.ron"))
        } else {
            None
        },
        ..Default::default()
    };

    #[cfg(target_os = "macos")]
    let native_options = {
        use winit::platform::macos::EventLoopBuilderExtMacOS;

        let mut native_options = native_options;
        native_options.event_loop_builder = Some(Box::new(|builder| {
            builder.with_activate_ignoring_other_apps(false);
        }));
        native_options
    };

    let run = eframe::run_native(
        "Paperlane",
        native_options,
        Box::new(move |cc| {
            theme::install_fonts_and_style(&cc.egui_ctx);
            let app = PaperlaneApp::new(cc, options);
            Ok(Box::new(app))
        }),
    );

    if let Err(err) = run {
        eprintln!("Paperlane could not start: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bookmark_specs_parse_pages_and_optional_labels() {
        let parsed = parse_bookmark_specs("1=Cover, 3 = Five ways to read deeply ,5").unwrap();
        assert_eq!(
            parsed,
            vec![
                (0, Some("Cover".to_owned())),
                (2, Some("Five ways to read deeply".to_owned())),
                (4, None),
            ]
        );
        assert_eq!(parse_bookmark_specs("").unwrap(), vec![]);
        assert!(parse_bookmark_specs("0=Cover").is_err());
        assert!(parse_bookmark_specs("first").is_err());
    }
}
