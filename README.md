<div align="center">
  <img src="apps/desktop/src-tauri/icons/128x128@2x.png" alt="Azimuth icon" width="84" height="84" />
  <h1>Azimuth</h1>
  <p>
    <strong>Local-first desktop workbench and CLI for mobile network CM/PM parsing, SQL analytics, baseline auditing, and GIS visualization.</strong>
  </p>
  <p>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License: Apache-2.0" /></a>
    <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey.svg" alt="Platforms: macOS, Windows, Linux" />
    <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri%20v2%20%2B%20DuckDB-orange.svg" alt="Built with Rust, Tauri v2, and DuckDB" />
  </p>
</div>

---

Working with multi-gigabyte radio access network (RAN) dumps usually means juggling slow scripts, Java runtimes, or external database servers. **Azimuth** packs the full CM/PM engineering workflow into a single native desktop application and standalone CLI powered by Rust and embedded DuckDB.

Everything runs locally on your machine—no accounts, no cloud uploads, no external database setup, and no telemetry.

## Features

### Parse & Import
- **Streaming Rust parsers** with two-pass schema discovery and bounded file-handle pooling so multi-gigabyte dumps run fast with low memory overhead.
- **Transparent archive & folder expansion** for raw files, nested directories, `.zip`, `.gz`, `.7z`, and nested archives with path-traversal and size guards.
- **Pre-parse inspection** to auto-detect vendor format and preview Managed Objects (MOs), columns, and row counts before writing anything.
- **Full output customization**:
  - **7 output targets:** CSV, TSV, Parquet (ZSTD), Excel (`.xlsx`), DuckDB, CSV + DuckDB, and Parquet + DuckDB.
  - **Delimited formatting:** custom delimiter (comma, semicolon, tab, pipe, space, or custom character), quote character, quoting policy (`minimal`, `always`, `non-numeric`), `LF` / `CRLF` line endings, and optional UTF-8 BOM for Excel.
  - **Schema & filtering:** column ordering (`discovered`, `alphabetical`, `keys-first`), column casing (`original`, `lowercase`, `snake_case`), null representation, list separator, MO and column glob include/exclude filters, row caps, filename prefix/suffix, Huawei switch splitting (`A-1&B-0`), snapshot tagging, and reusable custom presets.

### Data Explorer
- Browse loaded MOs and views with instant schema inspection, column types, and row counts.
- Virtualized grid built for large tables with multi-column sorting, filter chips across 10 operators, global search, click-to-copy cells, and filtered CSV/Excel export.

### SQL Studio & Visual Query Builder
- Multi-tab DuckDB SQL editor with schema-aware MO/column autocomplete, execution history, keyboard execution (`⌘/Ctrl + Enter`), and export to CSV, Excel, Parquet, or JSON.
- Visual Query Builder for joining, filtering, grouping, and aggregating MOs without writing SQL by hand—with live generated SQL preview.

### Reports & Dashboards
- Organize reusable SQL-backed reports by category across three types: **tabular reports**, **interactive charts** (Apache ECharts), and **multi-widget composite dashboards**.
- Export report results to CSV, Excel, JSON, or Parquet.

### Script Studio
- Run local **Python** or **Shell** scripts directly against the active project database (`AZIMUTH_DB_PATH`).
- Safely hands off the DuckDB connection lock for scripts that need write access, with live output streaming, timeouts, and cancellation.

### Network Baseline Audit & Snapshot Diff
- **Baseline Audit:** import golden parameter rules from CSV or Excel, evaluate tables across 12 comparison operators (`=`, `!=`, `<`, `<=`, `>`, `>=`, `IN`, `NOT IN`, `REGEX`, `CONTAINS`, `IS NULL`, `IS NOT NULL`), inspect per-MO compliance rates, and export a 5-sheet Excel audit report.
- **Snapshot Diff:** compare two network snapshots row by row and cell by cell (added, removed, changed, and by-column summaries) with 4-sheet Excel export.

