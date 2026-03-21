//! Input handling: files, stdin, glob patterns, and mmap.

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use memmap2::Mmap;
use tracing::{debug, warn};

/// Threshold for using mmap vs reading into memory.
const MMAP_THRESHOLD: u64 = 64 * 1024 * 1024; // 64 MB

/// A resolved input source ready for reading.
pub enum InputSource {
    /// Memory-mapped file (for large files).
    Mapped { path: PathBuf, mmap: Mmap },
    /// In-memory buffer (for small files and stdin).
    Buffer { name: String, data: Vec<u8> },
}

impl InputSource {
    /// Get the input as a string slice.
    /// Replaces invalid UTF-8 bytes with the replacement character.
    pub fn as_str_lossy(&self) -> std::borrow::Cow<'_, str> {
        match self {
            Self::Mapped { mmap, .. } => String::from_utf8_lossy(mmap.as_ref()),
            Self::Buffer { data, .. } => String::from_utf8_lossy(data),
        }
    }

    /// Get the display name for this input.
    pub fn name(&self) -> &str {
        match self {
            Self::Mapped { path, .. } => path.to_str().unwrap_or("<path>"),
            Self::Buffer { name, .. } => name,
        }
    }

    /// Get the byte length.
    pub fn len(&self) -> usize {
        match self {
            Self::Mapped { mmap, .. } => mmap.len(),
            Self::Buffer { data, .. } => data.len(),
        }
    }

    /// Check if the input is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Resolve CLI file arguments into input sources.
/// Handles glob expansion, stdin (`-`), and mmap for large files.
pub fn resolve_inputs(file_args: &[String]) -> Result<Vec<InputSource>> {
    let mut inputs = Vec::new();

    for arg in file_args {
        if arg == "-" {
            inputs.push(read_stdin()?);
        } else if arg.contains('*') || arg.contains('?') || arg.contains('[') {
            // Glob pattern
            let matches: Vec<PathBuf> = glob::glob(arg)
                .with_context(|| format!("invalid glob pattern: {arg}"))?
                .filter_map(|entry| match entry {
                    Ok(path) if path.is_file() => Some(path),
                    Ok(_) => None, // Skip directories
                    Err(e) => {
                        warn!("glob error: {e}");
                        None
                    }
                })
                .collect();

            if matches.is_empty() {
                anyhow::bail!("no files matched: {arg}");
            }

            for path in matches {
                inputs.push(read_file(&path)?);
            }
        } else {
            inputs.push(read_file(Path::new(arg))?);
        }
    }

    Ok(inputs)
}

/// Read a file, using mmap for large files.
fn read_file(path: &Path) -> Result<InputSource> {
    let metadata =
        std::fs::metadata(path).with_context(|| format!("cannot access: {}", path.display()))?;

    if metadata.len() == 0 {
        warn!("empty file: {}", path.display());
        return Ok(InputSource::Buffer {
            name: path.display().to_string(),
            data: Vec::new(),
        });
    }

    // Check for binary content (NUL byte in first 512 bytes)
    let file =
        std::fs::File::open(path).with_context(|| format!("cannot open: {}", path.display()))?;

    if is_binary(&file)? {
        anyhow::bail!("binary file detected, skipping: {}", path.display());
    }

    if metadata.len() >= MMAP_THRESHOLD {
        debug!(
            path = %path.display(),
            size = metadata.len(),
            "using mmap for large file"
        );
        // SAFETY: We only read the file, and we hold it open for the duration.
        let mmap = unsafe { Mmap::map(&file) }
            .with_context(|| format!("mmap failed: {}", path.display()))?;
        Ok(InputSource::Mapped {
            path: path.to_path_buf(),
            mmap,
        })
    } else {
        debug!(
            path = %path.display(),
            size = metadata.len(),
            "reading file into memory"
        );
        let mut data = Vec::with_capacity(metadata.len() as usize);
        std::io::BufReader::new(file).read_to_end(&mut data)?;
        Ok(InputSource::Buffer {
            name: path.display().to_string(),
            data,
        })
    }
}

/// Read stdin into a buffer.
fn read_stdin() -> Result<InputSource> {
    debug!("reading from stdin");
    let mut data = Vec::new();
    std::io::stdin()
        .lock()
        .read_to_end(&mut data)
        .context("failed to read stdin")?;
    Ok(InputSource::Buffer {
        name: "<stdin>".to_string(),
        data,
    })
}

/// Check if a file appears to be binary by looking for NUL bytes in the first 512 bytes.
fn is_binary(file: &std::fs::File) -> Result<bool> {
    let mut buf = [0u8; 512];
    let n = std::io::Read::read(&mut &*file, &mut buf)?;
    Ok(buf[..n].contains(&0))
}
