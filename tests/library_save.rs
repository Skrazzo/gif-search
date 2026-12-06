//! GIF save pipeline: copy-tier fetch, threshold compression and failure fallbacks.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gif_search::command::{CommandError, CommandRunner};
use gif_search::imaging::MAGICK_TIMEOUT;
use gif_search::klipy::{GifResult, GifSource, KlipyError, Media, Page};
use gif_search::library::{
    COMPRESS_COLORS, COMPRESS_FUZZ, COMPRESS_MAX_WIDTH, Kind, Library, MAX_GIF_BYTES,
    STRONG_COMPRESS_ABOVE_BYTES, STRONG_COMPRESS_COLORS, STRONG_COMPRESS_FUZZ,
    STRONG_COMPRESS_MAX_WIDTH, Source, save_gif,
};

#[derive(Clone)]
enum Action {
    Write(Vec<u8>),
    Fail(CommandError),
}

struct TestRunner {
    calls: RefCell<Vec<(String, Vec<String>)>>,
    /// The timeout each call was given, in call order.
    timeouts: RefCell<Vec<Duration>>,
    /// One action per call; the last one repeats.
    actions: RefCell<VecDeque<Action>>,
}

impl TestRunner {
    fn new(action: Action) -> Rc<Self> {
        Self::sequence(vec![action])
    }

    fn sequence(actions: Vec<Action>) -> Rc<Self> {
        Rc::new(Self {
            calls: RefCell::new(Vec::new()),
            timeouts: RefCell::new(Vec::new()),
            actions: RefCell::new(actions.into()),
        })
    }

    fn calls(&self) -> Vec<(String, Vec<String>)> {
        self.calls.borrow().clone()
    }
}

impl CommandRunner for TestRunner {
    fn run(
        &self,
        program: &str,
        args: &[String],
        _stdin: &[u8],
        timeout: Duration,
    ) -> Result<(), CommandError> {
        self.timeouts.borrow_mut().push(timeout);
        self.calls
            .borrow_mut()
            .push((program.to_string(), args.to_vec()));
        let mut actions = self.actions.borrow_mut();
        let action = if actions.len() > 1 {
            actions.pop_front().unwrap()
        } else {
            actions[0].clone()
        };
        match action {
            Action::Write(bytes) => {
                let output = args.last().expect("output argument");
                fs::write(output, bytes).unwrap();
                Ok(())
            }
            Action::Fail(error) => Err(error),
        }
    }
}

struct FakeSource {
    downloads: RefCell<Vec<String>>,
    response: RefCell<Result<Vec<u8>, KlipyError>>,
}

impl FakeSource {
    fn new(bytes: Vec<u8>) -> Self {
        Self {
            downloads: RefCell::new(Vec::new()),
            response: RefCell::new(Ok(bytes)),
        }
    }

    fn failing(error: KlipyError) -> Self {
        Self {
            downloads: RefCell::new(Vec::new()),
            response: RefCell::new(Err(error)),
        }
    }
}

impl GifSource for FakeSource {
    fn search(&self, _query: &str, _page: u32, _per_page: u32) -> Result<Page, KlipyError> {
        Ok(Page::default())
    }

    fn download(&self, url: &str) -> Result<Vec<u8>, KlipyError> {
        self.downloads.borrow_mut().push(url.to_string());
        self.response.borrow().clone()
    }
}

fn result_at(id: &str, url: &str) -> GifResult {
    GifResult {
        id: id.to_string(),
        title: format!("Title {id}"),
        copy: Media {
            url: url.to_string(),
            width: 320,
            height: 200,
            ..Default::default()
        },
        ..GifResult::default()
    }
}

fn library() -> (tempfile::TempDir, Library) {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    (dir, library)
}

fn saved_bytes(library: &Library, id: &str) -> Vec<u8> {
    let entry = library.find(id, Kind::Gif).expect("entry exists");
    fs::read(library.path_for(entry)).unwrap()
}

/// The stored entry's `compression_failed`, read back from disk.
fn failed_flag(library: &Library, id: &str) -> bool {
    Library::open(library.dir())
        .unwrap()
        .find(id, Kind::Gif)
        .expect("entry exists")
        .compression_failed
}