### TelecomLib
- Searchable reference catalog of vendor MOs and parameters with faceted filtering.
- Import definitions from CSV/Excel or **auto-generate** documentation directly from loaded dumps (observed types, distinct/null counts, min/max ranges, and sample values).

### GIS Map & Radio Utilities
- **GPU-accelerated sector map** (MapLibre GL + Deck.gl) for plotting sites and antenna sector wedges from CSV, Excel, or DuckDB SQL queries.
- Offline grid basemap by default (zero external network calls) with switchable tile styles, saved layers, interactive sector inspector, site/cell search, and geodesic point-to-point distance & bearing measurement.
- **KML / KMZ Generator:** export polygonal antenna sectors and site pins grouped by technology and band for Google Earth.
- **CSV → Excel Combiner:** merge multiple CSV/TSV files into a single formatted `.xlsx` workbook, one sheet per file.

### Companion CLI
- Standalone `azimuth` binary sharing the exact same Rust parsing and DuckDB engine for batch processing, scheduled jobs, and `--json` automation.

---

## Supported Formats

| Vendor | Format | Domain | Notes |
| --- | --- | --- | --- |
| Ericsson | BulkCM XML | CM | 3GPP `bulkCmConfigDataFile` XML |
| Huawei | CFGMML | CM | MML command scripts (`ADD` / `SET` / `MOD`), optional switch splitting |
| Huawei | GExport XML | CM | Compressed or raw GExport XML |
| Nokia | RAML XML | CM | `raml` / `cmData` XML with nested lists |
| ZTE | BulkCM XML / XLSX / CSV | CM | XML, Excel workbooks, and tabular exports |
| Ericsson | CNAIv2 | CM | Block-structured and tabular CNAIv2 dumps |
| 3GPP / Multi-vendor | `measCollec` XML | PM | Performance management counter collections |

All formats accept raw files, directories (recursively), `.gz`, `.zip`, `.7z`, and nested archives.

---

## Built-in Output Presets

Presets can be used directly from the desktop UI or via `--preset` in the CLI, and customized or saved as your own presets in Settings:

| Preset ID | Target | Details |
| --- | --- | --- |
| `standard-csv` | CSV | Comma-delimited, LF, minimal quoting |
| `excel-latam-semicolon` | CSV | Semicolon-delimited, CRLF, UTF-8 BOM for regional Excel |
| `space-delimited-sorted` | CSV | Space-delimited, alphabetical columns |
| `parquet-analytics` | Parquet | ZSTD-compressed columnar Parquet files |
| `duckdb-direct` | DuckDB | Streamed directly into the active `.duckdb` project |
| `excel-workbook` | XLSX | Single `.xlsx` workbook with one sheet per MO |

---

## Installation & Running

