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
| Ericsson | BulkCM XML | CM | Phase 1 (Up next) |
| Huawei | CFGMML | CM | Phase 1 (Up next) |
| Huawei | GExport XML | CM | Phase 1 (Up next) |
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

## Roadmap

- [ ] **Phase 0 — Foundation:** Cargo workspace, Tauri v2 desktop shell, embedded DuckDB project storage, and background job runner with live progress and cancellation.
- [ ] **Phase 1 — Core Parsers & CLI:** Streaming parsers for Ericsson BulkCM, Huawei CFGMML, and Huawei GExport XML, along with the `azimuth` CLI (`parse`, `inspect`, `convert`).
- [ ] **Phase 2 — Parse & Import + Data Explorer:** Drag-and-drop parsing workflow, fast DuckDB ingestion, and virtualized MO table browser.
- [ ] **Phase 3 — SQL Studio, Reports & Scripting:** CodeMirror SQL editor, visual query builder, tabular/chart/dashboard reports, and local script runner.
- [ ] **Phase 4 — Baseline Audit & Parameter Library:** Searchable parameter reference, baseline rule auditing, and snapshot-to-snapshot diffing.
- [ ] **Phase 5 — GIS & Utilities:** GPU-rendered antenna sector map, native KML/KMZ generator, and multi-CSV to Excel combiner.
- [ ] **Phase 6 — Extended Vendors & Releases:** Nokia RAML, ZTE, Ericsson CNAIv2, 3GPP PM `measCollec`, large-dump benchmarks, and installers for macOS, Windows, and Linux.

## Contributing

Contributions are welcome—especially vendor format documentation, synthetic test fixtures, bug reports, and workflow feedback.

Please never attach real operator dumps or production network data to issues or pull requests. All sample files and parser tests should use anonymized or synthetic data.

## License

Azimuth is open-source software. A license file will be added prior to the first tagged release.