fn no_temp_files(library: &Library) {
    for entry in fs::read_dir(library.dir()).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(
            !name.starts_with('.') && !name.ends_with(".tmp"),
            "temp file left behind: {name}"
        );
    }
}

#[test]
fn the_copy_tier_is_fetched_and_a_small_file_is_stored_verbatim() {
    let (_dir, mut library) = library();
    let bytes = b"small gif bytes".to_vec();
    let source = FakeSource::new(bytes.clone());
    let runner = TestRunner::new(Action::Write(Vec::new()));
    let result = result_at("small", "https://example.test/md.gif");

    let entry = save_gif(&mut library, &source, &result, runner.as_ref(), 1).unwrap();

    assert_eq!(*source.downloads.borrow(), ["https://example.test/md.gif"]);
    assert_eq!(saved_bytes(&library, "small"), bytes);
    assert!(runner.calls().is_empty(), "small files skip magick");
    assert!(!failed_flag(&library, "small"));
    assert_eq!(entry.kind, Kind::Gif);
    assert_eq!(entry.source, Source::Remote);
    assert_eq!((entry.width, entry.height), (320, 200));
}

#[test]
fn a_large_file_runs_the_documented_magick_command_once() {
    let (_dir, mut library) = library();
    let original = vec![b'x'; MAX_GIF_BYTES as usize + 1];
    let source = FakeSource::new(original);
    let runner = TestRunner::new(Action::Write(b"compressed".to_vec()));
    let result = result_at("large", "https://example.test/md.gif");

    save_gif(&mut library, &source, &result, runner.as_ref(), 1).unwrap();

    let calls = runner.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "magick");
    let args = &calls[0].1;
    assert_eq!(args[1], "-coalesce");
    assert_eq!(args[2], "-resize");
    assert_eq!(args[3], format!("{COMPRESS_MAX_WIDTH}x>"));
    assert_eq!(args[4], "-dither");
    assert_eq!(args[5], "None");
    assert_eq!(args[6], "-colors");
    assert_eq!(args[7], COMPRESS_COLORS.to_string());
    assert_eq!(args[8], "-fuzz");
    assert_eq!(args[9], format!("{COMPRESS_FUZZ}%"));
    assert_eq!(args[10], "-layers");
    assert_eq!(args[11], "Optimize");
    assert_eq!(Path::new(&args[0]).parent(), Some(library.dir()));
    assert_eq!(
        Path::new(args.last().unwrap()).parent(),
        Some(library.dir())
    );
    assert_eq!(saved_bytes(&library, "large"), b"compressed");
    assert!(!failed_flag(&library, "large"));
}

#[test]
fn compression_failure_keeps_the_original_and_still_saves() {
    let (_dir, mut library) = library();
    let original = vec![b'o'; MAX_GIF_BYTES as usize + 1];
    let source = FakeSource::new(original.clone());
    let runner = TestRunner::new(Action::Fail(CommandError::Failed {
        program: "magick".to_string(),
        status: 1,
        stderr: "no decode delegate".to_string(),
    }));
    let result = result_at("failed", "https://example.test/md.gif");

    let entry = save_gif(&mut library, &source, &result, runner.as_ref(), 1).unwrap();

    assert_eq!(saved_bytes(&library, "failed"), original);
    assert_eq!(entry.id, "failed");
    assert!(entry.compression_failed);
    assert!(failed_flag(&library, "failed"));
    assert_eq!(
        runner.calls().len(),
        1,
        "under the strong threshold: no second pass"
    );
    no_temp_files(&library);
}

#[test]
fn a_larger_or_empty_output_keeps_the_original() {
    for (id, action) in [
        (
            "larger",
            Action::Write(vec![b'l'; MAX_GIF_BYTES as usize + 10]),
        ),
        ("empty", Action::Write(Vec::new())),
    ] {
        let (_dir, mut library) = library();
        let original = vec![b'o'; MAX_GIF_BYTES as usize + 1];
        let source = FakeSource::new(original.clone());
        let runner = TestRunner::new(action);
        let result = result_at(id, "https://example.test/md.gif");

        save_gif(&mut library, &source, &result, runner.as_ref(), 1).unwrap();

        assert_eq!(saved_bytes(&library, id), original, "{id}");
        assert!(failed_flag(&library, id), "{id}");
        no_temp_files(&library);
    }
}