### Prerequisites
- **Rust** 1.94+ (stable toolchain)
- **Node.js** 20+ and **pnpm** (for the desktop frontend)
- Platform prerequisites for [Tauri v2](https://v2.tauri.app/start/prerequisites/) (Xcode Command Line Tools on macOS, WebView2 + Visual Studio C++ Build Tools on Windows, WebKitGTK + build-essential on Linux)

> **Note:** The first build compiles the bundled DuckDB C++ library from source, which takes a few minutes and is cached by Cargo afterwards.

### Run the Desktop App

```bash
git clone https://github.com/fabbyyyy/azimuth.git
cd azimuth

pnpm --dir apps/desktop install
pnpm --dir apps/desktop tauri dev
```

### Build Native Installers

```bash
pnpm --dir apps/desktop tauri build
```

Bundles are generated under `target/release/bundle/` (`.dmg` / `.app` on macOS, `.msi` / `.exe` on Windows, `.AppImage` / `.deb` on Linux).

### Install the Standalone CLI

```bash
cargo install --path crates/cli
azimuth --help
```

---

## CLI Usage

Every command supports `--json` for machine-readable output and `--verbose` for detailed logs.

```bash
# List supported vendor formats and built-in presets
azimuth formats

# Inspect an archive or folder before parsing
azimuth inspect ./network_dump.zip

# Parse with a preset or custom formatting options
azimuth parse ./network_dump.zip -o ./out --preset excel-latam-semicolon
azimuth parse ./network_dump.zip -o ./out \
  --delimiter pipe --column-order keys-first --column-casing snake-case \
  --include-mo "EUtranCell*,NRCell*"

# Parse directly into a DuckDB project with a snapshot tag
azimuth parse ./network_dump.zip --db ./network.duckdb --snapshot 2026-12-01

# Run SQL against a project database (stdout table, CSV, JSON, XLSX, or Parquet)
azimuth query ./network.duckdb "SELECT COUNT(*) AS cells FROM EUtranCellFDD"
azimuth query ./network.duckdb "SELECT * FROM EUtranCellFDD LIMIT 500" --format xlsx -o ./cells.xlsx

# Run a baseline audit or compare two snapshot tables
azimuth audit baseline ./network.duckdb --rules ./golden_rules.csv --snapshot 2026-12-01 -o ./audit.xlsx
azimuth audit diff ./network.duckdb --left EUtranCellFDD__day1 --right EUtranCellFDD__day2 -o ./diff.xlsx

# Convert site tables to Google Earth KMZ, combine CSVs into Excel, or convert to Parquet
azimuth convert kml ./sites.csv -o ./network.kmz --group-by-band --labels
azimuth convert csv-to-xlsx ./out/*.csv -o ./workbook.xlsx
azimuth convert to-parquet ./out/EUtranCellFDD.csv -o ./EUtranCellFDD.parquet

# Run the built-in synthetic throughput benchmark
azimuth bench --vendor bulkcm --sites 1000 --cells-per-site 6 --format duckdb
```

---

## Keyboard Shortcuts (Desktop)

| Shortcut | Action |
| --- | --- |
| `⌘K` / `Ctrl+K` | Open Command Palette |
| `⌘1` – `⌘9` / `Ctrl+1` – `Ctrl+9` | Switch between modules |
| `⌘B` / `Ctrl+B` | Toggle sidebar |
| `⌘J` / `Ctrl+J` | Toggle Jobs & Logs drawer |
| `⌘O` / `Ctrl+O` | Open or switch project |
| `⌘,` / `Ctrl+,` | Open Settings |
| `⌘Enter` / `Ctrl+Enter` | Run SQL query or script |

---

## Architecture

Azimuth is organized as a Cargo workspace where a shared Rust core powers both the CLI and the Tauri v2 desktop application:

```text
azimuth/
├── crates/
│   ├── core-parsers/   # Streaming parsers, archive extraction, output writers & presets
│   ├── core-engine/    # Embedded DuckDB workspace, SQL/reports/scripts, baseline audit, GIS & KML/XLSX export
│   └── cli/            # Standalone `azimuth` binary
└── apps/
    └── desktop/
        ├── src-tauri/  # Tauri v2 host & IPC command bridge
        └── src/        # React 19 + TypeScript + Tailwind v4 desktop UI
```

- **Backend & Core:** Rust, Tauri v2, Tokio, Rayon, `quick-xml`, embedded DuckDB (`parquet`, `json`, `chrono`), `calamine`, `rust_xlsxwriter`, `zip`, `flate2`, `sevenz-rust2`
- **Desktop UI:** React 19, TypeScript, Vite, Tailwind CSS v4, TanStack Table & Virtual, CodeMirror 6, Apache ECharts, MapLibre GL + Deck.gl

---

## Development & Testing

```bash
# Run the full Rust test suite
cargo test --workspace

# Lint Rust crates with zero warnings
cargo clippy --workspace --all-targets -- -D warnings

# Type-check and build the desktop frontend
pnpm --dir apps/desktop run typecheck
pnpm --dir apps/desktop run build
```

---

## Contributing

Contributions are welcome—including vendor format edge cases, parser improvements, synthetic test fixtures, bug reports, and UX suggestions.

> **Important:** Never attach real operator dumps, subscriber information, or confidential network data to issues or pull requests. All test fixtures and reproduction samples must be synthetic or thoroughly anonymized.

## License

Azimuth is open-source software licensed under the [Apache License 2.0](LICENSE).
