//! Input discovery and transparent archive expansion.
//!
//! [`expand_inputs`] turns arbitrary user inputs (files, nested folders,
//! `.gz`, `.zip`, `.7z` and archives nested inside archives) into a flat list of
//! [`InputSource`]s. Each source can be re-opened any number of times as a
//! streaming [`BufRead`] (needed for two-pass parsing) without loading the
//! whole content into memory.
//!
//! Streaming layers (`.gz`, zip entries) are decoded on the fly. Containers that
//! require random access when they are themselves compressed or nested (a
//! `.zip` inside a `.zip`, any `.7z` entry, spreadsheets inside archives) are
//! spooled once to a private temporary directory that is removed when the last
//! [`InputSource`] referencing it is dropped.
//!
//! Security guards:
//! - archive entries whose names are absolute or contain `..` are rejected
//!   (zip-slip / path traversal),
//! - every decompressed stream is bounded by [`SourceOptions::max_entry_bytes`],
//! - nesting depth is bounded by [`SourceOptions::max_archive_depth`].

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use flate2::read::MultiGzDecoder;

use crate::error::ParserError;
use crate::parser::ParseCancelToken;
use crate::vendor::VendorFormat;

/// Default cap for a single decompressed archive entry / gzip stream (4 GiB).
pub const DEFAULT_MAX_ENTRY_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// Default maximum archive nesting depth.
pub const DEFAULT_MAX_ARCHIVE_DEPTH: usize = 4;

/// Number of head bytes used for format sniffing.
pub const SNIFF_BYTES: usize = 64 * 1024;

const READ_BUFFER: usize = 256 * 1024;

/// Options controlling input expansion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceOptions {
    /// Maximum decompressed size of a single archive entry or gzip stream.
    pub max_entry_bytes: u64,
    /// Maximum archive-in-archive nesting depth.
    pub max_archive_depth: usize,
    /// Include hidden files (names starting with `.`) when walking folders.
    pub include_hidden: bool,
    /// Directory for spooled nested archives (defaults to the OS temp dir).
    pub spool_dir: Option<PathBuf>,
}

impl Default for SourceOptions {
    fn default() -> Self {
        Self {
            max_entry_bytes: DEFAULT_MAX_ENTRY_BYTES,
            max_archive_depth: DEFAULT_MAX_ARCHIVE_DEPTH,
            include_hidden: false,
            spool_dir: None,
        }
    }
}

/// Private temporary directory holding spooled archive members.
#[derive(Debug)]
struct SpoolDir {
    path: PathBuf,
    counter: AtomicUsize,
}

impl SpoolDir {
    fn create(base: Option<&Path>) -> Result<Self, ParserError> {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let base = base
            .map(Path::to_path_buf)
            .unwrap_or_else(std::env::temp_dir);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let path = base.join(format!(
            "azimuth-spool-{}-{}-{}",
            std::process::id(),
            nanos,
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).map_err(|e| ParserError::io(&path, e))?;
        Ok(Self {
            path,
            counter: AtomicUsize::new(0),
        })
    }

    fn next_path(&self, base_name: &str) -> PathBuf {
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        let safe: String = base_name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || matches!(c, '.' | '_' | '-') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.path.join(format!("{n:05}-{safe}"))
    }
}

impl Drop for SpoolDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Container {
    /// A plain file on disk.
    File,
    /// An entry of a zip archive stored on disk.
    ZipEntry { index: usize },
}

/// One logical input file (possibly inside archives / compressed).
#[derive(Debug, Clone)]
pub struct InputSource {
    display: String,
    base_name: String,
    logical_name: String,
    disk_path: PathBuf,
    container: Container,
    gzip: bool,
    size: u64,
    max_bytes: u64,
    _spool: Option<Arc<SpoolDir>>,
}

impl InputSource {
    /// Create a source for a plain file on disk (no expansion).
    pub fn from_file(path: impl Into<PathBuf>) -> Result<Self, ParserError> {
        let path = path.into();
        let meta = fs::metadata(&path).map_err(|e| ParserError::io(&path, e))?;
        let base = file_base_name(&path.to_string_lossy());
        Ok(Self {
            display: path.to_string_lossy().into_owned(),
            logical_name: base.clone(),
            base_name: base,
            disk_path: path,
            container: Container::File,
            gzip: false,
            size: meta.len(),
            max_bytes: DEFAULT_MAX_ENTRY_BYTES,
            _spool: None,
        })
    }

