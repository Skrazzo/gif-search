//! Klipy search: URL building, response parsing and the HTTP transport.
//!
//! Transport is split from parsing (`parse_search_response`) so tests use fixtures and never
//! hit the network. Error messages must never contain the API key.

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use std::path::PathBuf;
use std::time::Duration;

use crate::library::Kind;

const SEARCH_ENDPOINT: &str = "https://api.klipy.com/api/v1/{key}/gifs/search";

/// Overall HTTP timeout: a server that accepts and stalls a read must not hold the
/// single search/thumbnail slot forever.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// One GIF representation (URL plus its intrinsic size).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Media {
    pub url: String,
    pub width: u32,
    pub height: u32,
    /// The file size in bytes: Klipy's `size` when it reports one, or the library file's.
    pub size: Option<u64>,
}

/// One search result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GifResult {
    pub id: String,
    pub title: String,
    pub thumb: Media,
    pub copy: Media,
    /// A library media file, when this result is a home-screen item.
    pub file: Option<PathBuf>,
    /// The library variant, when `file` is set.
    pub kind: Option<Kind>,
    /// The library entry's `compression_failed`; the caption shows its size in `accent`.
    pub compression_failed: bool,
}

/// One page of results.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub items: Vec<GifResult>,
    pub has_next: bool,
}

/// A readable Klipy failure. The API key never appears in the rendered message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KlipyError {
    pub message: String,
}

impl KlipyError {
    pub fn message(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// An HTTP status failure; deliberately carries no URL (which contains the key).
    pub fn http(status: u16) -> Self {
        Self::message(format!("Klipy returned HTTP {status}"))
    }
}

impl std::fmt::Display for KlipyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for KlipyError {}

/// The search transport boundary, so tests never touch the network.
pub trait GifSource {
    /// An owned transport for requests that must run off the UI thread.
    fn background(&self) -> Option<Box<dyn GifSource + Send>> {
        None
    }

    fn search(&self, query: &str, page: u32, per_page: u32) -> Result<Page, KlipyError>;

    /// Fetches a GIF's bytes. Fakes override this; the empty source has nothing to fetch.
    fn download(&self, url: &str) -> Result<Vec<u8>, KlipyError> {
        Err(KlipyError::message(format!(
            "downloads are not supported for {url}"
        )))
    }
}

/// A source that always returns an empty page, used before a real client is wired.
#[derive(Clone, Copy, Debug, Default)]
pub struct EmptySource;

impl GifSource for EmptySource {
    fn search(&self, _query: &str, _page: u32, _per_page: u32) -> Result<Page, KlipyError> {
        Ok(Page::default())
    }
}

/// The blocking HTTP client for Klipy.
#[derive(Clone, Debug)]
pub struct HttpSource {
    api_key: String,
}

impl HttpSource {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
        }
    }

    pub fn user_agent() -> String {
        format!("gif-search/{}", env!("CARGO_PKG_VERSION"))
    }

    /// The full search URL, with key and query percent-encoded.
    pub fn request_url(&self, query: &str, page: u32, per_page: u32) -> String {
        let key = utf8_percent_encode(&self.api_key, NON_ALPHANUMERIC);
        let query = utf8_percent_encode(query, NON_ALPHANUMERIC);
        let base = SEARCH_ENDPOINT.replace("{key}", &key.to_string());
        format!("{base}?q={query}&per_page={per_page}&page={page}")
    }
}

impl GifSource for HttpSource {
    fn background(&self) -> Option<Box<dyn GifSource + Send>> {
        Some(Box::new(self.clone()))
    }

    fn search(&self, query: &str, page: u32, per_page: u32) -> Result<Page, KlipyError> {
        let url = self.request_url(query, page, per_page);
        match ureq::get(&url)
            .set("User-Agent", &Self::user_agent())
            .timeout(REQUEST_TIMEOUT)
            .call()
        {
            Ok(response) => {
                let body = response
                    .into_string()
                    .map_err(|_| KlipyError::message("could not read Klipy's response"))?;
                parse_search_response(&body)
            }
            Err(ureq::Error::Status(status, _)) => Err(KlipyError::http(status)),
            Err(ureq::Error::Transport(transport)) => {
                Err(transport_error(&transport, "could not reach Klipy"))
            }
        }
    }

