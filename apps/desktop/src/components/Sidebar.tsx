import { PanelLeftClose, PanelLeftOpen } from "lucide-react";
import { MODULES, type ModuleDef, type ModuleId } from "@/lib/modules";
import { cn, modKey } from "@/lib/utils";

interface Props {
  active: ModuleId;
  collapsed: boolean;
  onSelect: (id: ModuleId) => void;
  onToggleCollapsed: () => void;
}

const GROUPS: ModuleDef["group"][] = ["Data", "Analysis", "Reference"];

export function Sidebar({ active, collapsed, onSelect, onToggleCollapsed }: Props) {
  const settings = MODULES.find((m) => m.id === "settings")!;

  const item = (m: ModuleDef) => {
    const index = MODULES.indexOf(m);
    const shortcut = index < 9 ? `${modKey}${index + 1}` : undefined;
    const isActive = m.id === active;
    return (
      <button
        key={m.id}
        type="button"
        onClick={() => onSelect(m.id)}
        title={collapsed ? `${m.label}${shortcut ? `  ${shortcut}` : ""}` : undefined}
        aria-current={isActive ? "page" : undefined}
        className={cn(
          "group flex h-8 w-full items-center gap-2.5 rounded-md text-[13px] transition-colors duration-100",
          collapsed ? "justify-center px-0" : "px-2.5",
          isActive ? "bg-hover font-medium text-fg" : "text-muted hover:bg-hover/70 hover:text-fg",
        )}
      >
        <m.icon className={cn("size-4 shrink-0", isActive ? "text-accent" : "text-faint group-hover:text-muted")} />
        {!collapsed && (
          <>
            <span className="truncate">{m.label}</span>
            {shortcut && (
              <span className="ml-auto text-[10.5px] text-faint opacity-0 transition-opacity group-hover:opacity-100">
                {shortcut}
              </span>
            )}
          </>
        )}
      </button>
    );
  };

  return (
    <nav
      aria-label="Modules"
      className={cn(
        "flex shrink-0 flex-col border-r border-line bg-panel transition-[width] duration-150 ease-out",
        collapsed ? "w-[52px]" : "w-[212px]",
      )}
    >
      <div className="flex-1 overflow-y-auto px-2 py-3">
        {GROUPS.map((group) => (
          <div key={group} className="mb-3">
            {!collapsed ? (
              <div className="mb-1 px-2.5 text-[10.5px] font-semibold tracking-wider text-faint uppercase">{group}</div>
            ) : (
              <div className="mx-auto mb-1.5 h-px w-5 bg-line first:hidden" />
            )}
            <div className="flex flex-col gap-0.5">{MODULES.filter((m) => m.group === group).map(item)}</div>
          </div>
        ))}
      </div>
      <div className="flex flex-col gap-0.5 border-t border-line p-2">
        {item(settings)}
        <button
          type="button"
          onClick={onToggleCollapsed}
          className={cn(
            "flex h-8 items-center gap-2.5 rounded-md text-[12px] text-faint hover:bg-hover/70 hover:text-fg",
            collapsed ? "justify-center" : "px-2.5",
          )}
          title={`${collapsed ? "Expand" : "Collapse"} sidebar (${modKey}B)`}
        >
          {collapsed ? <PanelLeftOpen className="size-4" /> : <PanelLeftClose className="size-4" />}
          {!collapsed && <span>Collapse</span>}
        </button>
      </div>
    </nav>
  );
}