    /// Full display name, e.g. `/dumps/day1.zip!/ericsson/A.xml.gz`.
    pub fn display_name(&self) -> &str {
        &self.display
    }

    /// Display name as a path (for reports).
    pub fn path(&self) -> PathBuf {
        PathBuf::from(&self.display)
    }

    /// Base name of the innermost member as stored (e.g. `A.xml.gz`).
    pub fn base_name(&self) -> &str {
        &self.base_name
    }

    /// Logical base name with compression suffixes removed (e.g. `A.xml`).
    pub fn logical_name(&self) -> &str {
        &self.logical_name
    }

    /// Lower-case extension of the logical name (`xml`, `txt`, `xlsx`, ...).
    pub fn extension(&self) -> String {
        Path::new(&self.logical_name)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default()
    }

    /// Path of the file on disk that holds (or contains) this source.
    pub fn disk_path(&self) -> &Path {
        &self.disk_path
    }

    /// Path of a plain, uncompressed, directly seekable file on disk, if this
    /// source is one (spreadsheet members of archives are always spooled).
    pub fn local_path(&self) -> Option<&Path> {
        (self.container == Container::File && !self.gzip).then_some(self.disk_path.as_path())
    }

    /// Whether the content is decompressed on the fly.
    pub fn is_compressed(&self) -> bool {
        self.gzip || self.container != Container::File
    }

    /// Size used for progress reporting: the compressed size for gzip
    /// members, the uncompressed size for zip entries and plain files.
    pub fn size_hint(&self) -> u64 {
        self.size
    }

    /// Run `f` with a fresh streaming reader over the (decompressed) content.
    pub fn with_reader<T>(
        &self,
        f: impl FnOnce(&mut dyn BufRead) -> Result<T, ParserError>,
    ) -> Result<T, ParserError> {
        let counter = AtomicU64::new(0);
        self.with_counted_reader(&counter, f)
    }

    /// Like [`with_reader`](Self::with_reader) but adds the number of raw
    /// bytes consumed (comparable to [`size_hint`](Self::size_hint)) to `counter`.
    pub fn with_counted_reader<T>(
        &self,
        counter: &AtomicU64,
        f: impl FnOnce(&mut dyn BufRead) -> Result<T, ParserError>,
    ) -> Result<T, ParserError> {
        let file = File::open(&self.disk_path).map_err(|e| ParserError::io(&self.disk_path, e))?;
        match &self.container {
            Container::File => {
                let counted = CountingReader::new(file, counter);
                self.finish_stack(counted, f)
            }
            Container::ZipEntry { index } => {
                let mut archive =
                    zip::ZipArchive::new(BufReader::new(file)).map_err(|e| self.archive_err(e))?;
                let entry = archive.by_index(*index).map_err(|e| self.archive_err(e))?;
                let counted = CountingReader::new(entry, counter);
                self.finish_stack(counted, f)
            }
        }
    }

    fn finish_stack<T, R: Read>(
        &self,
        counted: R,
        f: impl FnOnce(&mut dyn BufRead) -> Result<T, ParserError>,
    ) -> Result<T, ParserError> {
        let limited_needed = self.is_compressed();
        let decoded: Box<dyn Read + '_> = if self.gzip {
            Box::new(MultiGzDecoder::new(counted))
        } else {
            Box::new(counted)
        };
        if limited_needed {
            let limited = LimitedReader::new(decoded, self.max_bytes);
            let mut buf = BufReader::with_capacity(READ_BUFFER, limited);
            f(&mut buf)
        } else {
            let mut buf = BufReader::with_capacity(READ_BUFFER, decoded);
            f(&mut buf)
        }
    }

