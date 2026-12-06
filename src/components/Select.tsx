import clsx from "clsx";
import { Check, ChevronDown } from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import type { ReactNode } from "react";
import { createPortal } from "react-dom";

export interface SelectOption {
  value: string;
  label: string;
  hint?: string;
  icon?: ReactNode;
  disabled?: boolean;
}

/**
 * A themed dropdown. Native <select> elements render with the OS palette (white
 * popups on Linux), so every choice in the launcher goes through this instead.
 */
export function Select({
  value,
  options,
  onChange,
  placeholder = "Select…",
  disabled,
  className,
  buttonClassName,
  align = "left",
  width,
}: {
  value: string | null;
  options: SelectOption[];
  onChange: (value: string) => void;
  placeholder?: string;
  disabled?: boolean;
  className?: string;
  buttonClassName?: string;
  align?: "left" | "right";
  width?: number;
}) {
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const buttonRef = useRef<HTMLButtonElement | null>(null);
  const panelRef = useRef<HTMLDivElement | null>(null);
  const [rect, setRect] = useState<{ top: number; left: number; width: number }>({
    top: 0,
    left: 0,
    width: 0,
  });

  const selected = options.find((option) => option.value === value) ?? null;

  const place = useCallback(() => {
    const element = buttonRef.current;
    if (!element) return;
    const box = element.getBoundingClientRect();
    const panelWidth = width ?? box.width;
    let left = align === "right" ? box.right - panelWidth : box.left;
    left = Math.max(8, Math.min(left, window.innerWidth - panelWidth - 8));
    const spaceBelow = window.innerHeight - box.bottom;
    const openUp = spaceBelow < 240 && box.top > spaceBelow;
    setRect({
      top: openUp ? box.top : box.bottom + 4,
      left,
      width: panelWidth,
    });
    setOpenUp(openUp);
  }, [align, width]);

  const [openUp, setOpenUp] = useState(false);

  useLayoutEffect(() => {
    if (open) place();
  }, [open, place]);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: MouseEvent) => {
      const target = event.target as Node;
      if (buttonRef.current?.contains(target)) return;
      if (panelRef.current?.contains(target)) return;
      setOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setOpen(false);
        return;
      }
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        setActive((current) => {
          const delta = event.key === "ArrowDown" ? 1 : -1;
          let next = current + delta;
          while (
            next >= 0 &&
            next < options.length &&
            options[next].disabled
          ) {
            next += delta;
          }
          return next < 0 || next >= options.length ? current : next;
        });
      }
      if (event.key === "Enter") {
        event.preventDefault();
        const option = options[active];
        if (option && !option.disabled) {
          onChange(option.value);
          setOpen(false);
        }
      }
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKey);
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    return () => {
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  }, [open, options, active, onChange, place]);

  return (
    <div className={clsx("relative", className)}>
      <button
        type="button"
        ref={buttonRef}
        disabled={disabled}
        onClick={() => {
          if (disabled) return;
          const index = options.findIndex((option) => option.value === value);
          setActive(index >= 0 ? index : 0);
          setOpen((current) => !current);
        }}
        className={clsx(
          "flex h-9 w-full items-center justify-between gap-2 rounded-lg border border-[#2A2C36] bg-[#16171D] px-3 text-left text-[13px] text-soft transition-colors",
          "hover:border-[#3A3D48] disabled:opacity-50",
          open && "border-accent/60",
          buttonClassName,
        )}
      >
        <span className="flex min-w-0 items-center gap-2">
          {selected?.icon}
          <span className={clsx("truncate", !selected && "text-dim")}>
            {selected ? selected.label : placeholder}
          </span>
        </span>
        <ChevronDown
          size={14}
          className={clsx("flex-none text-muted transition-transform", open && "rotate-180")}
        />
      </button>

      {open &&
        createPortal(
          <div
            ref={panelRef}
            className="animate-pop fixed z-[120] overflow-hidden rounded-lg border border-[#2F313B] bg-[#14151B] shadow-2xl"
            style={{
              top: openUp ? undefined : rect.top,
              bottom: openUp ? window.innerHeight - rect.top + 4 : undefined,
              left: rect.left,
              width: rect.width,
            }}
          >
            <div className="max-h-[260px] overflow-y-auto p-1">
              {options.length === 0 && (
                <div className="px-3 py-2 text-[12px] text-dim">Nothing to pick</div>
              )}
              {options.map((option, index) => (
                <button
                  key={option.value}
                  type="button"
                  disabled={option.disabled}
                  onMouseEnter={() => setActive(index)}
                  onClick={() => {
                    if (option.disabled) return;
                    onChange(option.value);
                    setOpen(false);
                  }}
                  className={clsx(
                    "flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-[13px] transition-colors",
                    option.disabled && "cursor-not-allowed opacity-40",
                    index === active ? "bg-[#22232C] text-ink" : "text-soft",
                  )}
                >
                  {option.icon}
                  <span className="min-w-0 flex-1">
                    <span className="block truncate">{option.label}</span>
                    {option.hint && (
                      <span className="block truncate text-[11px] text-dim">
                        {option.hint}
                      </span>
                    )}
                  </span>
                  {option.value === value && (
                    <Check size={13} className="flex-none text-accent" />
                  )}
                </button>
              ))}
            </div>
          </div>,
          document.body,
        )}
    </div>
  );
}
