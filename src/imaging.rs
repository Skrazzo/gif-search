//! ImageMagick pipelines: GIF compression and first-frame WebP encoding.
//!
//! The runner is injected so tests never execute `magick`.

use std::path::Path;
use std::time::Duration;

use crate::command::{CommandError, CommandRunner};

/// Lossy WebP quality used for first-frame image copies.
pub const WEBP_QUALITY: u32 = 82;
/// How long ImageMagick may take before the original media is kept.
pub const MAGICK_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum ImagingError {
    Command(CommandError),
    EmptyOutput,
}

impl std::fmt::Display for ImagingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImagingError::Command(error) => error.fmt(f),
            ImagingError::EmptyOutput => write!(f, "ImageMagick produced an empty file"),
        }
    }
}

impl std::error::Error for ImagingError {}

impl From<CommandError> for ImagingError {
    fn from(error: CommandError) -> Self {
        ImagingError::Command(error)
    }
}

/// `magick <in>[0] -quality {Q} <out>.webp`: the first frame at native size.
pub fn first_frame_webp(
    runner: &dyn CommandRunner,
    input: &Path,
    output: &Path,
) -> Result<(), ImagingError> {
    let first_frame = format!("{}[0]", input.to_string_lossy());
    let args = vec![
        first_frame,
        "-quality".to_string(),
        WEBP_QUALITY.to_string(),
        output.to_string_lossy().into_owned(),
    ];
    runner.run("magick", &args, &[], MAGICK_TIMEOUT)?;
    if std::fs::metadata(output)
        .map(|meta| meta.len() == 0)
        .unwrap_or(true)
    {
        return Err(ImagingError::EmptyOutput);
    }
    Ok(())
}

/// `magick <in> -coalesce -resize {max_width}x> -dither None -colors {colors} -fuzz {fuzz}%
/// -layers Optimize <out>`, matching the old app's argument order. The caller picks the
/// settings: `COMPRESS_*` for the first pass, `STRONG_COMPRESS_*` for the second.
pub fn compress_gif(
    runner: &dyn CommandRunner,
    input: &Path,
    output: &Path,
    max_width: u32,
    colors: u32,
    fuzz: u32,
) -> Result<(), ImagingError> {
    let args = vec![
        input.to_string_lossy().into_owned(),
        "-coalesce".to_string(),
        "-resize".to_string(),
        format!("{max_width}x>"),
        "-dither".to_string(),
        "None".to_string(),
        "-colors".to_string(),
        colors.to_string(),
        "-fuzz".to_string(),
        format!("{fuzz}%"),
        "-layers".to_string(),
        "Optimize".to_string(),
        output.to_string_lossy().into_owned(),
    ];
    runner.run("magick", &args, &[], MAGICK_TIMEOUT)?;
    if std::fs::metadata(output)
        .map(|meta| meta.len() == 0)
        .unwrap_or(true)
    {
        return Err(ImagingError::EmptyOutput);
    }
    Ok(())
}