    /// Read up to `max` leading bytes of the decompressed content.
    pub fn read_head(&self, max: usize) -> Result<Vec<u8>, ParserError> {
        self.with_reader(|r| {
            let mut head = Vec::with_capacity(max.min(SNIFF_BYTES));
            r.take(max as u64)
                .read_to_end(&mut head)
                .map_err(|e| ParserError::io(self.path(), e))?;
            Ok(head)
        })
    }

    /// Sniff the vendor format from the name and the first decompressed bytes
    /// (works transparently inside `.gz`, `.zip` and `.7z`).
    pub fn sniff_format(&self) -> Option<VendorFormat> {
        let head = self.read_head(SNIFF_BYTES).ok()?;
        detect_format_from(&self.logical_name, &head)
    }

    fn archive_err(&self, e: impl std::fmt::Display) -> ParserError {
        ParserError::Archive {
            path: self.disk_path.clone(),
            message: e.to_string(),
        }
    }
}

/// Drop a leading UTF-8 byte-order mark (`EF BB BF`), which `trim_start`
/// does not treat as whitespace.
pub(crate) fn strip_utf8_bom(head: &[u8]) -> &[u8] {
    head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head)
}

/// Format detection from a file name and head bytes.
///
/// Spreadsheets are ZTE tabular dumps; CSV files are ZTE when they mention ZTE
/// and CNAIv2 when they start with a `subnetwork,` header; everything else is
/// content-sniffed via [`VendorFormat::sniff`].
pub fn detect_format_from(name: &str, head: &[u8]) -> Option<VendorFormat> {
    let lower_name = name.to_ascii_lowercase();
    let ext = Path::new(&lower_name)
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    match ext.as_str() {
        "xlsx" | "xlsm" | "xls" | "xlsb" => return Some(VendorFormat::ZteCm),
        "csv" => {
            let head = strip_utf8_bom(head);
            let text = String::from_utf8_lossy(&head[..head.len().min(16 * 1024)]);
            let lower = text.to_ascii_lowercase();
            if lower.trim_start().starts_with("subnetwork,") {
                return Some(VendorFormat::EricssonCnaiV2);
            }
            if lower_name.contains("zte") || lower.contains("zte") {
                return Some(VendorFormat::ZteCm);
            }
            return None;
        }
        _ => {}
    }
    VendorFormat::sniff(head)
}

/// Result of [`expand_inputs`].
#[derive(Debug, Default)]
pub struct SourceSet {
    pub sources: Vec<InputSource>,
    /// Non-fatal issues (skipped hidden files, over-deep archives, ...).
    pub warnings: Vec<String>,
    /// Original inputs.
    pub inputs: Vec<PathBuf>,
}

impl SourceSet {
    /// Sum of [`InputSource::size_hint`] over all sources.
    pub fn total_bytes(&self) -> u64 {
        self.sources.iter().map(InputSource::size_hint).sum()
    }

    pub fn len(&self) -> usize {
        self.sources.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }
}

/// Expand files, folders and archives into a flat, deterministic list of sources.
pub fn expand_inputs(
    inputs: &[PathBuf],
    options: &SourceOptions,
) -> Result<SourceSet, ParserError> {
    expand_inputs_cancellable(inputs, options, None)
}

