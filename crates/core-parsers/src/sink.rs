//! Streaming row sinks.
//!
//! Parsers never write files directly: after schema discovery they call
//! [`RowSink::register_mo`] once per output table, then stream aligned rows
//! through [`RowSink::write_row`], and finally [`RowSink::finish`].
//!
//! - [`FileOutputSink`](crate::writer::FileOutputSink) writes CSV/TSV/XLSX files,
//! - [`MemorySink`] collects tables in memory (previews, tests),
//! - [`TeeSink`] fans rows out to several sinks (e.g. DuckDB *and* Parquet),
//! - `azimuth-engine` implements its own sinks to load DuckDB/Parquet directly.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::error::ParserError;

/// Destination for parsed, schema-aligned rows.
pub trait RowSink: Send {
    /// Declare an output table and its final (ordered, filtered, cased) columns.
    fn register_mo(&mut self, mo_name: &str, columns: &[String]) -> Result<(), ParserError>;

    /// Append one row; `values` is aligned with the registered columns and
    /// `None` marks a missing value.
    fn write_row(&mut self, mo_name: &str, values: &[Option<String>]) -> Result<(), ParserError>;

    /// Flush everything and return the files produced (if any).
    fn finish(&mut self) -> Result<Vec<PathBuf>, ParserError>;

    /// Output file backing an MO, when the sink writes one file per MO.
    fn output_path(&self, mo_name: &str) -> Option<PathBuf> {
        let _ = mo_name;
        None
    }

    /// Drain non-fatal warnings (skipped existing files, truncated sheets...).
    fn take_warnings(&mut self) -> Vec<String> {
        Vec::new()
    }
}

impl<S: RowSink + ?Sized> RowSink for Box<S> {
    fn register_mo(&mut self, mo_name: &str, columns: &[String]) -> Result<(), ParserError> {
        (**self).register_mo(mo_name, columns)
    }
    fn write_row(&mut self, mo_name: &str, values: &[Option<String>]) -> Result<(), ParserError> {
        (**self).write_row(mo_name, values)
    }
    fn finish(&mut self) -> Result<Vec<PathBuf>, ParserError> {
        (**self).finish()
    }
    fn output_path(&self, mo_name: &str) -> Option<PathBuf> {
        (**self).output_path(mo_name)
    }
    fn take_warnings(&mut self) -> Vec<String> {
        (**self).take_warnings()
    }
}

/// One table collected by [`MemorySink`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MemoryTable {
    pub name: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
}

impl MemoryTable {
    /// Index of a column by exact name.
    pub fn column_index(&self, column: &str) -> Option<usize> {
        self.columns.iter().position(|c| c == column)
    }

    /// Value of `column` in row `row` (`None` if missing).
    pub fn value(&self, row: usize, column: &str) -> Option<&str> {
        let i = self.column_index(column)?;
        self.rows.get(row)?.get(i)?.as_deref()
    }
}

/// Collects every table in memory, preserving registration order.
#[derive(Debug, Clone, Default)]
pub struct MemorySink {
    tables: Vec<MemoryTable>,
    index: HashMap<String, usize>,
    finished: bool,
}

impl MemorySink {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tables(&self) -> &[MemoryTable] {
        &self.tables
    }

    pub fn into_tables(self) -> Vec<MemoryTable> {
        self.tables
    }

    pub fn table(&self, mo_name: &str) -> Option<&MemoryTable> {
        self.index.get(mo_name).map(|&i| &self.tables[i])
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }
}

impl RowSink for MemorySink {
    fn register_mo(&mut self, mo_name: &str, columns: &[String]) -> Result<(), ParserError> {
        if let Some(&i) = self.index.get(mo_name) {
            if self.tables[i].columns != columns {
                return Err(ParserError::Output(format!(
                    "MO '{mo_name}' registered twice with different columns"
                )));
            }
            return Ok(());
        }
        self.index.insert(mo_name.to_string(), self.tables.len());
        self.tables.push(MemoryTable {
            name: mo_name.to_string(),
            columns: columns.to_vec(),
            rows: Vec::new(),
        });
        Ok(())
    }

    fn write_row(&mut self, mo_name: &str, values: &[Option<String>]) -> Result<(), ParserError> {
        let i = *self
            .index
            .get(mo_name)
            .ok_or_else(|| ParserError::Output(format!("MO '{mo_name}' was not registered")))?;
        let table = &mut self.tables[i];
        if values.len() != table.columns.len() {
            return Err(ParserError::Output(format!(
                "row for '{mo_name}' has {} values, expected {}",
                values.len(),
                table.columns.len()
            )));
        }
        table.rows.push(values.to_vec());
        Ok(())
    }

    fn finish(&mut self) -> Result<Vec<PathBuf>, ParserError> {
        self.finished = true;
        Ok(Vec::new())
    }
}

/// Forwards every call to several sinks (e.g. DuckDB loader + Parquet writer).
pub struct TeeSink {
    sinks: Vec<Box<dyn RowSink>>,
}

impl TeeSink {
    pub fn new(sinks: Vec<Box<dyn RowSink>>) -> Self {
        Self { sinks }
    }

    pub fn into_inner(self) -> Vec<Box<dyn RowSink>> {
        self.sinks
    }
}

impl RowSink for TeeSink {
    fn register_mo(&mut self, mo_name: &str, columns: &[String]) -> Result<(), ParserError> {
        self.sinks
            .iter_mut()
            .try_for_each(|s| s.register_mo(mo_name, columns))
    }

    fn write_row(&mut self, mo_name: &str, values: &[Option<String>]) -> Result<(), ParserError> {
        self.sinks
            .iter_mut()
            .try_for_each(|s| s.write_row(mo_name, values))
    }

    fn finish(&mut self) -> Result<Vec<PathBuf>, ParserError> {
        let mut out = Vec::new();
        for s in &mut self.sinks {
            out.extend(s.finish()?);
        }
        Ok(out)
    }

    fn output_path(&self, mo_name: &str) -> Option<PathBuf> {
        self.sinks.iter().find_map(|s| s.output_path(mo_name))
    }

    fn take_warnings(&mut self) -> Vec<String> {
        self.sinks
            .iter_mut()
            .flat_map(|s| s.take_warnings())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_sink_roundtrip() {
        let mut s = MemorySink::new();
        s.register_mo("A", &["x".into(), "y".into()]).unwrap();
        s.write_row("A", &[Some("1".into()), None]).unwrap();
        assert!(s.write_row("A", &[None]).is_err());
        assert!(s.write_row("B", &[None]).is_err());
        s.finish().unwrap();
        let t = s.table("A").unwrap();
        assert_eq!(t.value(0, "x"), Some("1"));
        assert_eq!(t.value(0, "y"), None);
    }

    #[test]
    fn tee_forwards() {
        let mut tee = TeeSink::new(vec![
            Box::new(MemorySink::new()),
            Box::new(MemorySink::new()),
        ]);
        tee.register_mo("A", &["x".into()]).unwrap();
        tee.write_row("A", &[Some("1".into())]).unwrap();
        assert!(tee.finish().unwrap().is_empty());
    }
}
