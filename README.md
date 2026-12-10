# Azimuth

Azimuth is an open-source desktop application and CLI for parsing, querying, auditing, and visualizing mobile network configuration (CM) and performance (PM) data.

Working with multi-gigabyte RAN dumps usually means juggling slow scripts, Java runtimes, or external database servers. Azimuth brings those workflows into a single local-first native app built with Rust, Tauri, and embedded DuckDB—so your network data stays on your machine and runs fast without extra setup.

> **Status:** Azimuth is in active early development. The core workspace, streaming parsers, and CLI are currently being built.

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
- Companion CLI (`parse`, `inspect`, `convert`) for batch processing, headless automation, and repeatable pipelines.

## Supported Formats

| Vendor | Format | Domain | Status |
| --- | --- | --- | --- |
| Ericsson | BulkCM XML | CM | Priority |
| Huawei | CFGMML | CM | Priority |
| Huawei | GExport XML | CM | Priority |
| Nokia | RAML XML | CM | Planned |
| ZTE | BulkCM / XLS | CM | Planned |
| Ericsson | CNAIv2 | CM | Planned |
| 3GPP / Multi-vendor | `measCollec` XML | PM | Planned |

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

## Development

Prerequisites: Rust (stable), Node.js 20+, and pnpm. The first build compiles the bundled DuckDB C++ sources, which takes a few minutes.

```bash
# Rust workspace
cargo test --workspace            # parsers contract, engine (DuckDB workspace + jobs), CLI
cargo run -p azimuth-cli -- --help

# Desktop app (Tauri v2 + React)
pnpm --dir apps/desktop install
pnpm --dir apps/desktop tauri dev   # launches the desktop app
pnpm --dir apps/desktop typecheck
```

## Contributing

Contributions are welcome—especially vendor format documentation, synthetic test fixtures, bug reports, and workflow feedback.

Please never attach real operator dumps or production network data to issues or pull requests. All sample files and parser tests should use anonymized or synthetic data.

## License

Azimuth is licensed under the [Apache License 2.0](LICENSE).