/// [`expand_inputs`] that stops with [`ParserError::Cancelled`] as soon as
/// `cancel` is set — between files/entries and while extracting large
/// archive members.
pub fn expand_inputs_cancellable(
    inputs: &[PathBuf],
    options: &SourceOptions,
    cancel: Option<&ParseCancelToken>,
) -> Result<SourceSet, ParserError> {
    let mut ex = Expander {
        options,
        cancel,
        spool: Mutex::new(None),
        out: Vec::new(),
        warnings: Vec::new(),
    };
    for input in inputs {
        ex.check_cancelled()?;
        let meta = fs::metadata(input).map_err(|e| ParserError::io(input, e))?;
        if meta.is_dir() {
            let mut files = Vec::new();
            for entry in walkdir::WalkDir::new(input).sort_by_file_name() {
                let entry = entry.map_err(|e| {
                    let p = e
                        .path()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| input.clone());
                    ParserError::io(p, io::Error::other(e.to_string()))
                })?;
                if !entry.file_type().is_file() {
                    continue;
                }
                let rel_hidden = entry
                    .path()
                    .strip_prefix(input)
                    .unwrap_or(entry.path())
                    .components()
                    .any(|c| is_hidden_or_junk(&c.as_os_str().to_string_lossy()));
                if rel_hidden && !options.include_hidden {
                    continue;
                }
                files.push(entry.into_path());
            }
            for f in files {
                ex.check_cancelled()?;
                let display = f.to_string_lossy().into_owned();
                let base = file_base_name(&display);
                ex.expand_disk_file(&f, display, base, 0, None)?;
            }
        } else {
            let display = input.to_string_lossy().into_owned();
            let base = file_base_name(&display);
            ex.expand_disk_file(input, display, base, 0, None)?;
        }
    }
    Ok(SourceSet {
        sources: ex.out,
        warnings: ex.warnings,
        inputs: inputs.to_vec(),
    })
}

struct Expander<'o> {
    options: &'o SourceOptions,
    cancel: Option<&'o ParseCancelToken>,
    spool: Mutex<Option<Arc<SpoolDir>>>,
    out: Vec<InputSource>,
    warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Plain,
    Gzip,
    Zip,
    SevenZ,
    /// Needs random access (spreadsheets): spool when nested.
    Seekable,
}

fn kind_of(name: &str, magic: &[u8]) -> Kind {
    let lower = name.to_ascii_lowercase();
    let ext = Path::new(&lower)
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    if matches!(ext.as_str(), "xlsx" | "xlsm" | "xls" | "xlsb" | "ods") {
        return Kind::Seekable;
    }
    if magic.starts_with(&[0x1f, 0x8b]) {
        Kind::Gzip
    } else if magic.starts_with(b"PK\x03\x04") || magic.starts_with(b"PK\x05\x06") {
        Kind::Zip
    } else if magic.starts_with(&[b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C]) {
        Kind::SevenZ
    } else {
        Kind::Plain
    }
}

/// Logical name of a gzip member: drop a trailing `.gz` / `.gzip`. Other names
/// (including `.tgz`, since tar is not supported) are kept as-is.
fn strip_gz(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    for suf in [".gz", ".gzip"] {
        if lower.ends_with(suf) && name.len() > suf.len() {
            return name[..name.len() - suf.len()].to_string();
        }
    }
    name.to_string()
}

/// Kinds that open a new archive level (counted against `max_archive_depth`).
/// Spreadsheets are leaves even though they are zip files internally.
fn is_archive_kind(kind: Kind) -> bool {
    matches!(kind, Kind::Gzip | Kind::Zip | Kind::SevenZ)
}

/// Wraps a reader so extraction aborts promptly once `cancel` is set.
struct CancelReader<'c, R> {
    inner: R,
    cancel: Option<&'c ParseCancelToken>,
}

impl<R: Read> Read for CancelReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self
            .cancel
            .is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed))
        {
            return Err(io::Error::new(io::ErrorKind::Interrupted, CANCELLED_MSG));
        }
        self.inner.read(buf)
    }
}

const CANCELLED_MSG: &str = "azimuth: extraction cancelled";

fn is_cancel_error(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::Interrupted && e.to_string() == CANCELLED_MSG
}

fn file_base_name(name: &str) -> String {
    name.rsplit(['/', '\\']).next().unwrap_or(name).to_string()
}

