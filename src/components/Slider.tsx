import clsx from "clsx";

export function Slider({
  value,
  onChange,
  min,
  max,
  step = 1,
  format,
  className,
  disabled,
}: {
  value: number;
  onChange: (value: number) => void;
  min: number;
  max: number;
  step?: number;
  format?: (value: number) => string;
  className?: string;
  disabled?: boolean;
}) {
  const percent = max === min ? 0 : ((value - min) / (max - min)) * 100;
  return (
    <div className={clsx("w-full", className)}>
      <div className="mb-1.5 flex items-baseline justify-between">
        <span className="text-[13px] font-medium text-ink">
          {format ? format(value) : value}
        </span>
        <span className="text-[11px] text-dim">
          max {format ? format(max) : max}
        </span>
      </div>
      <input
        type="range"
        min={min}
        max={max}
        step={step}
        value={value}
        disabled={disabled}
        onChange={(event) => onChange(Number(event.target.value))}
        className="range-input"
        style={{ ["--fill" as string]: `${percent}%` }}
      />
    </div>
  );
}
