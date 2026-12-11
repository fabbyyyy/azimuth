//! Shared CLI helpers: project opening, progress line, tables and formatting.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Context;
use azimuth_engine::parsers::ParseProgress;
use azimuth_engine::{ProjectInfo, WorkspaceManager};
use serde::Serialize;

/// A project opened through an ephemeral app-config directory, so CLI runs
/// never touch the desktop app's recent-project list.
pub struct Project {
    // Field order matters: the workspace (and its connection) drops first.
    pub ws: WorkspaceManager,
    pub info: ProjectInfo,
    _config: tempfile::TempDir,
}

impl Project {
    /// Open an existing `.duckdb` project.
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        Self::open_or_create(path, false)
    }

    /// Open `path`, creating the project when `create` is set and it is missing.
    pub fn open_or_create(path: &Path, create: bool) -> anyhow::Result<Self> {
        let config = tempfile::tempdir().context("creating a temporary config directory")?;
        let ws = WorkspaceManager::new(config.path())?;
        let info = if path.is_file() {
            ws.open_project(path)
                .with_context(|| format!("opening project {}", path.display()))?
        } else if create {
            ws.create_project(path, None)
                .with_context(|| format!("creating project {}", path.display()))?
        } else {
            anyhow::bail!("project database {} does not exist", path.display());
        };
        Ok(Self {
            ws,
            info,
            _config: config,
        })
    }
}

/// Parse a delimiter flag: a single character or `tab`, `space`, `comma`,
/// `semicolon`, `pipe` (`\t` also accepted).
pub fn parse_delimiter(raw: &str) -> Result<char, String> {
    let lower = raw.to_ascii_lowercase();
    let c = match lower.as_str() {
        "tab" | "\\t" | "\t" => '\t',
        "space" | " " => ' ',
        "comma" => ',',
        "semicolon" | "semi" => ';',
        "pipe" => '|',
        _ => {
            let mut chars = raw.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => c,
                _ => {
                    return Err(format!(
                        "'{raw}' is not a single character or one of tab, space, comma, semicolon, pipe"
                    ))
                }
            }
        }
    };
    Ok(c)
}

/// Delimiter flag that also accepts `auto` (→ `None`).
pub fn parse_optional_delimiter(raw: &str) -> Result<Option<char>, String> {
    if raw.eq_ignore_ascii_case("auto") || raw.is_empty() {
        Ok(None)
    } else {
        parse_delimiter(raw).map(Some)
    }
}

/// Throttled single-line progress on stderr (only when stderr is a terminal).
pub struct ProgressLine {
    enabled: bool,
    last: Mutex<Option<Instant>>,
}

impl ProgressLine {
    pub fn new(quiet: bool) -> Self {
        Self {
            enabled: !quiet && std::io::stderr().is_terminal(),
            last: Mutex::new(None),
        }
    }

    pub fn update(&self, p: &ParseProgress) {
        if !self.enabled {
            return;
        }
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if last.is_some_and(|t| now.duration_since(t) < Duration::from_millis(100))
            && p.message.is_none()
        {
            return;
        }
        *last = Some(now);
        let file = p
            .current_file
            .as_ref()
            .and_then(|f| f.file_name())
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let msg = p.message.clone().unwrap_or(file);
        let line = truncate_chars(
            &format!(
                "{:>5.1}%  {:<10} {:>10} rows  {}",
                p.percent(),
                format!("{:?}", p.phase).to_lowercase(),
                p.rows_emitted,
                msg
            ),
            110,
        );
        let mut err = std::io::stderr().lock();
        let _ = write!(err, "\r\x1b[2K{line}");
        let _ = err.flush();
    }

    pub fn clear(&self) {
        if self.enabled {
            let mut err = std::io::stderr().lock();
            let _ = write!(err, "\r\x1b[2K");
            let _ = err.flush();
        }
    }
}

/// Pretty JSON to stdout.
pub fn print_json<T: Serialize + ?Sized>(value: &T) -> anyhow::Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

const MAX_CELL_WIDTH: usize = 48;

fn clip(s: &str) -> String {
    let flat: String = s
        .chars()
        .map(|c| {
            if c == '\n' || c == '\r' || c == '\t' {
                ' '
            } else {
                c
            }
        })
        .collect();
    if flat.chars().count() > MAX_CELL_WIDTH {
        let mut out: String = flat.chars().take(MAX_CELL_WIDTH - 1).collect();
        out.push('…');
        out
    } else {
        flat
    }
}

/// Render an aligned text table to stdout.
pub fn print_table<H: AsRef<str>>(headers: &[H], rows: &[Vec<String>]) {
    let headers: Vec<String> = headers.iter().map(|h| clip(h.as_ref())).collect();
    let rows: Vec<Vec<String>> = rows
        .iter()
        .map(|r| r.iter().map(|c| clip(c)).collect())
        .collect();
    let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for r in &rows {
        for (i, c) in r.iter().enumerate() {
            if i < widths.len() {
                widths[i] = widths[i].max(c.chars().count());
            }
        }
    }
    let line = |cells: &[String]| {
        let parts: Vec<String> = widths
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let c = cells.get(i).map(String::as_str).unwrap_or("");
                let pad = w.saturating_sub(c.chars().count());
                format!("{c}{}", " ".repeat(pad))
            })
            .collect();
        println!("  {}", parts.join("  ").trim_end());
    };
    line(&headers);
    let sep: Vec<String> = widths.iter().map(|w| "─".repeat(*w)).collect();
    println!("  {}", sep.join("  "));
    for r in &rows {
        line(r);
    }
}

pub fn fmt_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.2} {}", UNITS[u])
    }
}

/// `1234567` → `1,234,567`.
pub fn fmt_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// File name of a path (or the full path when it has none).
pub fn short_path(p: &Path) -> String {
    p.file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

/// Absolute version of a path for display/JSON (best effort).
pub fn absolute(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Keep at most `max` characters, always cutting on a char boundary (a byte
/// `String::truncate` panics on multi-byte UTF-8 file names).
fn truncate_chars(line: &str, max: usize) -> String {
    line.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_line_truncates_on_char_boundaries() {
        // 108 ASCII bytes, then multi-byte chars straddling byte 110.
        let line = format!("{}ééé日本語", "x".repeat(108));
        let out = truncate_chars(&line, 110);
        assert_eq!(out.chars().count(), 110);
        assert!(out.ends_with("éé"));
        // Wholly multi-byte input never panics.
        let wide = "日".repeat(200);
        assert_eq!(truncate_chars(&wide, 110).chars().count(), 110);
        assert_eq!(truncate_chars("short", 110), "short");
    }

    #[test]
    fn delimiters() {
        assert_eq!(parse_delimiter("tab").unwrap(), '\t');
        assert_eq!(parse_delimiter("SEMICOLON").unwrap(), ';');
        assert_eq!(parse_delimiter("|").unwrap(), '|');
        assert!(parse_delimiter("ab").is_err());
        assert_eq!(parse_optional_delimiter("auto").unwrap(), None);
    }

    #[test]
    fn formatting() {
        assert_eq!(fmt_count(1_234_567), "1,234,567");
        assert_eq!(fmt_count(12), "12");
        assert_eq!(fmt_bytes(512), "512 B");
        assert_eq!(fmt_bytes(1536), "1.50 KB");
        assert_eq!(clip("a\nb"), "a b");
    }
}
