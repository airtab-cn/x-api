import { Check, ChevronDown } from "lucide-react";
import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";

type Choice = { value: string; label: string; icon?: ReactNode };
type Popup = { left: number; top: number; width: number; maxHeight: number; active: number };

export function SelectMenu({ label, value, options, change, disabled = false, className = "" }: {
  label: string; value: string; options: Choice[]; change: (value: string) => void; disabled?: boolean; className?: string;
}) {
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const anchor = useRef<DOMRect | null>(null);
  const [popup, setPopup] = useState<Popup | null>(null);
  const name = useId();
  const selected = options.findIndex((item) => item.value === value);
  const current = options[selected];
  const open = popup !== null;

  function show(active = Math.max(selected, 0)) {
    const bounds = button.current?.getBoundingClientRect();
    if (!bounds || !options.length) return;
    anchor.current = bounds;
    button.current?.focus({ preventScroll: true });
    const width = Math.min(Math.max(bounds.width, 145), window.innerWidth - 16);
    const height = Math.min(options.length * 32 + 10, 244);
    const below = window.innerHeight - bounds.bottom - 14;
    const above = bounds.top - 14;
    const upwards = below < height && above > below;
    const maxHeight = Math.min(height, upwards ? above : below);
    setPopup({
      left: Math.max(8, Math.min(bounds.left, window.innerWidth - width - 8)),
      top: upwards ? bounds.top - maxHeight - 6 : bounds.bottom + 6,
      width, maxHeight, active,
    });
  }

  function choose(index: number) {
    const option = options[index];
    if (option) change(option.value);
    setPopup(null);
  }

  function onKeyDown(event: KeyboardEvent<HTMLButtonElement>) {
    if (event.key === "Tab") { setPopup(null); return; }
    if (event.key === "Escape" && popup) {
      event.preventDefault(); event.stopPropagation(); setPopup(null); return;
    }
    if (!["ArrowDown", "ArrowUp", "Home", "End", "Enter", " "].includes(event.key)) {
      if (!popup || event.key.length !== 1 || event.ctrlKey || event.metaKey || event.altKey) return;
      const index = options.findIndex((option) => option.label.toLocaleLowerCase().startsWith(event.key.toLocaleLowerCase()));
      if (index >= 0) setPopup({ ...popup, active: index });
      return;
    }
    event.preventDefault();
    if (!popup) {
      show(event.key === "Home" ? 0 : event.key === "End" ? options.length - 1 : Math.max(selected, 0));
      return;
    }
    if (event.key === "Enter" || event.key === " ") { choose(popup.active); return; }
    const active = event.key === "Home" ? 0 : event.key === "End" ? options.length - 1 :
      (popup.active + (event.key === "ArrowDown" ? 1 : -1) + options.length) % options.length;
    setPopup({ ...popup, active });
  }

  useEffect(() => {
    if (!open) return;
    const outside = (event: Event) => {
      if (!(event.target instanceof Node) || !button.current?.contains(event.target) && !list.current?.contains(event.target)) setPopup(null);
    };
    const scroll = () => {
      const bounds = button.current?.getBoundingClientRect();
      if (!bounds || !anchor.current || bounds.top !== anchor.current.top || bounds.left !== anchor.current.left) setPopup(null);
    };
    const resize = () => setPopup(null);
    document.addEventListener("pointerdown", outside, true);
    window.addEventListener("scroll", scroll, true);
    window.addEventListener("resize", resize);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("scroll", scroll, true);
      window.removeEventListener("resize", resize);
    };
  }, [open]);

  useEffect(() => {
    const container = list.current;
    const item = popup && container?.children[popup.active];
    if (!container || !(item instanceof HTMLElement)) return;
    const bottom = item.offsetTop + item.offsetHeight;
    if (item.offsetTop < container.scrollTop) container.scrollTop = item.offsetTop;
    else if (bottom > container.scrollTop + container.clientHeight) container.scrollTop = bottom - container.clientHeight;
  }, [popup]);

  return <>
    <button type="button" className={className ? `select-trigger ${className}` : "select-trigger"} ref={button} role="combobox" aria-label={label} disabled={disabled}
      aria-expanded={open} aria-controls={open ? name : undefined} aria-haspopup="listbox"
      aria-activedescendant={popup ? `${name}-${popup.active}` : undefined}
      onClick={() => popup ? setPopup(null) : show()} onKeyDown={onKeyDown} onBlur={() => setPopup(null)}>
      {current?.icon && <span className="select-icon" aria-hidden="true">{current.icon}</span>}
      <span className="ellipsis">{current?.label ?? "请选择"}</span><ChevronDown className="select-chevron" size={14} />
    </button>
    {popup && createPortal(<div className="select-menu" ref={list} id={name} role="listbox" aria-label={label}
      style={{ top: popup.top, left: popup.left, width: popup.width, maxHeight: popup.maxHeight }}>
      {options.map((item, index) => <div key={item.value} role="option" id={`${name}-${index}`}
        aria-selected={selected === index} className={popup.active === index ? "select-option highlighted" : "select-option"}
        onPointerMove={() => { if (popup.active !== index) setPopup({ ...popup, active: index }); }}
        onPointerDown={(event) => event.preventDefault()} onClick={() => choose(index)}>
        {item.icon && <span className="select-icon" aria-hidden="true">{item.icon}</span>}
        <span className="ellipsis">{item.label}</span>
        {selected === index && <Check className="select-check" size={14} aria-hidden="true" />}
      </div>)}
    </div>, button.current?.closest("dialog") ?? document.body)}
  </>;
}
