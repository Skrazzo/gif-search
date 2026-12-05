#![forbid(unsafe_code)]

use gif_search::app::{self, AppState, Mode};
use gif_search::cli::{self, Command};
use rune::AppSpec;

fn main() {
    #[cfg(target_os = "macos")]
    rune::prewarm_gpu();

    let command = cli::parse(rune::extra_args().iter().cloned());
    if command == Command::Version {
        println!("gif-search {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    rune::run(AppSpec::<AppState> {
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
    });
}
