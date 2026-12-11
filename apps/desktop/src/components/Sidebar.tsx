import { PanelLeftClose, PanelLeftOpen, Settings } from "lucide-react";
import { MODULES, type ModuleDef, type ModuleId } from "@/lib/modules";
import { cn, modKey } from "@/lib/utils";

interface Props {
  active: ModuleId;
  collapsed: boolean;
  onSelect: (id: ModuleId) => void;
  onToggleCollapsed: () => void;
  onOpenSettings: () => void;
  settingsOpen?: boolean;
}

const GROUPS: ModuleDef["group"][] = ["Data", "Analysis", "Reference"];

export function Sidebar({ active, collapsed, onSelect, onToggleCollapsed, onOpenSettings, settingsOpen }: Props) {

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
        aria-label={collapsed ? m.label : undefined}
        aria-current={isActive ? "page" : undefined}
        aria-keyshortcuts={shortcut ? `${modKey === "⌘" ? "Meta" : "Control"}+${index + 1}` : undefined}
        className={cn(
          "group flex h-8 w-full items-center gap-2.5 rounded-[var(--radius-control)] text-[13px] outline-offset-[-2px]",
          collapsed ? "justify-center px-0" : "px-2.5",
          isActive
            ? "bg-surface font-medium text-fg shadow-[var(--elev-control),0_0_0_1px_var(--border-subtle)] dark:bg-active dark:shadow-none"
            : "text-muted hover:bg-hover hover:text-fg",
        )}
      >
        <m.icon
          aria-hidden
          className={cn("size-4 shrink-0", isActive ? "text-accent" : "text-faint group-hover:text-muted")}
        />
        {!collapsed && (
          <>
            <span className="truncate">{m.label}</span>
            {shortcut && (
              <span
                aria-hidden
                className="ml-auto text-[10.5px] text-faint opacity-0 transition-opacity duration-[120ms] group-hover:opacity-100 group-focus-visible:opacity-100"
              >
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
      className={cn("flex shrink-0 flex-col border-r border-line-subtle bg-sidebar", collapsed ? "w-[52px]" : "w-[212px]")}
    >
      <div className="flex-1 overflow-x-hidden overflow-y-auto px-2 py-3">
        {GROUPS.map((group, groupIndex) => (
          <div key={group} className="mb-3" role="group" aria-label={group}>
            {!collapsed ? (
              <div className="mb-1 px-2.5 text-[10.5px] font-semibold tracking-[0.06em] text-faint uppercase">{group}</div>
            ) : (
              groupIndex > 0 && <div aria-hidden className="mx-auto mb-2 h-px w-5 bg-line" />
            )}
            <div className="flex flex-col gap-0.5">{MODULES.filter((m) => m.group === group).map(item)}</div>
          </div>
        ))}
      </div>
      <div className="flex flex-col gap-0.5 border-t border-line-subtle p-2">
        <button
          type="button"
          onClick={onOpenSettings}
          title={collapsed ? `Settings  ${modKey},` : undefined}
          aria-label={collapsed ? "Settings" : undefined}
          aria-haspopup="dialog"
          aria-expanded={settingsOpen ?? false}
          aria-keyshortcuts={`${modKey === "⌘" ? "Meta" : "Control"}+Comma`}
          className={cn(
            "group flex h-8 w-full items-center gap-2.5 rounded-[var(--radius-control)] text-[13px] outline-offset-[-2px]",
            collapsed ? "justify-center px-0" : "px-2.5",
            settingsOpen ? "bg-hover text-fg" : "text-muted hover:bg-hover hover:text-fg",
          )}
        >
          <Settings aria-hidden className={cn("size-4 shrink-0", settingsOpen ? "text-fg" : "text-faint group-hover:text-muted")} />
          {!collapsed && (
            <>
              <span className="truncate">Settings</span>
              <span
                aria-hidden
                className="ml-auto text-[10.5px] text-faint opacity-0 transition-opacity duration-[120ms] group-hover:opacity-100 group-focus-visible:opacity-100"
              >
                {modKey},
              </span>
            </>
          )}
        </button>
        <button
          type="button"
          onClick={onToggleCollapsed}
          aria-label={collapsed ? "Expand sidebar" : "Collapse sidebar"}
          aria-expanded={!collapsed}
          className={cn(
            "flex h-8 items-center gap-2.5 rounded-[var(--radius-control)] text-[12px] text-faint outline-offset-[-2px] hover:bg-hover hover:text-fg",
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
