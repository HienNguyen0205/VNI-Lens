import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";
import { cn } from "@/lib/utils";

const badgeVariants = cva(
  "inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[10.5px] font-semibold uppercase tracking-wide leading-none border",
  {
    variants: {
      variant: {
        default: "bg-accent text-accent-foreground border-border",
        up: "bg-up-soft text-up border-up/25",
        down: "bg-down-soft text-down border-down/25",
        warn: "bg-warn-soft text-warn border-warn/30 normal-case",
        outline: "text-muted-foreground border-border",
        demo: "bg-warn-soft text-warn border-warn/35",
      },
    },
    defaultVariants: { variant: "default" },
  },
);

export interface BadgeProps extends React.HTMLAttributes<HTMLSpanElement>, VariantProps<typeof badgeVariants> {}

export function Badge({ className, variant, ...props }: BadgeProps) {
  return <span className={cn(badgeVariants({ variant }), className)} {...props} />;
}
