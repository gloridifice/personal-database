import { useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react';

type Limits = { min: number; max: number; width: number; inlineDirection: 1 | -1 };
type Drag = Limits & { pointer: number; x: number; previous?: number };

function measure(sidebar: HTMLElement): Limits {
  const style = getComputedStyle(sidebar);
  return {
    min: parseFloat(style.minInlineSize), max: parseFloat(style.maxInlineSize),
    width: Math.round(sidebar.getBoundingClientRect().width),
    inlineDirection: style.direction === 'rtl' ? -1 : 1,
  };
}

// Motion UI Resizable Panels: a bounded split with direct pointer tracking,
// a keyboard separator and a wider hit area, inside the existing sticky rail.
export function LibrarySidebar({ children, onKeyDown }: {
  children: ReactNode; onKeyDown: (event: KeyboardEvent<HTMLElement>) => void;
}) {
  const sidebar = useRef<HTMLElement>(null);
  const drag = useRef<Drag | null>(null);
  const [size, setSize] = useState<number>();
  const [limits, setLimits] = useState<Limits>();
  const [resizing, setResizing] = useState(false);
  const [touch, setTouch] = useState(() => matchMedia('(any-hover: none) and (any-pointer: coarse)').matches);

  useLayoutEffect(() => {
    const panel = sidebar.current!;
    function update() {
      const next = measure(panel);
      if (Number.isFinite(next.max)) setLimits(next);
    }
    update();
    const observer = new ResizeObserver(update);
    observer.observe(panel);
    return () => observer.disconnect();
  }, []);

  const resize = (value: number, { min, max }: Limits) => setSize(Math.min(max, Math.max(min, value)));
  function start(event: PointerEvent<HTMLElement>) {
    if (!event.isPrimary || event.button !== 0 || drag.current) return;
    event.preventDefault();
    event.currentTarget.focus({ preventScroll: true });
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { ...measure(sidebar.current!), x: event.clientX, pointer: event.pointerId, previous: size };
    setResizing(true);
  }
  function move(event: PointerEvent<HTMLElement>) {
    const current = drag.current;
    if (current?.pointer === event.pointerId) resize(current.width + (event.clientX - current.x) * current.inlineDirection, current);
  }
  function finish(pointer: number, cancel: boolean) {
    const current = drag.current;
    if (current?.pointer !== pointer) return;
    if (cancel) setSize(current.previous);
    drag.current = null;
    setResizing(false);
  }
  function key(event: KeyboardEvent<HTMLElement>) {
    if (drag.current) {
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        const pointer = drag.current.pointer;
        finish(pointer, true);
        event.currentTarget.releasePointerCapture(pointer);
      }
      return;
    }
    const bounds = measure(sidebar.current!);
    const step = (event.shiftKey ? 64 : 16) * bounds.inlineDirection;
    const next = event.key === 'Home' ? bounds.min : event.key === 'End' ? bounds.max
      : event.key === 'ArrowLeft' ? (size ?? bounds.width) - step
      : event.key === 'ArrowRight' ? (size ?? bounds.width) + step : undefined;
    if (next === undefined) return;
    event.preventDefault();
    resize(next, bounds);
  }

  return <aside id="library-sidebar" ref={sidebar} className="sidebar" data-touch={touch || undefined}
    onKeyDown={onKeyDown} onPointerDownCapture={event => setTouch(event.pointerType === 'touch')}
    onPointerMoveCapture={event => { if (touch && event.pointerType === 'mouse') setTouch(false); }}
    style={size === undefined ? undefined : { '--sidebar-size': `${size}px` } as CSSProperties}>
    {children}
    <i className="sidebar-resizer" role="separator" tabIndex={0} aria-label="调整侧栏宽度"
      aria-controls="library-sidebar" aria-orientation="vertical" aria-valuemin={limits?.min} aria-valuemax={limits?.max}
      aria-valuenow={limits?.width} aria-valuetext={limits && `${limits.width} 像素`} data-resizing={resizing || undefined}
      onPointerDown={start} onPointerMove={move} onPointerUp={event => finish(event.pointerId, false)}
      onPointerCancel={event => finish(event.pointerId, true)} onLostPointerCapture={event => finish(event.pointerId, true)}
      onKeyDown={key} onDoubleClick={() => setSize(undefined)} />
  </aside>;
}
