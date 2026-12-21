import { useLayoutEffect, useRef, type KeyboardEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";

export type MenuAnchor = { left: number; top: number; trigger: HTMLButtonElement };
type MenuAction = { label: string; icon: ReactNode; run: () => void; danger?: boolean; disabled?: boolean };

export function RowMenu({ anchor, label, actions, close }: {
  anchor: MenuAnchor; label: string; actions: MenuAction[]; close: () => void;
}) {
  const menu = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const element = menu.current;
    if (!element) return;
    element.style.left = `${Math.max(8, Math.min(anchor.left, window.innerWidth - element.offsetWidth - 8))}px`;
    element.style.top = `${Math.max(8, Math.min(anchor.top, window.innerHeight - element.offsetHeight - 8))}px`;
    element.querySelector("button")?.focus({ preventScroll: true });
    const outside = (event: PointerEvent) => {
      if (event.target instanceof Node && !element.contains(event.target)) close();
    };
    document.addEventListener("pointerdown", outside, true);
    window.addEventListener("resize", close);
    window.addEventListener("scroll", close, true);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("resize", close);
      window.removeEventListener("scroll", close, true);
    };
  }, [anchor, close]);

  function dismiss() {
    anchor.trigger.focus({ preventScroll: true });
    close();
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    event.stopPropagation();
    if (event.key === "Escape" || event.key === "Tab") {
      if (event.key === "Escape") event.preventDefault();
      dismiss();
    } else if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) {
      event.preventDefault();
      const buttons = Array.from(event.currentTarget.querySelectorAll("button"));
      const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
      const next = event.key === "Home" ? 0 : event.key === "End" ? buttons.length - 1 :
        (current + (event.key === "ArrowDown" ? 1 : -1) + buttons.length) % buttons.length;
      buttons[next]?.focus({ preventScroll: true });
    }
  }

  return createPortal(<div className="select-menu row-menu" ref={menu} role="menu" aria-label={label} onKeyDown={onKeyDown}
    onContextMenu={(event) => event.preventDefault()}>
    {actions.map((action) => <button key={action.label} type="button" role="menuitem" tabIndex={-1}
      aria-disabled={action.disabled || undefined} className={action.danger ? "danger-text" : undefined}
      onClick={() => { if (!action.disabled) { dismiss(); action.run(); } }}>
      {action.icon} {action.label}
    </button>)}
  </div>, document.body);
}
