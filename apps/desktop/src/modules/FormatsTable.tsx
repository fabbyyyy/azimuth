import type { VendorFormatInfo } from "@/lib/types";

export function FormatsTable({ formats }: { formats: VendorFormatInfo[] }) {
  return (
    <div className="overflow-hidden rounded-lg border border-line bg-panel">
      <div className="border-b border-line px-4 py-2.5 text-[12px] font-medium text-muted">Supported formats</div>
      <table className="w-full text-left text-[12.5px]">
        <thead className="text-[11px] text-faint">
          <tr className="border-b border-line">
            <th className="px-4 py-2 font-medium">Vendor</th>
            <th className="px-4 py-2 font-medium">Format</th>
            <th className="px-4 py-2 font-medium">Domain</th>
            <th className="px-4 py-2 font-medium">Identifier</th>
          </tr>
        </thead>
        <tbody className="divide-y divide-line">
          {formats.map((f) => (
            <tr key={f.id}>
              <td className="px-4 py-2">{f.vendor ?? "Multi-vendor"}</td>
              <td className="px-4 py-2 font-medium">{f.label}</td>
              <td className="px-4 py-2 uppercase text-muted">{f.domain}</td>
              <td className="selectable px-4 py-2 font-mono text-[11.5px] text-muted">{f.id}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
