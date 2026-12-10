import type { LucideIcon } from "lucide-react";
import {
  BookOpen,
  CodeXml,
  FileChartColumn,
  FileInput,
  Map,
  Settings,
  ShieldCheck,
  SquareTerminal,
  Table2,
  Wrench,
} from "lucide-react";

export type ModuleId =
  | "parse"
  | "explorer"
  | "sql"
  | "reports"
  | "scripts"
  | "audit"
  | "telecomlib"
  | "gis"
  | "utilities"
  | "settings";

export interface ModuleDef {
  id: ModuleId;
  label: string;
  icon: LucideIcon;
  group: "Data" | "Analysis" | "Reference" | "App";
  description: string;
  /** Planned capabilities, shown until the module ships. */
  roadmap: string[];
  phase: number;
}

export const MODULES: ModuleDef[] = [
  {
    id: "parse",
    label: "Parse & Import",
    icon: FileInput,
    group: "Data",
    phase: 1,
    description: "Stream vendor CM/PM dumps from files, folders and archives into CSV, Parquet, Excel or DuckDB.",
    roadmap: [
      "Ericsson BulkCM, Huawei CFGMML/GExport, Nokia RAML, ZTE, CNAIv2, measCollec",
      "Transparent .zip / .gz / .7z extraction",
      "Output presets: delimiter, quoting, column order & casing, MO filters",
      "Snapshot-tagged loads into the project database",
    ],
  },
  {
    id: "explorer",
    label: "Data Explorer",
    icon: Table2,
    group: "Data",
    phase: 2,
    description: "Browse imported MOs with row counts and virtualized tables built for millions of rows.",
    roadmap: ["MO tree with row/column counts", "Virtualized grid with filters & sorting", "Export to CSV / Excel"],
  },
  {
    id: "sql",
    label: "SQL Studio",
    icon: SquareTerminal,
    group: "Data",
    phase: 2,
    description: "Query the embedded DuckDB database with autocomplete, history and multiple tabs.",
    roadmap: ["MO & column autocomplete", "Query history and saved snippets", "Visual query builder"],
  },
  {
    id: "reports",
    label: "Reports",
    icon: FileChartColumn,
    group: "Analysis",
    phase: 3,
    description: "Organize tabular reports, charts and dashboards by category.",
    roadmap: ["Report categories", "ECharts visualizations", "Composite dashboards"],
  },
  {
    id: "scripts",
    label: "Script Studio",
    icon: CodeXml,
    group: "Analysis",
    phase: 3,
    description: "Run local Python scripts against the project database for custom analysis.",
    roadmap: ["Python editor", "Safe database hand-off while scripts run", "Captured stdout/stderr in Jobs"],
  },
  {
    id: "audit",
    label: "Baseline Audit",
    icon: ShieldCheck,
    group: "Analysis",
    phase: 4,
    description: "Validate live parameters against baselines or diff two snapshots.",
    roadmap: ["Baseline rule sets", "Snapshot diff", "Discrepancy summary & Excel export"],
  },
  {
    id: "telecomlib",
    label: "TelecomLib",
    icon: BookOpen,
    group: "Reference",
    phase: 4,
    description: "Searchable catalog of vendor MOs and parameters.",
    roadmap: ["Import from CSV / Excel", "Auto-generate from loaded dumps", "Ranges, defaults & samples"],
  },
  {
    id: "gis",
    label: "GIS Map",
    icon: Map,
    group: "Reference",
    phase: 5,
    description: "GPU-accelerated map of sites and sectors by azimuth, beamwidth and band.",
    roadmap: ["Sector rendering with deck.gl", "Site/cell search & inspector", "Distance & azimuth measurement"],
  },
  {
    id: "utilities",
    label: "Utilities",
    icon: Wrench,
    group: "Reference",
    phase: 5,
    description: "KML/KMZ generator, CSV to Excel combiner and radio helpers.",
    roadmap: ["KML/KMZ sectors by technology", "Multi-CSV → workbook combiner"],
  },
  {
    id: "settings",
    label: "Settings",
    icon: Settings,
    group: "App",
    phase: 0,
    description: "Application info, output presets and preferences.",
    roadmap: [],
  },
];

export const MODULE_BY_ID = Object.fromEntries(MODULES.map((m) => [m.id, m])) as Record<ModuleId, ModuleDef>;
