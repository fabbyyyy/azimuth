import { MoreHorizontal, type LucideIcon } from "lucide-react";
import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
  type Ref,
} from "react";
import { cn } from "@/lib/utils";
import { Button } from "./Button";

type Align = "start" | "end";
type Side = "bottom" | "top";

const originFor = (side: Side, align: Align) =>
  `${side === "bottom" ? "top" : "bottom"} ${align === "start" ? "left" : "right"}`;

/**
 * Anchored floating surface. Render it inside a `relative` wrapper that also
 * contains the trigger. Scales in from the corner nearest its trigger; pass
 * `instant` to skip the transition (e.g. when opened from the keyboard).
 */
export function Popover({
  open,
  children,
  align = "start",
  side = "bottom",
  instant,
  className,
  id,
  role,
  labelledBy,
  onKeyDown,
  popoverRef,
}: {
  open: boolean;
  children: ReactNode;
  align?: Align;
  side?: Side;
  instant?: boolean;
  className?: string;
  id?: string;
  role?: string;
  labelledBy?: string;
  onKeyDown?: (e: ReactKeyboardEvent<HTMLDivElement>) => void;
  popoverRef?: Ref<HTMLDivElement>;
}) {
  const [state, setState] = useState<"opening" | "open">(instant ? "open" : "opening");

  useLayoutEffect(() => {
    if (!open) return;
    if (instant) {
      setState("open");
      return;
    }
    setState("opening");
    let raf2 = 0;
    const raf1 = requestAnimationFrame(() => {
      raf2 = requestAnimationFrame(() => setState("open"));
    });
    return () => {
      cancelAnimationFrame(raf1);
      cancelAnimationFrame(raf2);
    };
  }, [open, instant]);

  if (!open) return null;
  return (
    <div
      ref={popoverRef}
      id={id}
      role={role}
      aria-labelledby={labelledBy}
      tabIndex={-1}
      onKeyDown={onKeyDown}
      data-state={state}
      data-instant={instant ? "" : undefined}
      style={{ ["--popover-origin" as string]: originFor(side, align) }}
      className={cn(
        "popover outline-none",
        side === "bottom" ? "top-[calc(100%+4px)]" : "bottom-[calc(100%+4px)]",
        align === "start" ? "left-0" : "right-0",
        className,
      )}
    >
      {children}
    </div>
  );
}

export type MenuEntry =
  | {
      label: ReactNode;
      onSelect: () => void;
      icon?: LucideIcon;
      tone?: "default" | "danger";
      disabled?: boolean;
      shortcut?: string;
      separator?: false;
    }
  | { separator: true };

export interface MenuTriggerProps {
  ref: Ref<HTMLButtonElement>;
  id: string;
  "aria-haspopup": "menu";
  "aria-expanded": boolean;
  "aria-controls": string | undefined;
  onClick: (e: ReactMouseEvent<HTMLButtonElement>) => void;
  onKeyDown: (e: ReactKeyboardEvent<HTMLButtonElement>) => void;
}

/**
 * Accessible dropdown menu: `aria-haspopup` trigger, roving focus with
 * Arrow/Home/End, Escape and outside-click dismiss, focus returns to trigger.
 */