#[test]
fn a_timeout_keeps_the_original() {
    let (_dir, mut library) = library();
    let original = vec![b't'; MAX_GIF_BYTES as usize + 1];
    let source = FakeSource::new(original.clone());
    let runner = TestRunner::new(Action::Fail(CommandError::Timeout {
        program: "magick".to_string(),
        timeout: Duration::from_secs(1),
    }));
    let result = result_at("timeout", "https://example.test/md.gif");

    save_gif(&mut library, &source, &result, runner.as_ref(), 1).unwrap();

    assert_eq!(saved_bytes(&library, "timeout"), original);
    assert!(failed_flag(&library, "timeout"));
    no_temp_files(&library);
}

const BIG_ORIGINAL: usize = STRONG_COMPRESS_ABOVE_BYTES as usize + 100;

/// Saves a [`BIG_ORIGINAL`]-byte GIF whose first pass does `first` and whose later passes do
/// `second`; returns the stored bytes, the magick calls and the stored `compression_failed`.
fn save_big(first: Action, second: Action) -> (Vec<u8>, Vec<(String, Vec<String>)>, bool) {
    let (_dir, mut library) = library();
    let source = FakeSource::new(vec![b'o'; BIG_ORIGINAL]);
    let runner = TestRunner::sequence(vec![first, second]);

    save_gif(
        &mut library,
        &source,
        &result_at("big", "https://example.test/big.gif"),
        runner.as_ref(),
        1,
    )
    .unwrap();

    no_temp_files(&library);
    (
        saved_bytes(&library, "big"),
        runner.calls(),
        failed_flag(&library, "big"),
    )
}

/// [`save_big`] with a first pass that writes `first_len` bytes.
fn save_with_two_passes(first_len: usize, second: Action) -> (Vec<u8>, Vec<(String, Vec<String>)>) {
    let (saved, calls, failed) = save_big(Action::Write(vec![b'f'; first_len]), second);
    assert!(!failed, "the first pass beat the original");
    (saved, calls)
}

fn magick_error() -> CommandError {
    CommandError::Failed {
        program: "magick".to_string(),
        status: 1,
        stderr: "boom".to_string(),
    }
}

fn magick_timeout() -> CommandError {
    CommandError::Timeout {
        program: "magick".to_string(),
        timeout: Duration::from_secs(1),
    }
}

