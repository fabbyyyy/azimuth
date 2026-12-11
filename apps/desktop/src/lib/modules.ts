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
  | "baseline"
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
}

export const MODULES: ModuleDef[] = [
  {
    id: "parse",
    label: "Parse & Import",
    icon: FileInput,
    group: "Data",
    description: "Stream vendor CM/PM dumps from files, folders and archives into CSV, Parquet, Excel or DuckDB.",
  },
  {
    id: "explorer",
    label: "Data Explorer",
    icon: Table2,
    group: "Data",
    description: "Browse imported MOs with row counts and virtualized tables built for millions of rows.",
  },
  {
    id: "sql",
    label: "SQL Studio",
    icon: SquareTerminal,
    group: "Data",
    description: "Query the embedded DuckDB database with autocomplete, history and multiple tabs.",
  },
  {
    id: "reports",
    label: "Reports",
    icon: FileChartColumn,
    group: "Analysis",
    description: "Organize tabular reports, charts and dashboards by category.",
  },
  {
    id: "scripts",
    label: "Script Studio",
    icon: CodeXml,
    group: "Analysis",
    description: "Run local Python scripts against the project database for custom analysis.",
  },
  {
    id: "baseline",
    label: "Baseline Audit",
    icon: ShieldCheck,
    group: "Analysis",
    description: "Validate live parameters against baselines or diff two snapshots.",
  },
  {
    id: "telecomlib",
    label: "TelecomLib",
    icon: BookOpen,
    group: "Reference",
    description: "Searchable catalog of vendor MOs and parameters.",
  },
  {
    id: "gis",
    label: "GIS Map",
    icon: Map,
    group: "Reference",
    description: "GPU-accelerated map of sites and sectors by azimuth, beamwidth and band.",
  },
  {
    id: "utilities",
    label: "Utilities",
    icon: Wrench,
    group: "Reference",
    description: "KML/KMZ generator, CSV to Excel combiner and radio helpers.",
  },
  {
    id: "settings",
    label: "Settings",
    icon: Settings,
    group: "App",
    description: "Application info, output presets and preferences.",
  },
];

export const MODULE_BY_ID = Object.fromEntries(MODULES.map((m) => [m.id, m])) as Record<ModuleId, ModuleDef>;
