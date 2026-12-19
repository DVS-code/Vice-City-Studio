import { type KeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from 'react';

import type { MenuAt } from '../lib/entryMenu';

/** A menu at the pointer: arrows and Enter work; Esc, a click elsewhere or leaving the window closes it. */
export function ContextMenu({ menu, onClose }: { menu: MenuAt; onClose: () => void }) {
  const list = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState({ left: menu.x, top: menu.y });

  // Kept inside the window, and focused so the keyboard works at once.
  useLayoutEffect(() => {
    const element = list.current;
    if (!element) return;
    setPlace({
      left: Math.max(Math.min(menu.x, window.innerWidth - element.offsetWidth - 4), 4),
      top: Math.max(Math.min(menu.y, window.innerHeight - element.offsetHeight - 4), 4),
    });
    const back = document.activeElement;
    element.querySelector('button')?.focus();
    return () => {
      if (back instanceof HTMLElement && back.isConnected) back.focus();
    };
  }, [menu]);

  useEffect(() => {
    const away = (event: Event) => {
      if (!(event.target instanceof Node) || !list.current?.contains(event.target)) onClose();
    };
    window.addEventListener('pointerdown', away, true);
    window.addEventListener('wheel', away, true);
    window.addEventListener('blur', onClose);
    return () => {
      window.removeEventListener('pointerdown', away, true);
      window.removeEventListener('wheel', away, true);
      window.removeEventListener('blur', onClose);
    };
  }, [onClose]);

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const buttons = [...event.currentTarget.querySelectorAll('button')];
    const index = buttons.findIndex((button) => button === document.activeElement);
    const last = buttons.length - 1;
    let next: number | null = null;
    if (event.key === 'ArrowDown') next = index === last ? 0 : index + 1;
    else if (event.key === 'ArrowUp') next = index <= 0 ? last : index - 1;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = last;
    else if (event.key === 'Escape' || event.key === 'Tab') onClose();
    else return;
    event.preventDefault();
    event.stopPropagation();
    if (next !== null) buttons[next]?.focus();
  }

  return (
    <div
      ref={list}
      role="menu"
      tabIndex={-1}
      onKeyDown={onKeyDown}
      onContextMenu={(event) => event.preventDefault()}
      style={place}
      className="fixed z-50 min-w-52 rounded-md border border-border bg-popover p-1 text-xs shadow-lg outline-none"
    >
      {menu.items.map((item) =>
        'separator' in item ? (
          <hr key={item.separator} className="my-1 border-border" />
        ) : (
          <button
            key={item.label}
            type="button"
            role="menuitem"
            onClick={() => {
              onClose();
              item.run();
            }}
            className="flex h-6 w-full items-center gap-6 rounded-sm px-2 text-left text-foreground hover:bg-muted focus-visible:bg-muted focus-visible:outline-none"
          >
            {item.label}
            {item.hint && <span className="ml-auto font-mono text-muted-foreground">{item.hint}</span>}
          </button>
        ),
      )}
    </div>
  );
}