/// First-pass outcomes that do not beat a [`BIG_ORIGINAL`]: larger, equal, empty, error, timeout.
fn failed_first_passes() -> [(&'static str, Action); 5] {
    [
        ("larger", Action::Write(vec![b'l'; BIG_ORIGINAL + 1])),
        ("equal", Action::Write(vec![b'e'; BIG_ORIGINAL])),
        ("empty", Action::Write(Vec::new())),
        ("error", Action::Fail(magick_error())),
        ("timeout", Action::Fail(magick_timeout())),
    ]
}

#[test]
fn a_failed_first_pass_on_a_gif_over_the_strong_threshold_runs_the_strong_pass_from_the_original() {
    for (case, first) in failed_first_passes() {
        let (saved, calls, failed) = save_big(first, Action::Write(b"strong".to_vec()));

        assert_eq!(saved, b"strong", "{case}");
        assert!(!failed, "{case}: the strong pass beat the original");
        assert_eq!(calls.len(), 2, "{case}");
        let (first, second) = (&calls[0].1, &calls[1].1);
        assert_eq!(
            second[0], first[0],
            "{case}: the strong pass reads the original"
        );
        assert_eq!(
            second[3],
            format!("{STRONG_COMPRESS_MAX_WIDTH}x>"),
            "{case}"
        );
        assert_eq!(second[7], STRONG_COMPRESS_COLORS.to_string(), "{case}");
        assert_eq!(second[9], format!("{STRONG_COMPRESS_FUZZ}%"), "{case}");
    }
}

#[test]
fn when_neither_pass_beats_the_original_it_is_kept_and_flagged() {
    for (case, first) in failed_first_passes() {
        for (second_case, second) in [
            ("larger", Action::Write(vec![b's'; BIG_ORIGINAL + 1])),
            ("equal", Action::Write(vec![b's'; BIG_ORIGINAL])),
            ("empty", Action::Write(Vec::new())),
            ("error", Action::Fail(magick_error())),
            ("timeout", Action::Fail(magick_timeout())),
        ] {
            let (saved, calls, failed) = save_big(first.clone(), second);

            assert_eq!(saved, vec![b'o'; BIG_ORIGINAL], "{case}/{second_case}");
            assert!(failed, "{case}/{second_case}");
            assert_eq!(calls.len(), 2, "{case}/{second_case}");
        }
    }
}

const OVER_STRONG: usize = STRONG_COMPRESS_ABOVE_BYTES as usize + 1;

#[test]
fn a_first_pass_still_too_big_is_redone_from_the_original_with_stronger_settings() {
    let (saved, calls) = save_with_two_passes(OVER_STRONG, Action::Write(b"strong".to_vec()));

    assert_eq!(saved, b"strong");
    assert_eq!(calls.len(), 2);
    let (first, second) = (&calls[0].1, &calls[1].1);
    assert_eq!(
        second[0], first[0],
        "the second pass reads the original input"
    );
    assert_eq!(second[3], format!("{STRONG_COMPRESS_MAX_WIDTH}x>"));
    assert_eq!(second[7], STRONG_COMPRESS_COLORS.to_string());
    assert_eq!(second[9], format!("{STRONG_COMPRESS_FUZZ}%"));
    for index in [1, 2, 4, 5, 6, 8, 10, 11] {
        assert_eq!(second[index], first[index], "arg {index} is shared");
    }
}

#[test]
fn a_first_pass_at_the_strong_threshold_runs_no_second_pass() {
    let first_len = STRONG_COMPRESS_ABOVE_BYTES as usize;
    let (saved, calls) = save_with_two_passes(first_len, Action::Write(b"strong".to_vec()));

    assert_eq!(saved, vec![b'f'; first_len]);
    assert_eq!(calls.len(), 1);
}

#[test]
fn a_failed_or_timed_out_second_pass_keeps_the_first_pass_result() {
    for error in [
        CommandError::Failed {
            program: "magick".to_string(),
            status: 1,
            stderr: "boom".to_string(),
        },
        CommandError::Timeout {
            program: "magick".to_string(),
            timeout: Duration::from_secs(1),
        },
    ] {
        let (saved, calls) = save_with_two_passes(OVER_STRONG, Action::Fail(error));

        assert_eq!(saved, vec![b'f'; OVER_STRONG]);
        assert_eq!(calls.len(), 2);
    }
}

#[test]
fn a_second_pass_that_is_not_smaller_or_is_empty_keeps_the_first_pass_result() {
    for second in [
        vec![b's'; OVER_STRONG],
        vec![b's'; OVER_STRONG + 1],
        Vec::new(),
    ] {
        let (saved, calls) = save_with_two_passes(OVER_STRONG, Action::Write(second));

        assert_eq!(saved, vec![b'f'; OVER_STRONG]);
        assert_eq!(calls.len(), 2);
    }
}

#[test]
fn the_new_entry_lands_at_the_front_with_its_metadata() {
    let (_dir, mut library) = library();
    let source = FakeSource::new(b"one".to_vec());
    let runner = TestRunner::new(Action::Write(Vec::new()));
    save_gif(
        &mut library,
        &source,
        &result_at("first", "https://example.test/1.gif"),
        runner.as_ref(),
        1,
    )
    .unwrap();
    save_gif(
        &mut library,
        &source,
        &result_at("second", "https://example.test/2.gif"),
        runner.as_ref(),
        2,
    )
    .unwrap();

    assert_eq!(library.entries()[0].id, "second");
    assert_eq!(library.entries()[0].title, "Title second");
    assert_eq!(library.entries()[0].kind, Kind::Gif);
}

#[test]
fn a_download_failure_leaves_the_library_unchanged() {
    let (dir, mut library) = library();
    let before: Vec<PathBuf> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    let source = FakeSource::failing(KlipyError::message("network down"));
    let runner = TestRunner::new(Action::Write(Vec::new()));

    let error = save_gif(
        &mut library,
        &source,
        &result_at("down", "https://example.test/md.gif"),
        runner.as_ref(),
        1,
    )
    .unwrap_err();

    assert!(error.to_string().contains("network down"));
    assert!(library.entries().is_empty());
    let after: Vec<PathBuf> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(before, after);
}

#[test]
fn re_saving_an_id_does_not_duplicate_or_download_again() {
    let (_dir, mut library) = library();
    let source = FakeSource::new(b"original".to_vec());
    let runner = TestRunner::new(Action::Write(Vec::new()));
    save_gif(
        &mut library,
        &source,
        &result_at("cached", "https://example.test/one.gif"),
        runner.as_ref(),
        1,
    )
    .unwrap();
    save_gif(
        &mut library,
        &source,
        &result_at("other", "https://example.test/two.gif"),
        runner.as_ref(),
        2,
    )
    .unwrap();

    save_gif(
        &mut library,
        &source,
        &result_at("cached", "https://example.test/three.gif"),
        runner.as_ref(),
        3,
    )
    .unwrap();

    assert_eq!(library.entries().len(), 2);
    assert_eq!(library.entries()[0].id, "cached");
    assert_eq!(
        *source.downloads.borrow(),
        [
            "https://example.test/one.gif",
            "https://example.test/two.gif"
        ]
    );
    assert_eq!(runner.calls().len(), 0);
}

#[test]
fn the_threshold_is_a_production_constant_and_small_means_no_magick() {
    let (_dir, mut library) = library();
    let at_threshold = vec![b'x'; MAX_GIF_BYTES as usize];
    let source = FakeSource::new(at_threshold.clone());
    let runner = TestRunner::new(Action::Write(Vec::new()));

    save_gif(
        &mut library,
        &source,
        &result_at("edge", "https://example.test/edge.gif"),
        runner.as_ref(),
        1,
    )
    .unwrap();

    assert_eq!(saved_bytes(&library, "edge"), at_threshold);
    assert!(runner.calls().is_empty());
}

#[test]
fn the_spec_threshold_is_500_kib() {
    assert_eq!(MAX_GIF_BYTES, 500 * 1024);
}

/// Pins the spec's numbers: a changed constant must fail here, not pass every derived test.
#[test]
fn the_compression_passes_use_the_spec_settings() {
    assert_eq!(
        (COMPRESS_MAX_WIDTH, COMPRESS_COLORS, COMPRESS_FUZZ),
        (380, 128, 5)
    );
    assert_eq!(
        (
            STRONG_COMPRESS_MAX_WIDTH,
            STRONG_COMPRESS_COLORS,
            STRONG_COMPRESS_FUZZ
        ),
        (280, 64, 10)
    );
    assert_eq!(STRONG_COMPRESS_ABOVE_BYTES, 1536 * 1024);
}

#[test]
fn each_compression_pass_gets_the_full_magick_timeout() {
    let (_dir, mut library) = library();
    let source = FakeSource::new(vec![b'o'; BIG_ORIGINAL]);
    let runner = TestRunner::sequence(vec![
        Action::Write(vec![b'f'; OVER_STRONG]),
        Action::Write(b"strong".to_vec()),
    ]);

    save_gif(
        &mut library,
        &source,
        &result_at("big", "https://example.test/big.gif"),
        runner.as_ref(),
        1,
    )
    .unwrap();

    assert_eq!(*runner.timeouts.borrow(), [MAGICK_TIMEOUT, MAGICK_TIMEOUT]);
}

#[test]
fn an_empty_copy_url_fails_without_downloading() {
    let (_dir, mut library) = library();
    let source = FakeSource::new(b"unused".to_vec());
    let runner = TestRunner::new(Action::Write(Vec::new()));

    let error = save_gif(
        &mut library,
        &source,
        &result_at("blank", ""),
        runner.as_ref(),
        1,
    )
    .unwrap_err();

    assert!(error.to_string().contains("no GIF to copy"), "{error}");
    assert!(source.downloads.borrow().is_empty());
    assert!(runner.calls().is_empty());
    assert!(library.entries().is_empty());
}