    fn download(&self, url: &str) -> Result<Vec<u8>, KlipyError> {
        use std::io::Read;

        match ureq::get(url)
            .set("User-Agent", &Self::user_agent())
            .timeout(REQUEST_TIMEOUT)
            .call()
        {
            Ok(response) => {
                let mut bytes = Vec::new();
                response
                    .into_reader()
                    .read_to_end(&mut bytes)
                    .map_err(|_| KlipyError::message("could not read the GIF"))?;
                Ok(bytes)
            }
            Err(ureq::Error::Status(status, _)) => Err(KlipyError::http(status)),
            Err(ureq::Error::Transport(transport)) => {
                Err(transport_error(&transport, "could not download the GIF"))
            }
        }
    }
}

/// Maps a transport failure, reporting timeouts distinctly so a stalled server does
/// not look like a refused connection. The job slot still drains either way.
fn transport_error(transport: &ureq::Transport, unreachable: &str) -> KlipyError {
    let message = transport.to_string().to_lowercase();
    if message.contains("timed out") || message.contains("timeout") {
        KlipyError::message("Klipy timed out")
    } else {
        KlipyError::message(unreachable)
    }
}

#[derive(Deserialize)]
struct Envelope {
    #[serde(default)]
    data: Payload,
}

#[derive(Deserialize, Default)]
struct Payload {
    /// Raw items, each parsed on its own so one wrong-typed field skips only its item.
    #[serde(default)]
    data: Vec<serde_json::Value>,
    #[serde(default)]
    has_next: bool,
}

#[derive(Deserialize)]
struct Item {
    #[serde(default)]
    id: Option<Id>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    file: Option<Files>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Id {
    String(String),
    Number(serde_json::Number),
}

impl Id {
    fn into_string(self) -> String {
        match self {
            Id::String(value) => value,
            Id::Number(value) => value.to_string(),
        }
    }
}

#[derive(Deserialize, Default)]
struct Files {
    #[serde(default)]
    sm: Option<Bucket>,
    #[serde(default)]
    md: Option<Bucket>,
}

#[derive(Deserialize)]
struct Bucket {
    #[serde(default)]
    gif: Option<Variant>,
}

#[derive(Deserialize)]
struct Variant {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    width: Option<f64>,
    #[serde(default)]
    height: Option<f64>,
    #[serde(default)]
    size: Option<f64>,
}

impl Item {
    /// A result needs a gif type, an id, a title, and a usable `sm` variant. The copy target is
    /// `md` when it has a URL, otherwise `sm`; `hd` is never used.
    fn into_result(self) -> Option<GifResult> {
        if self.kind.as_deref() != Some("gif") {
            return None;
        }
        let id = self.id?.into_string();
        let title = self.title?;
        let files = self.file?;

        let thumb_variant = files.sm?.gif?;
        let thumb = media(&thumb_variant)?;
        let copy = files
            .md
            .and_then(|bucket| bucket.gif)
            .and_then(|variant| media(&variant))
            .unwrap_or_else(|| thumb.clone());

        Some(GifResult {
            id,
            title,
            thumb,
            copy,
            file: None,
            kind: None,
            compression_failed: false,
        })
    }
}

fn media(variant: &Variant) -> Option<Media> {
    let url = variant
        .url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())?
        .to_string();
    Some(Media {
        url,
        width: variant.width.unwrap_or(0.0).max(0.0) as u32,
        height: variant.height.unwrap_or(0.0).max(0.0) as u32,
        size: variant
            .size
            .filter(|size| *size >= 0.0)
            .map(|size| size as u64),
    })
}

/// Parses Klipy's nested `data.data` payload.
pub fn parse_search_response(raw: &str) -> Result<Page, KlipyError> {
    let envelope: Envelope = serde_json::from_str(raw)
        .map_err(|_| KlipyError::message("invalid response from Klipy"))?;

    Ok(Page {
        items: envelope
            .data
            .data
            .into_iter()
            .filter_map(|item| serde_json::from_value::<Item>(item).ok()?.into_result())
            .collect(),
        has_next: envelope.data.has_next,
    })
}
