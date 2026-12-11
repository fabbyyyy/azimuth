import { CircleCheck } from "lucide-react";
import type { VendorFormatInfo } from "@/lib/types";

/** Vendor formats reported by the backend; every registered parser is fully supported. */
export function FormatsTable({ formats }: { formats: VendorFormatInfo[] }) {
  return (
    <table className="w-full text-left text-[12.5px]">
      <thead className="text-[11px] text-faint">
        <tr className="border-b border-line">
          <th className="px-4 py-2 font-medium">Vendor</th>
          <th className="px-4 py-2 font-medium">Format</th>
          <th className="px-4 py-2 font-medium">Domain</th>
          <th className="px-4 py-2 font-medium">Identifier</th>
          <th className="px-4 py-2 font-medium">Status</th>
        </tr>
      </thead>
      <tbody className="divide-y divide-line">
        {formats.map((f) => (
          <tr key={f.id}>
            <td className="px-4 py-2">{f.vendor ?? "Multi-vendor"}</td>
            <td className="px-4 py-2 font-medium">{f.label}</td>
            <td className="px-4 py-2 text-muted uppercase">{f.domain ?? "—"}</td>
            <td className="selectable px-4 py-2 font-mono text-[11.5px] text-muted">{f.id}</td>
            <td className="px-4 py-2">
              <span className="inline-flex items-center gap-1 text-[11.5px] font-medium text-ok">
                <CircleCheck className="size-3.5" /> Supported
              </span>
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
