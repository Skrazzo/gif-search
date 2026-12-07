//! Property tests: invariants the code relies on without stating them, checked over generated
//! inputs. Pure private helpers have theirs beside the code (`#[cfg(test)]` in `src/`).

mod common;

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use gif_search::app::{self, AppState, Mode};
use gif_search::config::{Config, MAX_PER_PAGE, MIN_PER_PAGE};
use gif_search::keybinds::{Combo, ComboKey, Platform};
use gif_search::klipy::{GifResult, HttpSource, Page};
use gif_search::library::{self, Kind, Library, MANIFEST_NAME, Source};
use gif_search::ui::grid;
use percent_encoding::percent_decode_str;
use proptest::prelude::*;
use rune::{Key, KeyEvent, Mods, Tx};

/// Names that collide after `safe_stem`, escape attempts, unicode, and over-long names.
fn name() -> impl Strategy<Value = String> {
    prop_oneof![
        "[ab./_ -]{0,5}",
        "\\PC{0,12}",
        "[a-z]{250,260}",
        Just("..".to_string()),
        Just("/etc/passwd".to_string()),
    ]
}

#[derive(Clone, Debug)]
enum Op {
    Add {
        id: String,
        kind: Kind,
        import: bool,
    },
    Rename {
        pick: usize,
        name: String,
    },
    Delete {
        pick: usize,
    },
    Bump {
        pick: usize,
    },
    Reopen,
}

fn op() -> impl Strategy<Value = Op> {
    let kind = prop_oneof![Just(Kind::Gif), Just(Kind::Webp)];
    prop_oneof![
        3 => (name(), kind, any::<bool>()).prop_map(|(id, kind, import)| Op::Add { id, kind, import }),
        2 => (any::<usize>(), name()).prop_map(|(pick, name)| Op::Rename { pick, name }),
        1 => any::<usize>().prop_map(|pick| Op::Delete { pick }),
        1 => any::<usize>().prop_map(|pick| Op::Bump { pick }),
        1 => Just(Op::Reopen),
    ]
}

