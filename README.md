<p align="center">
  <a href="https://github.com/fabbyyyy/azimuth/releases">
    <img src="./apps/desktop/src-tauri/icons/128x128@2x.png" width="84" height="84" alt="Azimuth icon" />
  </a>
</p>

<h1 align="center">Azimuth</h1>

<p align="center">The open-source, local-first workbench for mobile network CM/PM analytics.</p>

<p align="center">
  <a href="https://github.com/fabbyyyy/azimuth/releases/latest"><strong>Download</strong></a> ·
  <a href="#command-line">CLI</a> ·
  <a href="#supported-formats">Supported Formats</a> ·
  <a href="./docs/RELEASING.md">Releasing</a> ·
  <a href="https://github.com/fabbyyyy/azimuth/issues">Issues</a>
</p>

<p align="center">
  <img src="./.github/readme/hero.png" width="100%" alt="Azimuth desktop application showing Parse & Import with output customization" />
</p>

Azimuth parses multi-gigabyte mobile network configuration (CM) and performance (PM) dumps, loads them into an embedded DuckDB database, and gives radio access network (RAN) engineers one fast native interface for SQL queries, baseline audits, scripting, and GIS visualization.

Everything runs locally on your machine with Rust, Tauri v2, and embedded DuckDB—no Java runtimes, no external database servers, no cloud uploads, and no telemetry.

## What you get

- **Streaming multi-vendor parsers.** Parse Ericsson, Huawei, Nokia, ZTE, and 3GPP PM dumps directly from raw files, nested folders, `.zip`, `.gz`, or `.7z` archives without loading whole dumps into memory.
- **Full output customization.** Export to CSV, TSV, ZSTD Parquet, Excel (`.xlsx`), or directly into DuckDB with custom delimiters, quoting, UTF-8 BOM, column ordering/casing, MO/column glob filters, Huawei switch splitting, and reusable presets.
- **Data Explorer & SQL Studio.** Browse millions of MO rows in a virtualized grid, write DuckDB SQL with schema-aware autocomplete across multiple tabs, or build joins and aggregations visually.
- **Reports & local scripting.** Save tabular reports, interactive ECharts visualizations, and composite dashboards, or run local Python and shell scripts directly against the open `.duckdb` workspace.
- **Baseline Audit & Snapshot Diff.** Import golden parameter rules from CSV/Excel, audit live MOs across 12 operators, diff snapshots cell by cell, and export structured multi-sheet Excel reports.
- **TelecomLib & GPU GIS.** Auto-generate a searchable parameter dictionary from your dumps, plot antenna sector wedges on an offline-ready MapLibre + Deck.gl map, measure geodesic distances/bearings, and export Google Earth KML/KMZ files.
- **Desktop + CLI.** Use the native macOS, Windows, and Linux desktop app or automate batch pipelines with the standalone `azimuth` CLI sharing the same Rust core.

## Install

### Desktop app

Download the latest installer from [GitHub Releases](https://github.com/fabbyyyy/azimuth/releases/latest):

| Platform | Architecture | Download |
| --- | --- | --- |
| **macOS** | Apple Silicon (M1–M4) | `Azimuth-<version>-macos-arm64.dmg` |
| **macOS** | Intel (x64) | `Azimuth-<version>-macos-x64.dmg` |
| **Windows** | x64 | `Azimuth-<version>-windows-x64-setup.exe` or `.msi` |
| **Linux** | x86_64 | `Azimuth-<version>-linux-x86_64.AppImage` or `.deb` |

> **First launch (unsigned open-source builds):** On macOS, if Gatekeeper blocks the first launch, run `xattr -cr /Applications/Azimuth.app` once. On Windows, click **More info → Run anyway** in SmartScreen.

### Command line

Install the standalone `azimuth` binary on macOS or Linux:

```bash
curl -fsSL https://raw.githubusercontent.com/fabbyyyy/azimuth/main/scripts/install.sh | sh
```

On Windows (PowerShell):

```powershell
irm https://raw.githubusercontent.com/fabbyyyy/azimuth/main/scripts/install.ps1 | iex
```

Or build from source with Cargo: `cargo install --path crates/cli`.

```bash
# Inspect an archive or folder before parsing
azimuth inspect ./network_dump.zip

# Parse with a built-in preset or custom formatting
azimuth parse ./network_dump.zip -o ./out --preset excel-latam-semicolon
azimuth parse ./network_dump.zip --db ./network.duckdb --snapshot 2026-12-01

# Query DuckDB and export results
azimuth query ./network.duckdb "SELECT COUNT(*) FROM EUtranCellFDD"

# Audit against golden rules, diff snapshots, or export Google Earth KMZ
azimuth audit baseline ./network.duckdb --rules ./golden_rules.csv -o ./audit.xlsx
azimuth audit diff ./network.duckdb --left cell_day1 --right cell_day2 -o ./diff.xlsx
azimuth convert kml ./sites.csv -o ./network.kmz --group-by-band --labels
```

Every CLI command supports `--json` for scripting and automation.

## Supported formats

| Vendor | Format | Domain |
| --- | --- | --- |
| Ericsson | BulkCM XML | CM |
| Huawei | CFGMML | CM |
| Huawei | GExport XML | CM |
| Nokia | RAML XML | CM |
| ZTE | BulkCM XML / XLSX / CSV | CM |
| Ericsson | CNAIv2 | CM |
| 3GPP / Multi-vendor | `measCollec` XML | PM |

All formats accept raw files, folders (recursively), `.gz`, `.zip`, `.7z`, and nested archives.

## Build from source

Prerequisites: Rust 1.94+, Node.js 20+, `pnpm`, and the [Tauri v2 system prerequisites](https://v2.tauri.app/start/prerequisites/). The first build compiles the bundled DuckDB C++ sources and caches them afterwards.

```bash
git clone https://github.com/fabbyyyy/azimuth.git
cd azimuth

pnpm --dir apps/desktop install
pnpm --dir apps/desktop tauri dev     # run desktop app in development
pnpm --dir apps/desktop tauri build   # build native installer
```

Run checks and tests:

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
pnpm --dir apps/desktop run typecheck
pnpm --dir apps/desktop run build
```

See [docs/RELEASING.md](./docs/RELEASING.md) for cutting releases and packaging details.

## Contributing

Contributions are welcome—especially parser edge cases, synthetic test fixtures, bug reports, and UX improvements.

Never attach real operator dumps or production network data to issues or pull requests. All sample files and tests must use synthetic or anonymized data.

## License

Azimuth is open-source software licensed under the [Apache License 2.0](./LICENSE).