fn is_hidden_or_junk(component: &str) -> bool {
    component.starts_with('.') || component == "__MACOSX" || component == "Thumbs.db"
}

/// Reject absolute paths and `..` components inside archives (zip-slip).
pub fn validate_entry_name(archive: &Path, name: &str) -> Result<(), ParserError> {
    let bad = name.is_empty()
        || name.starts_with('/')
        || name.starts_with('\\')
        || name.contains('\0')
        || (name.len() >= 2
            && name.as_bytes()[1] == b':'
            && name.as_bytes()[0].is_ascii_alphabetic())
        || name.split(['/', '\\']).any(|c| c == "..");
    if bad {
        return Err(ParserError::Archive {
            path: archive.to_path_buf(),
            message: format!("unsafe entry path '{name}' rejected (path traversal)"),
        });
    }
    Ok(())
}

fn read_magic(r: &mut dyn Read) -> io::Result<Vec<u8>> {
    let mut magic = Vec::with_capacity(8);
    r.take(8).read_to_end(&mut magic)?;
    Ok(magic)
}

impl Expander<'_> {
    fn check_cancelled(&self) -> Result<(), ParserError> {
        match self.cancel {
            Some(c) => crate::parser::check_cancelled(c),
            None => Ok(()),
        }
    }

    fn spool_dir(&self) -> Result<Arc<SpoolDir>, ParserError> {
        let mut guard = self.spool.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(s) = guard.as_ref() {
            return Ok(s.clone());
        }
        let s = Arc::new(SpoolDir::create(self.options.spool_dir.as_deref())?);
        *guard = Some(s.clone());
        Ok(s)
    }

    /// Copy `reader` into a spool file, enforcing the entry size limit.
    fn spool(
        &self,
        reader: &mut dyn Read,
        base_name: &str,
        origin: &Path,
    ) -> Result<(PathBuf, Arc<SpoolDir>), ParserError> {
        let dir = self.spool_dir()?;
        let path = dir.next_path(base_name);
        let mut out = File::create(&path).map_err(|e| ParserError::io(&path, e))?;
        let mut limited = LimitedReader::new(
            CancelReader {
                inner: reader,
                cancel: self.cancel,
            },
            self.options.max_entry_bytes,
        );
        io::copy(&mut limited, &mut out).map_err(|e| {
            if is_cancel_error(&e) {
                ParserError::Cancelled
            } else {
                ParserError::Archive {
                    path: origin.to_path_buf(),
                    message: format!("failed to extract '{base_name}': {e}"),
                }
            }
        })?;
        out.flush().map_err(|e| ParserError::io(&path, e))?;
        Ok((path, dir))
    }

    /// Reject entries whose declared size already exceeds the safety limit
    /// (the streaming [`LimitedReader`] still guards against lying headers).
    fn check_declared_size(
        &self,
        archive: &Path,
        name: &str,
        size: u64,
    ) -> Result<(), ParserError> {
        if size > self.options.max_entry_bytes {
            return Err(ParserError::Archive {
                path: archive.to_path_buf(),
                message: format!(
                    "entry '{name}' declares {size} bytes, exceeding the safety limit of {} bytes",
                    self.options.max_entry_bytes
                ),
            });
        }
        Ok(())
    }

    fn push(&mut self, mut src: InputSource) {
        src.max_bytes = self.options.max_entry_bytes;
        self.out.push(src);
    }

    fn expand_disk_file(
        &mut self,
        path: &Path,
        display: String,
        base_name: String,
        depth: usize,
        spool: Option<Arc<SpoolDir>>,
    ) -> Result<(), ParserError> {
        let mut file = File::open(path).map_err(|e| ParserError::io(path, e))?;
        let size = file.metadata().map_err(|e| ParserError::io(path, e))?.len();
        let magic = read_magic(&mut file).map_err(|e| ParserError::io(path, e))?;
        drop(file);
        let kind = kind_of(&base_name, &magic);
        // Gzip is checked below once we know whether it wraps an archive.
        if matches!(kind, Kind::Zip | Kind::SevenZ) && depth > self.options.max_archive_depth {
            self.warnings.push(format!(
                "skipped {display}: archive nesting deeper than {}",
                self.options.max_archive_depth
            ));
            return Ok(());
        }
        match kind {
            Kind::Plain | Kind::Seekable => {
                self.push(InputSource {
                    display,
                    logical_name: base_name.clone(),
                    base_name,
                    disk_path: path.to_path_buf(),
                    container: Container::File,
                    gzip: false,
                    size,
                    max_bytes: 0,
                    _spool: spool,
                });
            }
            Kind::Gzip => {
                let inner_name = strip_gz(&base_name);
                let file = File::open(path).map_err(|e| ParserError::io(path, e))?;
                let mut dec = MultiGzDecoder::new(BufReader::new(file));
                let inner_magic = read_magic(&mut dec).map_err(|e| ParserError::Archive {
                    path: path.to_path_buf(),
                    message: format!("invalid gzip stream: {e}"),
                })?;
                let inner_kind = kind_of(&inner_name, &inner_magic);
                if inner_kind == Kind::Plain {
                    self.push(InputSource {
                        display,
                        base_name,
                        logical_name: inner_name,
                        disk_path: path.to_path_buf(),
                        container: Container::File,
                        gzip: true,
                        size,
                        max_bytes: 0,
                        _spool: spool,
                    });
                } else {
                    // Archive (or spreadsheet / double gzip) inside gzip: spool it.
                    let wraps_archive = is_archive_kind(inner_kind);
                    if wraps_archive && depth > self.options.max_archive_depth {
                        self.warnings.push(format!(
                            "skipped {display}: archive nesting deeper than {}",
                            self.options.max_archive_depth
                        ));
                        return Ok(());
                    }
                    let file = File::open(path).map_err(|e| ParserError::io(path, e))?;
                    let mut dec = MultiGzDecoder::new(BufReader::new(file));
                    let (spooled, dir) = self.spool(&mut dec, &inner_name, path)?;
                    // A gzip-wrapped spreadsheet is a leaf: no extra level.
                    let next = if wraps_archive { depth + 1 } else { depth };
                    self.expand_disk_file(&spooled, display, inner_name, next, Some(dir))?;
                }
            }
            Kind::Zip => self.expand_zip(path, &display, depth, spool)?,
            Kind::SevenZ => self.expand_7z(path, &display, depth)?,
        }
        Ok(())
    }

    fn expand_zip(
        &mut self,
        path: &Path,
        display: &str,
        depth: usize,
        spool: Option<Arc<SpoolDir>>,
    ) -> Result<(), ParserError> {
        let zerr = |e: zip::result::ZipError| ParserError::Archive {
            path: path.to_path_buf(),
            message: e.to_string(),
        };
        let file = File::open(path).map_err(|e| ParserError::io(path, e))?;
        let mut archive = zip::ZipArchive::new(BufReader::new(file)).map_err(zerr)?;
        // Validate every name first so a malicious archive is rejected as a whole.
        let mut entries = Vec::new();
        for i in 0..archive.len() {
            let entry = archive.by_index(i).map_err(zerr)?;
            let name = entry.name().map_err(zerr)?.into_owned();
            validate_entry_name(path, &name)?;
            if entry.is_dir() {
                continue;
            }
            self.check_declared_size(path, &name, entry.size())?;
            entries.push((i, name, entry.size()));
        }
        for (index, name, size) in entries {
            self.check_cancelled()?;
            if !self.options.include_hidden && name.split(['/', '\\']).any(is_hidden_or_junk) {
                continue;
            }
            let base = file_base_name(&name);
            let entry_display = format!("{display}!/{name}");
            let magic = {
                let mut entry = archive.by_index(index).map_err(zerr)?;
                read_magic(&mut entry).map_err(|e| ParserError::Archive {
                    path: path.to_path_buf(),
                    message: format!("cannot read entry '{name}': {e}"),
                })?
            };
            let kind = kind_of(&base, &magic);
            // (needs spooling, opens a new archive level)
            let (needs_spool, nested_archive) = match kind {
                Kind::Plain => (false, false),
                Kind::Seekable => (true, false),
                Kind::Zip | Kind::SevenZ => (true, true),
                Kind::Gzip => {
                    let mut entry = archive.by_index(index).map_err(zerr)?;
                    let mut dec = MultiGzDecoder::new(&mut entry);
                    let inner = read_magic(&mut dec).map_err(|e| ParserError::Archive {
                        path: path.to_path_buf(),
                        message: format!("invalid gzip entry '{name}': {e}"),
                    })?;
                    let inner_kind = kind_of(&strip_gz(&base), &inner);
                    (inner_kind != Kind::Plain, is_archive_kind(inner_kind))
                }
            };
            if needs_spool {
                if nested_archive && depth + 1 > self.options.max_archive_depth {
                    self.warnings.push(format!(
                        "skipped {entry_display}: archive nesting deeper than {}",
                        self.options.max_archive_depth
                    ));
                    continue;
                }
                let mut entry = archive.by_index(index).map_err(zerr)?;
                let (spooled, dir) = self.spool(&mut entry, &base, path)?;
                self.expand_disk_file(&spooled, entry_display, base, depth + 1, Some(dir))?;
            } else {
                let gzip = kind == Kind::Gzip;
                self.push(InputSource {
                    display: entry_display,
                    logical_name: if gzip { strip_gz(&base) } else { base.clone() },
                    base_name: base,
                    disk_path: path.to_path_buf(),
                    container: Container::ZipEntry { index },
                    gzip,
                    size,
                    max_bytes: 0,
                    _spool: spool.clone(),
                });
            }
        }
        Ok(())
    }

    fn expand_7z(&mut self, path: &Path, display: &str, depth: usize) -> Result<(), ParserError> {
        let aerr = |e: sevenz_rust2::Error| ParserError::Archive {
            path: path.to_path_buf(),
            message: e.to_string(),
        };
        let mut reader = sevenz_rust2::ArchiveReader::open(path, sevenz_rust2::Password::empty())
            .map_err(aerr)?;
        for entry in &reader.archive().files {
            validate_entry_name(path, entry.name())?;
            self.check_declared_size(path, entry.name(), entry.size())?;
        }
        let dir = self.spool_dir()?;
        let max = self.options.max_entry_bytes;
        let include_hidden = self.options.include_hidden;
        let cancel = self.cancel;
        let mut extracted: Vec<(PathBuf, String)> = Vec::new();
        let mut failure: Option<ParserError> = None;
        reader
            .for_each_entries(|entry, r| {
                if entry.is_directory() || !entry.has_stream() {
                    return Ok(true);
                }
                let name = entry.name().to_string();
                if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
                    failure = Some(ParserError::Cancelled);
                    return Ok(false);
                }
                let mut r = CancelReader { inner: r, cancel };
                if !include_hidden && name.split(['/', '\\']).any(is_hidden_or_junk) {
                    // Skipped entries are still decompressed (solid blocks):
                    // bound them like extracted ones.
                    if let Err(e) = io::copy(&mut LimitedReader::new(&mut r, max), &mut io::sink())
                    {
                        failure = Some(if is_cancel_error(&e) {
                            ParserError::Cancelled
                        } else {
                            ParserError::Archive {
                                path: path.to_path_buf(),
                                message: format!("failed to skip '{name}': {e}"),
                            }
                        });
                        return Err(sevenz_rust2::Error::from(e));
                    }
                    return Ok(true);
                }
                let base = file_base_name(&name);
                let target = dir.next_path(&base);
                let res = (|| -> io::Result<()> {
                    let mut out = File::create(&target)?;
                    let mut limited = LimitedReader::new(&mut r, max);
                    io::copy(&mut limited, &mut out)?;
                    out.flush()
                })();
                match res {
                    Ok(()) => {
                        extracted.push((target, name));
                        Ok(true)
                    }
                    Err(e) if is_cancel_error(&e) => {
                        failure = Some(ParserError::Cancelled);
                        Err(sevenz_rust2::Error::from(e))
                    }
                    Err(e) => {
                        failure = Some(ParserError::Archive {
                            path: path.to_path_buf(),
                            message: format!("failed to extract '{name}': {e}"),
                        });
                        Err(sevenz_rust2::Error::from(e))
                    }
                }
            })
            .map_err(|e| failure.take().unwrap_or_else(|| aerr(e)))?;
        if let Some(f) = failure.take() {
            // Stopped early (cancellation) without an archive error.
            return Err(f);
        }
        for (spooled, name) in extracted {
            self.check_cancelled()?;
            let base = file_base_name(&name);
            let entry_display = format!("{display}!/{name}");
            self.expand_disk_file(&spooled, entry_display, base, depth + 1, Some(dir.clone()))?;
        }
        Ok(())
    }
}

