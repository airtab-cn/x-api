import { useEffect, useRef, useState } from "react";

export function useLayoutSize(name: string) {
  const key = `x-api.layout.${name}`;
  const [size, setSize] = useState<number>();
  useEffect(() => {
    try {
      const value = Number(localStorage.getItem(key));
      setSize(Number.isFinite(value) && value > 0 ? value : undefined);
    } catch { setSize(undefined); }
  }, [key]);
  function resize(value: number) {
    const size = Math.round(value);
    setSize(size);
    try { localStorage.setItem(key, String(size)); } catch { /* Storage can be disabled. */ }
  }
  return [size, resize] as const;
}

export function ResizeHandle({ axis, label, measure, resize }: {
  axis: "x" | "y"; label: string; measure: () => number; resize: (value: number) => void;
}) {
  const drag = useRef<{ pointer: number; origin: number; size: number } | undefined>(undefined);
  return <div className={`resize-handle resize-${axis}`} role="separator" tabIndex={0}
    aria-label={label} aria-orientation={axis === "x" ? "vertical" : "horizontal"} title={label}
    onPointerDown={(event) => {
      if (event.button !== 0 || drag.current) return;
      event.preventDefault();
      event.currentTarget.focus({ preventScroll: true });
      event.currentTarget.setPointerCapture(event.pointerId);
      drag.current = { pointer: event.pointerId, origin: axis === "x" ? event.clientX : event.clientY, size: measure() };
    }}
    onPointerMove={(event) => {
      const start = drag.current;
      if (!start || start.pointer !== event.pointerId) return;
      resize(start.size + (axis === "x" ? event.clientX : event.clientY) - start.origin);
    }}
    onLostPointerCapture={() => { drag.current = undefined; }}
    onKeyDown={(event) => {
      const increase = axis === "x" ? "ArrowRight" : "ArrowDown";
      const decrease = axis === "x" ? "ArrowLeft" : "ArrowUp";
      if (event.key !== increase && event.key !== decrease) return;
      event.preventDefault();
      resize(measure() + (event.key === increase ? 12 : -12));
    }} />;
}
