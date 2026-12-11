import type { LucideIcon } from "lucide-react";
import {
  BookOpen,
  CodeXml,
  FileChartColumn,
  FileInput,
  Map,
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
  | "utilities";

export interface ModuleDef {
  id: ModuleId;
  label: string;
  icon: LucideIcon;
  group: "Data" | "Analysis" | "Reference";
  description: string;
}

export const MODULES: ModuleDef[] = [
  {
    id: "parse",
    label: "Parse & Import",
    icon: FileInput,
    group: "Data",
    description: "Vendor CM/PM dumps to CSV, Parquet, Excel or DuckDB",
  },
  {
    id: "explorer",
    label: "Data Explorer",
    icon: Table2,
    group: "Data",
    description: "Imported MOs and tables",
  },
  {
    id: "sql",
    label: "SQL Studio",
    icon: SquareTerminal,
    group: "Data",
    description: "DuckDB query editor",
  },
  {
    id: "reports",
    label: "Reports",
    icon: FileChartColumn,
    group: "Analysis",
    description: "Reports, charts and dashboards",
  },
  {
    id: "scripts",
    label: "Script Studio",
    icon: CodeXml,
    group: "Analysis",
    description: "Python scripts against the project database",
  },
  {
    id: "baseline",
    label: "Baseline Audit",
    icon: ShieldCheck,
    group: "Analysis",
    description: "Parameter audit and snapshot diff",
  },
  {
    id: "telecomlib",
    label: "TelecomLib",
    icon: BookOpen,
    group: "Reference",
    description: "Vendor MO and parameter catalog",
  },
  {
    id: "gis",
    label: "GIS Map",
    icon: Map,
    group: "Reference",
    description: "Sites and sectors by azimuth, beamwidth and band",
  },
  {
    id: "utilities",
    label: "Utilities",
    icon: Wrench,
    group: "Reference",
    description: "KML/KMZ, CSV to Excel, radio helpers",
  },
];

export const MODULE_BY_ID = Object.fromEntries(MODULES.map((m) => [m.id, m])) as Record<ModuleId, ModuleDef>;
