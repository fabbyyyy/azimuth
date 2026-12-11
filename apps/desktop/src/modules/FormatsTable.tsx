import { CircleCheck } from "lucide-react";
import { Badge, DataTable } from "@/components/ui/controls";
import type { VendorFormatInfo } from "@/lib/types";

/** Vendor formats reported by the backend; every registered parser is fully supported. */
export function FormatsTable({ formats, className }: { formats: VendorFormatInfo[]; className?: string }) {
  return (
    <DataTable
      className={className ?? "rounded-none border-0"}
      tableClassName="[&_td:first-child]:pl-4 [&_th:first-child]:pl-4 [&_td:last-child]:pr-4 [&_th:last-child]:pr-4"
    >
      <thead>
        <tr>
          <th>Vendor</th>
          <th>Format</th>
          <th>Domain</th>
          <th>Identifier</th>
          <th className="text-right">Status</th>
        </tr>
      </thead>
      <tbody>
        {formats.map((f) => (
          <tr key={f.id}>
            <td>{f.vendor ?? <span className="text-muted">Multi-vendor</span>}</td>
            <td className="font-medium">{f.label}</td>
            <td>
              {f.domain ? (
                <Badge className="uppercase">{f.domain}</Badge>
              ) : (
                <span className="text-faint">—</span>
              )}
            </td>
            <td className="selectable font-mono text-[11.5px] text-muted">{f.id}</td>
            <td className="text-right">
              <Badge tone="ok">
                <CircleCheck className="size-3" /> Supported
              </Badge>
            </td>
          </tr>
        ))}
      </tbody>
    </DataTable>
  );
}