/// Every library invariant, checked against the directory and a model of the bytes each entry
/// must hold in recency order.
fn check(library: &mut Library, model: &[(String, Kind, Vec<u8>)]) {
    let entries = library.entries().to_vec();
    let keys: HashSet<_> = entries
        .iter()
        .map(|e| (e.id.clone(), e.kind.extension()))
        .collect();
    assert_eq!(
        keys.len(),
        entries.len(),
        "(id, kind) is unique: {entries:#?}"
    );
    let files: HashSet<_> = entries.iter().map(|e| e.file.clone()).collect();
    assert_eq!(files.len(), entries.len(), "file names are unique");

    for entry in &entries {
        let file = Path::new(&entry.file);
        assert_eq!(
            file.file_name().and_then(|n| n.to_str()),
            Some(entry.file.as_str())
        );
        assert!(!entry.file.starts_with('.'), "{:?} is hidden", entry.file);
        assert_eq!(
            file.extension().and_then(|e| e.to_str()),
            Some(entry.kind.extension())
        );
    }

    let on_disk: HashSet<String> = fs::read_dir(library.dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|name| name != MANIFEST_NAME)
        .collect();
    assert_eq!(
        on_disk, files,
        "the directory holds exactly the entries' files"
    );

    let bytes: Vec<_> = entries
        .iter()
        .map(|e| (e.id.clone(), e.kind, fs::read(library.path_for(e)).unwrap()))
        .collect();
    assert_eq!(
        bytes, model,
        "each entry keeps its own bytes, in recency order"
    );

    let reopened = Library::open(library.dir()).unwrap();
    assert_eq!(
        reopened.entries(),
        entries.as_slice(),
        "the manifest on disk matches"
    );
    assert!(library.scan().unwrap().is_empty(), "no orphan media files");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Any sequence of add / rename / delete / bump / reopen keeps the library consistent,
    /// never loses or swaps bytes, and never writes outside its directory.
    #[test]
    fn library_operations_keep_every_invariant(ops in prop::collection::vec(op(), 1..25)) {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("library");
        let mut library = Library::open(&dir).unwrap();
        let mut model: Vec<(String, Kind, Vec<u8>)> = Vec::new();

        for (step, op) in ops.into_iter().enumerate() {
            match op {
                Op::Add { id, kind, import } => {
                    let bytes = format!("bytes {step}").into_bytes();
                    let source = if import { Source::Import } else { Source::Remote };
                    if let Ok(entry) = library.add_bytes(&id, &id, kind, 0, 0, source, 0, false, &bytes) {
                        match model.iter().position(|(i, k, _)| *i == entry.id && *k == kind) {
                            Some(index) => {
                                let existing = model.remove(index);
                                model.insert(0, existing);
                            }
                            None => model.insert(0, (entry.id, kind, bytes)),
                        }
                    }
                }
                Op::Rename { pick, name } if !model.is_empty() => {
                    let index = pick % model.len();
                    let (id, kind, _) = model[index].clone();
                    if let Ok(entry) = library.rename(&id, kind, &name) {
                        model[index].0 = entry.id;
                    }
                }
                Op::Delete { pick } if !model.is_empty() => {
                    let index = pick % model.len();
                    let (id, kind, _) = model[index].clone();
                    if library.delete(&id, kind).unwrap() {
                        model.remove(index);
                    }
                }
                Op::Bump { pick } if !model.is_empty() => {
                    let index = pick % model.len();
                    let (id, kind, _) = model[index].clone();
                    if library.bump(&id, kind).unwrap() {
                        let entry = model.remove(index);
                        model.insert(0, entry);
                    }
                }
                Op::Reopen => library = Library::open(&dir).unwrap(),
                _ => {}
            }
            check(&mut library, &model);
        }
        let outside: Vec<_> = fs::read_dir(root.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        prop_assert_eq!(outside, vec![std::ffi::OsString::from("library")]);
    }

    /// The clipboard's `text/uri-list` line: one line, and it decodes back to the exact path.
    /// Drive-prefixed paths (`A:`) take the Windows `file_url` branch covered by
    /// `windows_file_urls_support_drive_and_network_paths`; skip them here.
    #[test]
    fn file_urls_are_one_line_and_decode_to_the_path(name in "\\PC{1,20}|[\\n\\r\\t #?%&;$\"'<>`{}]{1,8}") {
        let path = Path::new("/library").join(&name);
        prop_assume!(!matches!(
            path.components().next(),
            Some(std::path::Component::Prefix(_))
        ));
        let url = library::file_url(&path);
        prop_assert!(!url.chars().any(|c| c.is_control() || c.is_whitespace()), "{url:?}");
        let decoded = percent_decode_str(url.strip_prefix("file://").unwrap()).decode_utf8().unwrap().into_owned();
        prop_assert_eq!(decoded.as_str(), path.to_str().unwrap());
    }

    /// A manifest that is not valid JSON is an error and is never rewritten.
    #[test]
    fn a_corrupt_manifest_is_refused_and_left_untouched(junk in prop::collection::vec(any::<u8>(), 0..64)) {
        prop_assume!(serde_json::from_slice::<library::Manifest>(&junk).is_err());
        let dir = tempfile::tempdir().unwrap();
        let manifest = dir.path().join(MANIFEST_NAME);
        fs::write(&manifest, &junk).unwrap();
        prop_assert!(Library::open(dir.path()).is_err());
        prop_assert_eq!(fs::read(&manifest).unwrap(), junk);
    }

    /// Loading a config either fails without touching the file, or seeds it once: the second load
    /// returns the same config, writes nothing, and `per_page` is always in range.
    #[test]
    fn config_loading_is_safe_and_reaches_a_fixed_point(
        per_page in prop_oneof![any::<i64>().prop_map(|n| n.to_string()), Just("\"x\"".into()), Just("1.5".into())],
        colour in "#[0-9a-fA-F]{6}|#[0-9a-z]{0,7}|[a-z]{0,3}",
        binding in "(ctrl\\+|shift\\+|alt\\+|cmd\\+){0,2}([a-z/]|enter|esc|left)|\\PC{0,4}",
        junk in prop_oneof![Just(String::new()), "\\PC{0,30}"],
    ) {
        let text = format!(
            "per_page = {per_page}\n[colors]\naccent = \"{colour}\"\n[keybinds]\nquit = \"{}\"\n{junk}\n",
            binding.replace('\\', "\\\\").replace('"', "\\\"")
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, &text).unwrap();
        let env = |_: &str| None;
        match Config::load_with_env(&path, &env) {
            Err(_) => prop_assert_eq!(fs::read_to_string(&path).unwrap(), text),
            Ok(first) => {
                prop_assert!((MIN_PER_PAGE..=MAX_PER_PAGE).contains(&first.per_page));
                let seeded = fs::read_to_string(&path).unwrap();
                let second = Config::load_with_env(&path, &env).unwrap();
                prop_assert_eq!(second, first);
                prop_assert_eq!(fs::read_to_string(&path).unwrap(), seeded);
            }
        }
    }

    /// `Combo::parse` never panics, and whatever it accepts is lowercase for ASCII letters.
    #[test]
    fn combo_parsing_never_panics(raw in "\\PC{0,12}|((ctrl|shift|alt|cmd|\\PC{0,3})\\+){0,3}\\PC{0,3}") {
        if let Ok(Combo { key: ComboKey::Text(c), .. }) = Combo::parse(&raw) {
            prop_assert!(!c.is_ascii_uppercase());
        }
    }

    /// The search URL carries the query and key exactly once each, recoverable by decoding.
    #[test]
    fn the_search_url_round_trips_query_and_key(query in "\\PC{0,20}", key in "\\PC{1,20}") {
        let url = HttpSource::new(key.clone()).request_url(&query, 2, 24);
        prop_assert!(!url.chars().any(|c| c.is_whitespace() || c.is_control()));
        let (_, params) = url.split_once('?').unwrap();
        let q = params.split('&').find_map(|p| p.strip_prefix("q=")).unwrap();
        let decoded = percent_decode_str(q).decode_utf8().unwrap().into_owned();
        prop_assert_eq!(decoded, query);
        prop_assert_eq!(params.split('&').count(), 3, "the query cannot inject parameters");
    }
}

/// The characters that matter for combos: letters, a symbol, space, and the glyphs the Mac
/// hints use for named keys and modifiers.
const CHARS: [char; 14] = [
    'x', 'd', '/', ' ', '←', '→', '↑', '↓', '↵', '⎋', '⌃', '⌥', '⇧', '⌘',
];
const NAMED: [ComboKey; 6] = [
    ComboKey::Enter,
    ComboKey::Escape,
    ComboKey::Left,
    ComboKey::Right,
    ComboKey::Up,
    ComboKey::Down,
];

/// Every modifier set, as `[ctrl, cmd, shift, alt]`.
fn modifier_sets() -> impl Iterator<Item = [bool; 4]> {
    (0..16u8).map(|bits| [0, 1, 2, 3].map(|bit| bits & (1 << bit) != 0))
}

/// Every combo a config can hold over [`CHARS`] and the named keys, with every modifier set.
fn all_combos() -> Vec<Combo> {
    let keys = CHARS
        .into_iter()
        .filter_map(|c| Combo::parse(&c.to_string()).ok().map(|combo| combo.key))
        .chain(NAMED);
    keys.flat_map(|key| {
        modifier_sets().map(move |[ctrl, cmd, shift, alt]| Combo {
            ctrl,
            cmd,
            shift,
            alt,
            key,
        })
    })
    .collect()
}

/// Every key event over the same keys, typed lower- and uppercase and as a command.
fn all_events() -> Vec<KeyEvent> {
    let keys: Vec<Key> = CHARS
        .iter()
        .flat_map(|c| {
            [
                Key::Text(c.to_string()),
                Key::Text(c.to_ascii_uppercase().to_string()),
                Key::Command(*c),
            ]
        })
        .chain([
            Key::Enter,
            Key::Escape,
            Key::Left,
            Key::Right,
            Key::Up,
            Key::Down,
        ])
        .collect();
    keys.iter()
        .flat_map(|key| {
            modifier_sets().map(move |[ctrl, cmd, shift, alt]| KeyEvent {
                key: key.clone(),
                mods: Mods {
                    ctrl,
                    cmd,
                    shift,
                    alt,
                    ..Mods::default()
                },
            })
        })
        .collect()
}

/// Two different bindings never fire on the same key event, on either platform. The duplicate
/// check compares combos, so this is what makes it sufficient. Exhaustive over the domain above.
#[test]
fn distinct_combos_never_match_the_same_event() {
    let combos = all_combos();
    for platform in [Platform::Linux, Platform::Mac] {
        for event in all_events() {
            let matching: Vec<_> = combos
                .iter()
                .filter(|c| c.matches_on(&event, platform))
                .collect();
            assert!(
                matching.len() <= 1,
                "{platform:?}: {event:?} fires {matching:?}"
            );
        }
    }
}

/// Footer hints and the duplicate-binding error name a combo by its rendered form, so two
/// different combos must render differently. Exhaustive over the domain above.
#[test]
fn distinct_combos_render_differently() {
    for platform in [Platform::Linux, Platform::Mac] {
        let mut seen = std::collections::HashMap::new();
        for combo in all_combos() {
            if let Some(other) = seen.insert(combo.render_on(platform), combo.clone()) {
                panic!(
                    "{platform:?}: {other:?} and {combo:?} both render {:?}",
                    combo.render_on(platform)
                );
            }
        }
    }
}

proptest! {
    /// Rune keys cells by `grid::cell_key`, so a grid must never hold two cells with one key, even
    /// when Klipy repeats an id within a page or across pages.
    #[test]
    fn search_pages_never_show_two_cells_with_one_key(
        pages in prop::collection::vec(prop::collection::vec("[a-d]", 0..6), 1..5),
    ) {
        let mut state = AppState { mode: Mode::Search, ..AppState::default() };
        for (index, ids) in pages.iter().enumerate() {
            let items = ids
                .iter()
                .map(|id| GifResult { id: id.clone(), title: id.clone(), ..GifResult::default() })
                .collect();
            let page = Page { items, has_next: true };
            app::apply_page(&mut state, 0, index as u32 + 1, Ok(page), 0.0, &mut Tx::default());
        }
        let keys: Vec<String> = state.items.iter().map(grid::cell_key).collect();
        let unique: HashSet<&String> = keys.iter().collect();
        prop_assert_eq!(unique.len(), keys.len(), "{:?}", keys);
    }

    /// Library variants of one id get distinct keys, and no two library entries share one.
    #[test]
    fn library_cell_keys_are_unique(entries in prop::collection::vec(("\\PC{0,6}|[a-]{0,6}(-gif|-webp)?", any::<bool>()), 0..12)) {
        let mut seen = HashSet::new();
        let mut keys = HashSet::new();
        for (id, gif) in entries {
            let kind = if gif { Kind::Gif } else { Kind::Webp };
            if seen.insert((id.clone(), kind.extension())) {
                let item = GifResult { id, kind: Some(kind), ..GifResult::default() };
                prop_assert!(keys.insert(grid::cell_key(&item)), "{:?}", item);
            }
        }
    }
}

mod ui_fuzz {
    use std::collections::HashSet;
    use std::fs;
    use std::path::Path;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::time::Duration;

    use gif_search::app::{self, AppState, StartOptions, view};
    use gif_search::clipboard::{Clipboard, ClipboardError};
    use gif_search::command::{CommandError, CommandRunner};
    use gif_search::keybinds::Action;
    use gif_search::klipy::{GifResult, GifSource, KlipyError, Media, Page};
    use gif_search::library::{Library, MANIFEST_NAME};
    use proptest::prelude::*;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    use super::common::{self, fixture};

    struct Source;
    impl GifSource for Source {
        fn search(&self, query: &str, _page: u32, _per_page: u32) -> Result<Page, KlipyError> {
            let items = query
                .chars()
                .map(|c| {
                    let media = Media {
                        url: format!("https://x/{c}.gif"),
                        ..Media::default()
                    };
                    GifResult {
                        id: c.to_string(),
                        title: c.to_string(),
                        thumb: media.clone(),
                        copy: media,
                        ..GifResult::default()
                    }
                })
                .collect();
            Ok(Page {
                items,
                has_next: true,
            })
        }
        fn download(&self, _url: &str) -> Result<Vec<u8>, KlipyError> {
            Ok(fs::read(fixture("square.gif")).unwrap())
        }
    }

    struct NoMagick;
    impl CommandRunner for NoMagick {
        fn run(
            &self,
            program: &str,
            _: &[String],
            _: &[u8],
            _: Duration,
        ) -> Result<(), CommandError> {
            Err(CommandError::NotFound {
                program: program.to_string(),
            })
        }
    }

    struct NoClipboard;
    impl Clipboard for NoClipboard {
        fn copy_file(&self, _: &Path) -> Result<(), ClipboardError> {
            Err(ClipboardError::Missing {
                tool: "wl-copy".into(),
            })
        }
    }

    #[derive(Clone, Debug)]
    enum Step {
        Press(Action),
        Type(String),
        Escape,
        Enter,
        Frames(u8),
    }

    fn step() -> impl Strategy<Value = Step> {
        prop_oneof![
            4 => prop::sample::select(Action::ALL.to_vec()).prop_map(Step::Press),
            2 => "[ab ]{1,3}".prop_map(Step::Type),
            1 => Just(Step::Escape),
            1 => Just(Step::Enter),
            1 => (1u8..90).prop_map(Step::Frames),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        /// Any sequence of bindings, typing, Enter, Escape and waiting never panics, keeps the
        /// selection on the grid, and keeps the library directory and manifest in step.
        #[test]
        fn random_keyboard_sessions_keep_the_app_consistent(steps in prop::collection::vec(step(), 1..40)) {
            let dir = tempfile::tempdir().unwrap();
            let library_dir = dir.path().join("library");
            fs::create_dir_all(&library_dir).unwrap();
            for name in ["a.gif", "b.gif", "ab.webp"] {
                let fixture_name = if name.ends_with(".webp") { "still.webp" } else { "square.gif" };
                fs::copy(fixture(fixture_name), library_dir.join(name)).unwrap();
            }
            let config = dir.path().join("config.toml");
            fs::write(&config, "api_key = \"test-key\"\n").unwrap();
            let home = dir.path().to_string_lossy().into_owned();
            let env = move |name: &str| (name == "HOME").then(|| home.clone());
            let requirements = common::requirements();
            let mut state = app::start(StartOptions {
                config_path: &config,
                display_height: None,
                env: &env,
                requirements: &requirements,
                command: gif_search::cli::Command::Home,
                source: Some(Rc::new(Source)),
                library: Some(Library::open(&library_dir).unwrap()),
                clipboard: Some(Rc::new(NoClipboard)),
                runner: Some(Arc::new(NoMagick)),
                copy_once_dir: Some(dir.path().join("once")),
                clock: Some(Rc::new(|| 0)),
            });
            app::setup(&mut state, Arc::new(|| {}));
            let mut rt: Runtime<AppState> = Runtime::new(state, view, app::WINDOW_SIZE, Env::new(true, 2.0));
            rt.on_key = Some(app::on_key);
            rt.poll = Some(app::poll);
            rt.frame(0.0);

            for step in steps {
                match step {
                    Step::Press(action) => common::press(&mut rt, action, 0),
                    Step::Type(text) => rt.key(KeyEvent { key: Key::Text(text), mods: Mods::default() }),
                    Step::Escape => rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() }),
                    Step::Enter => rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() }),
                    Step::Frames(n) => (0..n).for_each(|_| {
                        rt.frame(1.0 / 60.0);
                    }),
                }
                rt.frame(1.0 / 60.0);
                rt.frame(1.0 / 60.0);

                let state = &rt.state;
                let visible = state.visible_items().len();
                prop_assert!(state.selected < visible.max(1), "selected {} of {visible}", state.selected);
                if let Some(library) = &state.library {
                    let files: HashSet<String> = library.entries().iter().map(|e| e.file.clone()).collect();
                    let on_disk: HashSet<String> = fs::read_dir(&library_dir)
                        .unwrap()
                        .map(|e| e.unwrap().file_name().into_string().unwrap())
                        .filter(|name| name != MANIFEST_NAME)
                        .collect();
                    prop_assert_eq!(&on_disk, &files);
                    let reopened = Library::open(&library_dir).unwrap();
                    prop_assert_eq!(reopened.entries(), library.entries());
                }
            }
        }
    }
}

#[cfg(windows)]
#[test]
fn windows_file_urls_support_drive_and_network_paths() {
    assert_eq!(
        library::file_url(Path::new(r"C:\My Gifs\a #1.gif")),
        "file:///C:/My%20Gifs/a%20%231.gif"
    );
    assert_eq!(
        library::file_url(Path::new(r"\\?\UNC\server\share\two gifs.gif")),
        "file://server/share/two%20gifs.gif"
    );
}
