#![deny(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

use gif_search::app::{self, AppState, Mode};
use gif_search::cli::{self, Command};
use rune::AppSpec;

/// Height of the draggable band across the top of the existing header.
#[cfg(any(windows, target_os = "macos"))]
const TITLEBAR_HEIGHT: f32 = 28.0;

fn main() {
    #[cfg(target_os = "macos")]
    rune::prewarm_gpu();

    let command = cli::parse(rune::extra_args().iter().cloned());
    if command == Command::Version {
        println!("gif-search {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    let spec = AppSpec::<AppState> {
        scenes: &[
            ("home", |state: &mut AppState| state.mode = Mode::Home),
            ("import", |state: &mut AppState| state.open_import()),
        ],
        on_key: Some(app::on_key),
        poll: Some(app::poll),
        setup: Some(app::setup),
        ..AppSpec::new(
            "gif-search",
            app::WINDOW_SIZE,
            app::boot_from_args,
            app::view,
        )
    };

    let app = rune::App::new(spec);
    #[cfg(any(windows, target_os = "macos"))]
    let app = app.titlebar(rune::Titlebar::new(TITLEBAR_HEIGHT).controls(false));

    #[cfg(windows)]
    rune::run_windows(move |displays| {
        let options = windows_startup_options(displays, pointer_position());
        [rune::WindowSpec::from_app(
            "gif-search",
            app.window_options(options),
        )]
    });
    #[cfg(not(windows))]
    app.run();
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn pointer_position() -> Option<(i32, i32)> {
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};

    let mut point = POINT::default();
    // SAFETY: point is a writable POINT for the duration of this call.
    (unsafe { GetCursorPos(&mut point) } != 0).then_some((point.x, point.y))
}

#[cfg(windows)]
fn windows_startup_options(
    displays: &[rune::Display],
    pointer: Option<(i32, i32)>,
) -> rune::WindowOptions {
    let display = pointer
        .and_then(|(x, y)| {
            displays.iter().find(|display| {
                let [left, top, width, height] = display.native_bounds();
                let (x, y) = (f64::from(x), f64::from(y));
                x >= left && x < left + width && y >= top && y < top + height
            })
        })
        .or_else(|| displays.iter().find(|display| display.primary))
        .or_else(|| displays.first());
    let Some(display) = display else {
        return rune::WindowOptions::default();
    };
    center_on_display(display.scale, display.work_area())
}

/// Centers the default window size (scaled) in an explicit work area, so tests can
/// use a taskbar-inset area instead of full display bounds.
#[cfg(any(windows, test))]
fn center_on_display(
    scale: f64,
    ((x, y), (work_width, work_height)): ((i32, i32), (u32, u32)),
) -> rune::WindowOptions {
    let (width, height) = app::WINDOW_SIZE;
    let width = ((f64::from(width) * scale).round() as u32).clamp(1, work_width.max(1));
    let height = ((f64::from(height) * scale).round() as u32).clamp(1, work_height.max(1));

    rune::WindowOptions {
        position: Some((
            x + (work_width.saturating_sub(width) / 2) as i32,
            y + (work_height.saturating_sub(height) / 2) as i32,
        )),
        physical_size: Some((width, height)),
        ..Default::default()
    }
}

#[cfg(all(test, windows))]
#[test]
fn the_window_centers_on_the_scaled_monitor_left_of_the_primary() {
    let displays = [
        rune::Display {
            id: None,
            name: None,
            position: (0, 0),
            size: (1920, 1080),
            scale: 1.0,
            primary: true,
        },
        rune::Display {
            id: None,
            name: None,
            position: (-2560, -180),
            size: (2560, 1440),
            scale: 1.5,
            primary: false,
        },
    ];

    let options = windows_startup_options(&displays, Some((-10, 0)));
    let (width, height) = app::WINDOW_SIZE;
    let (width, height) = ((width * 1.5) as u32, (height * 1.5) as u32);
    assert_eq!(options.physical_size, Some((width, height)));
    assert_eq!(
        options.position,
        Some((
            -2560 + (2560 - width as i32) / 2,
            -180 + (1440 - height as i32) / 2
        ))
    );
}

#[cfg(test)]
#[test]
fn centering_uses_the_work_area_not_full_display_bounds() {
    // A 40px taskbar at the bottom: the work area is shorter than the display.
    let options = center_on_display(1.5, ((-2560, -180), (2560, 1400)));
    let (width, height) = app::WINDOW_SIZE;
    let (width, height) = ((width * 1.5) as u32, (height * 1.5) as u32);
    assert_eq!(options.physical_size, Some((width, height)));
    assert_eq!(
        options.position,
        Some((
            -2560 + (2560 - width as i32) / 2,
            -180 + (1400 - height as i32) / 2
        ))
    );
    // Full display bounds would sit 20px lower: the inset height must matter.
    assert_ne!(
        options.position,
        Some((
            -2560 + (2560 - width as i32) / 2,
            -180 + (1440 - height as i32) / 2
        ))
    );
}
