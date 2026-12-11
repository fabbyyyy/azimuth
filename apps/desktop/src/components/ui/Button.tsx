import { forwardRef, type ButtonHTMLAttributes } from "react";
import { cn } from "@/lib/utils";

export type ButtonVariant = "primary" | "secondary" | "outline" | "ghost" | "danger";
export type ButtonSize = "xs" | "sm" | "md" | "icon-xs" | "icon-sm" | "icon-md" | "icon";

const sizeClass: Record<ButtonSize, string> = {
  xs: "btn-xs",
  sm: "btn-sm",
  md: "btn-md",
  "icon-xs": "btn-icon-xs",
  "icon-sm": "btn-icon-sm",
  "icon-md": "btn-icon-md",
  icon: "btn-icon-sm",
};

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  /** Suppress the press-down scale (e.g. for buttons that move or open panels). */
  static?: boolean;
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { variant = "secondary", size = "md", static: isStatic, className, type = "button", ...props },
  ref,
) {
  return (
    <button
      ref={ref}
      type={type}
      data-static={isStatic ? "" : undefined}
      className={cn("btn", `btn-${variant}`, sizeClass[size], className)}
      {...props}
    />
  );
});

export interface IconButtonProps extends Omit<ButtonProps, "size" | "aria-label"> {
  /** Accessible name; also shown as the native tooltip. */
  label: string;
  size?: "xs" | "sm" | "md";
}

/** Square icon-only button with a required accessible label. */
export const IconButton = forwardRef<HTMLButtonElement, IconButtonProps>(function IconButton(
  { label, size = "sm", variant = "ghost", title, ...props },
  ref,
) {
  return <Button ref={ref} variant={variant} size={`icon-${size}`} aria-label={label} title={title ?? label} {...props} />;
});