export function Menu({
  items,
  trigger,
  label = "More actions",
  icon: Icon = MoreHorizontal,
  align = "end",
  side = "bottom",
  className,
  menuClassName,
}: {
  items: MenuEntry[];
  /** Custom trigger; receives the props it must spread onto a button. */
  trigger?: (props: MenuTriggerProps) => ReactNode;
  /** Accessible label for the default icon trigger. */
  label?: string;
  icon?: LucideIcon;
  align?: Align;
  side?: Side;
  className?: string;
  menuClassName?: string;
}) {
  const [open, setOpen] = useState(false);
  const [instant, setInstant] = useState(false);
  const wrapRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const focusOnOpen = useRef<"first" | "last" | "menu">("menu");
  const baseId = useId();
  const triggerId = `${baseId}-trigger`;
  const menuId = `${baseId}-menu`;

  const menuItems = () => [...(menuRef.current?.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)') ?? [])];

  const close = useCallback((returnFocus: boolean) => {
    setOpen(false);
    if (returnFocus) triggerRef.current?.focus({ preventScroll: true });
  }, []);

  const openWith = (how: "first" | "last" | "menu", viaKeyboard: boolean) => {
    focusOnOpen.current = how;
    setInstant(viaKeyboard);
    setOpen(true);
  };

  // Move focus into the menu once it mounts.
  useEffect(() => {
    if (!open) return;
    const all = menuItems();
    const target =
      focusOnOpen.current === "first" ? all[0] : focusOnOpen.current === "last" ? all[all.length - 1] : menuRef.current;
    target?.focus({ preventScroll: true });
  }, [open]);

  // Outside pointer dismiss.
  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: PointerEvent) => {
      if (wrapRef.current && e.target instanceof Node && !wrapRef.current.contains(e.target)) close(false);
    };
    document.addEventListener("pointerdown", onPointerDown, true);
    return () => document.removeEventListener("pointerdown", onPointerDown, true);
  }, [open, close]);

  const onMenuKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    const all = menuItems();
    const i = all.indexOf(document.activeElement as HTMLElement);
    const focusAt = (n: number) => all[(n + all.length) % all.length]?.focus();
    switch (e.key) {
      case "ArrowDown":
        e.preventDefault();
        focusAt(i < 0 ? 0 : i + 1);
        break;
      case "ArrowUp":
        e.preventDefault();
        focusAt(i < 0 ? all.length - 1 : i - 1);
        break;
      case "Home":
        e.preventDefault();
        focusAt(0);
        break;
      case "End":
        e.preventDefault();
        focusAt(all.length - 1);
        break;
      case "Escape":
        e.preventDefault();
        e.stopPropagation();
        close(true);
        break;
      case "Tab":
        close(false);
        break;
    }
  };

  const triggerProps: MenuTriggerProps = {
    ref: triggerRef,
    id: triggerId,
    "aria-haspopup": "menu",
    "aria-expanded": open,
    "aria-controls": open ? menuId : undefined,
    // detail === 0 means the click came from Enter/Space.
    onClick: (e) => (open ? close(false) : openWith(e.detail === 0 ? "first" : "menu", e.detail === 0)),
    onKeyDown: (e) => {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        openWith(e.key === "ArrowDown" ? "first" : "last", true);
      }
    },
  };

  return (
    <div ref={wrapRef} className={cn("relative inline-flex", className)}>
      {trigger ? (
        trigger(triggerProps)
      ) : (
        <Button variant="ghost" size="icon-sm" aria-label={label} title={label} {...triggerProps}>
          <Icon className="size-3.5" />
        </Button>
      )}
      <Popover
        open={open}
        instant={instant}
        align={align}
        side={side}
        id={menuId}
        role="menu"
        labelledBy={triggerId}
        popoverRef={menuRef}
        onKeyDown={onMenuKeyDown}
        className={menuClassName}
      >
        {items.map((item, i) =>
          item.separator ? (
            <div key={`sep-${i}`} role="separator" className="popover-separator" />
          ) : (
            <button
              key={i}
              type="button"
              role="menuitem"
              tabIndex={-1}
              disabled={item.disabled}
              data-tone={item.tone === "danger" ? "danger" : undefined}
              className="popover-item"
              onClick={() => {
                close(true);
                item.onSelect();
              }}
              onMouseMove={(e) => e.currentTarget.focus({ preventScroll: true })}
            >
              {item.icon && <item.icon />}
              <span className="min-w-0 flex-1 truncate">{item.label}</span>
              {item.shortcut && <span className="text-[11px] text-faint">{item.shortcut}</span>}
            </button>
          ),
        )}
      </Popover>
    </div>
  );
}