/// Counts bytes read from the inner reader into a shared counter.
struct CountingReader<'c, R> {
    inner: R,
    counter: &'c AtomicU64,
}

impl<'c, R> CountingReader<'c, R> {
    fn new(inner: R, counter: &'c AtomicU64) -> Self {
        Self { inner, counter }
    }
}

impl<R: Read> Read for CountingReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.counter.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

/// Fails with an error once more than `limit` bytes are produced.
pub struct LimitedReader<R> {
    inner: R,
    remaining: u64,
    limit: u64,
}

impl<R> LimitedReader<R> {
    pub fn new(inner: R, limit: u64) -> Self {
        Self {
            inner,
            remaining: limit,
            limit,
        }
    }
}

impl<R: Read> Read for LimitedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.remaining == 0 {
            // Probe one byte: if more data exists the limit is exceeded.
            let mut probe = [0u8; 1];
            return match self.inner.read(&mut probe)? {
                0 => Ok(0),
                _ => Err(io::Error::other(format!(
                    "decompressed data exceeds the safety limit of {} bytes",
                    self.limit
                ))),
            };
        }
        let max = buf
            .len()
            .min(self.remaining.min(usize::MAX as u64) as usize);
        let n = self.inner.read(&mut buf[..max])?;
        self.remaining -= n as u64;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_name_validation() {
        let p = Path::new("a.zip");
        assert!(validate_entry_name(p, "dir/file.xml").is_ok());
        assert!(validate_entry_name(p, "../evil.xml").is_err());
        assert!(validate_entry_name(p, "a/../../evil.xml").is_err());
        assert!(validate_entry_name(p, "/etc/passwd").is_err());
        assert!(validate_entry_name(p, "C:\\evil").is_err());
        assert!(validate_entry_name(p, "..\\evil").is_err());
    }

    #[test]
    fn limited_reader_errors_past_limit() {
        let data = [1u8; 100];
        let mut r = LimitedReader::new(&data[..], 100);
        let mut out = Vec::new();
        assert!(r.read_to_end(&mut out).is_ok());
        let mut r = LimitedReader::new(&data[..], 99);
        let mut out = Vec::new();
        assert!(r.read_to_end(&mut out).is_err());
    }

    #[test]
    fn gz_names() {
        assert_eq!(strip_gz("a.xml.gz"), "a.xml");
        assert_eq!(strip_gz("A.MML.GZ"), "A.MML");
        // tar is not supported: `.tgz` is not rewritten to a fake `.tar`.
        assert_eq!(strip_gz("x.tgz"), "x.tgz");
        assert_eq!(strip_gz("x.xml.gzip"), "x.xml");
        assert_eq!(strip_gz(".gz"), ".gz");
        assert_eq!(strip_gz("plain.xml"), "plain.xml");
    }
}
