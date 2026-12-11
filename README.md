# Azimuth

Azimuth is an open-source desktop application and CLI for parsing, querying, auditing, and visualizing mobile network configuration (CM) and performance (PM) data.

Working with multi-gigabyte RAN dumps usually means juggling slow scripts, Java runtimes, or external database servers. Azimuth brings those workflows into a single local-first native app built with Rust, Tauri, and embedded DuckDB—so your network data stays on your machine and runs fast without extra setup.

> **Note:** Azimuth is an open-source local-first tool. All parsing, DuckDB queries, auditing, and GIS rendering run directly on your machine with no external runtime dependencies.

## Key Features

### CM & PM Parsing
- Streaming parsers written in Rust that handle large dumps without loading whole files into memory.
- Transparent support for raw files, folders, and compressed archives (`.zip`, `.gz`, `.7z`).
- Flexible output targets: CSV (configurable delimiter and optional alphabetical column ordering), Parquet, or direct loading into DuckDB.

### Data Explorer & SQL Studio
- Browse parsed Managed Objects (MOs) with row counts and virtualized tables designed for millions of rows.
- Built-in SQL editor backed by DuckDB with MO and column autocomplete, query history, multiple tabs, and CSV/Excel export.
- Visual query builder for filtering and joining MOs without writing SQL by hand.

### Reports, Dashboards & Scripting
- Organize saved reports by category across three formats: tabular reports, interactive charts, and composite dashboards.
- Run local scripts (such as Python) directly against your workspace `.duckdb` database for custom engineering analysis.

### Network Baseline Audit & Parameter Library
- Maintain a searchable catalog of vendor parameters and MO definitions, either imported from CSV/Excel or generated automatically from loaded dumps.
- Validate live network data against a reference baseline, or diff two network snapshots side by side, with discrepancy summaries and Excel export.

### GIS & Radio Utilities
- GPU-accelerated map view for plotting sites and antenna sectors (azimuth, beamwidth, radius, band/technology) from CSV, Excel, or SQL queries.
- Interactive sector inspector, site/cell search, switchable basemaps, and point-to-point distance/azimuth measurement.
- Native KML/KMZ generator with polygonal antenna sectors grouped by technology, plus a multi-CSV to Excel workbook combiner.

### Command-Line Interface
- Companion CLI (`parse`, `inspect`, `convert`, `query`, `audit`, `bench`) for batch processing, headless automation, and repeatable pipelines.

## Supported Formats

| Vendor | Format | Domain | Status |
| --- | --- | --- | --- |
| Ericsson | BulkCM XML | CM | Supported |
| Huawei | CFGMML | CM | Supported |
| Huawei | GExport XML | CM | Supported |
| Nokia | RAML XML | CM | Supported |
| ZTE | BulkCM XML / XLSX / CSV | CM | Supported |
| Ericsson | CNAIv2 | CM | Supported |
| 3GPP / Multi-vendor | `measCollec` XML | PM | Supported |

## Architecture

Azimuth is structured as a Cargo workspace with a shared Rust core powering both the CLI and the desktop application:

```text
azimuth/
├── crates/
│   ├── core-parsers/   # Streaming Rust parsers and archive decompression
│   ├── core-engine/    # Embedded DuckDB engine, baseline diff, XLSX/KML export
│   └── cli/            # Standalone CLI for batch workflows and automation
└── apps/
    └── desktop/        # Tauri v2 desktop app (Rust backend + React/TypeScript UI)
```

- **Core & Desktop:** Rust, Tauri v2, Tokio, `quick-xml`, Rayon, embedded DuckDB, `rust_xlsxwriter`
- **UI:** React, TypeScript, Vite, Tailwind CSS, TanStack Table & Virtual, CodeMirror 6, Apache ECharts, MapLibre GL + Deck.gl
- **Local-first by design:** No accounts, no telemetry, no external database server, and no cloud uploads required.

## Quick Start

Prerequisites: Rust (stable), Node.js 20+, and `pnpm`. The first build compiles the bundled DuckDB C++ sources, which takes a few minutes and is cached afterwards.

### Desktop App

```bash
pnpm --dir apps/desktop install
pnpm --dir apps/desktop tauri dev     # run desktop app in development
pnpm --dir apps/desktop tauri build   # package native installer (.dmg / .msi / .AppImage / .deb)
```

### CLI Examples

```bash
# Inspect an archive or folder before parsing
cargo run -p azimuth-cli -- inspect ./network_dump.zip

# Parse with custom delimiter, UTF-8 BOM (Excel), and sorted columns
cargo run -p azimuth-cli -- parse ./network_dump.zip \
  -o ./out --delimiter semicolon --utf8-bom --column-order keys-first

# Parse directly into a DuckDB project and query with SQL
cargo run -p azimuth-cli -- parse ./network_dump.zip --db ./network.duckdb --snapshot 2026-01-15
cargo run -p azimuth-cli -- query ./network.duckdb "SELECT COUNT(*) FROM EUtranCellFDD"

# Convert cell data to Google Earth KMZ or combine multiple CSVs into Excel
cargo run -p azimuth-cli -- convert kml ./cells.csv -o ./network.kmz
cargo run -p azimuth-cli -- convert csv-to-xlsx ./out/*.csv -o ./workbook.xlsx

# Run a baseline audit or snapshot diff
cargo run -p azimuth-cli -- audit baseline ./network.duckdb --rules ./golden_rules.csv -o ./audit.xlsx
cargo run -p azimuth-cli -- audit diff ./network.duckdb --left cell_day1 --right cell_day2 -o ./diff.xlsx

# Run the built-in synthetic throughput benchmark
cargo run --release -p azimuth-cli -- bench --sites 1000 --cells-per-site 6
```

### Tests & Checks

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
pnpm --dir apps/desktop typecheck
pnpm --dir apps/desktop build
```

## Contributing

Contributions are welcome—especially vendor format documentation, synthetic test fixtures, bug reports, and workflow feedback.

Please never attach real operator dumps or production network data to issues or pull requests. All sample files and parser tests should use anonymized or synthetic data.

## License

Azimuth is licensed under the [Apache License 2.0](LICENSE).
