import type { CSSProperties, ReactNode } from "react";

/** Painel com chanfro (a "placa" do console). */
export function Panel({ title, aside, children, className = "" }: {
  title?: string; aside?: ReactNode; children: ReactNode; className?: string;
}) {
  return (
    <section className={`panel ${className}`}>
      {title && (
        <header className="panel-head">
          <h2>{title}</h2>
          {aside}
        </header>
      )}
      {children}
    </section>
  );
}

/** LED indicador. */
export function Led({ on, tone = "cyan", pulse }: { on: boolean; tone?: "cyan" | "red"; pulse?: boolean }) {
  return <span className={`led ${on ? "on" : ""} ${tone} ${pulse && on ? "pulse" : ""}`} aria-hidden />;
}

/** Chave ON/OFF estilo hardware. */
export function Rocker({ on, onChange, label, disabled }: {
  on: boolean; onChange: (v: boolean) => void; label: string; disabled?: boolean;
}) {
  return (
    <button role="switch" aria-checked={on} aria-label={label} disabled={disabled}
      className={`rocker ${on ? "on" : ""}`} onClick={() => onChange(!on)}>
      <span className="rocker-text">{on ? "ON" : "OFF"}</span>
      <span className="rocker-knob" />
    </button>
  );
}

/** Botão com LED (liga/desliga uma opção). */
export function LedButton({ on, onChange, children, sub, disabled }: {
  on: boolean; onChange: (v: boolean) => void; children: ReactNode; sub?: ReactNode; disabled?: boolean;
}) {
  return (
    <button aria-pressed={on} disabled={disabled} className={`led-btn ${on ? "on" : ""}`}
      onClick={() => onChange(!on)}>
      <Led on={on} />
      <span className="led-btn-label">{children}</span>
      {sub && <span className="led-btn-sub">{sub}</span>}
    </button>
  );
}

/** Grupo de botões físicos (escolha única). */
export function KeyGroup<T extends string | number | null>({ options, value, onChange }: {
  options: { value: T; label: string }[]; value: T; onChange: (v: T) => void;
}) {
  return (
    <div className="keys" role="radiogroup">
      {options.map((o) => (
        <button key={String(o.value)} role="radio" aria-checked={o.value === value}
          className={`key ${o.value === value ? "on" : ""}`} onClick={() => onChange(o.value)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** Slider com régua de marcações que acendem até o valor. */
export function TickSlider({ value, min, max, step = 1, unit, onChange, onCommit, label }: {
  value: number; min: number; max: number; step?: number; unit: string; label: string;
  onChange: (v: number) => void; onCommit?: (v: number) => void;
}) {
  const p = ((value - min) / (max - min)) * 100;
  const ticks = Math.round((max - min) / step);
  return (
    <div className="tick-slider" style={{ "--p": `${p}%`, "--ticks": ticks } as CSSProperties}>
      <div className="ticks top" aria-hidden />
      <input type="range" aria-label={label} min={min} max={max} step={step} value={value}
        onChange={(e) => onChange(Number(e.target.value))}
        onPointerUp={(e) => onCommit?.(Number((e.target as HTMLInputElement).value))}
        onKeyUp={(e) => onCommit?.(Number((e.target as HTMLInputElement).value))} />
      <div className="ticks bottom" aria-hidden />
      <output className="readout">{value}<small>{unit}</small></output>
    </div>
  );
}

/** Botão de energia grande. */
export function PowerButton({ on, onChange, label }: { on: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button role="switch" aria-checked={on} aria-label={label}
      className={`power ${on ? "on" : ""}`} onClick={() => onChange(!on)}>
      <svg viewBox="0 0 24 24" width="44" height="44" fill="none" stroke="currentColor"
        strokeWidth={2.2} strokeLinecap="round" aria-hidden>
        <path d="M12 3v8M6.4 6.6a8 8 0 1011.2 0" />
      </svg>
    </button>
  );
}

/** Medidor de 5 LEDs para o tipo de kill (1 = Kill … 5 = Penta). */
export function RankMeter({ rank }: { rank: number }) {
  return (
    <span className="rank-meter" aria-label={`nível ${rank} de 5`}>
      {[1, 2, 3, 4, 5].map((i) => (
        <i key={i} className={i <= rank ? "on" : ""} />
      ))}
    </span>
  );
}
