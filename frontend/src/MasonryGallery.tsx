import { type ReactNode, useLayoutEffect, useRef } from 'react';
import './masonry.css';

export function MasonryGallery({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLElement>(null);

  useLayoutEffect(() => {
    const gallery = ref.current;
    if (!gallery || typeof ResizeObserver === 'undefined') return;
    const cards = Array.from(gallery.children) as HTMLElement[];
    if (!cards.length) return;

    function layout() {
      if (!gallery) return;
      // CSS owns widths in both modes. Read layout pixels (not transformed screen
      // coordinates) in one batch before moving any cards.
      const style = getComputedStyle(gallery);
      const width = parseFloat(style.width);
      const gap = parseFloat(style.columnGap);
      const cardWidth = parseFloat(getComputedStyle(cards[0]!).width);
      if (!(width > 0 && cardWidth > 0)) return;
      const columns = Math.min(cards.length, Math.max(1, Math.floor((width + gap) / (cardWidth + gap))));
      const bottoms = Array<number>(columns).fill(0);
      const heights = cards.map(card => parseFloat(getComputedStyle(card).height));
      cards.forEach((card, i) => {
        const column = bottoms.indexOf(Math.min(...bottoms));
        const top = bottoms[column]!;
        card.style.setProperty('--card-inline-offset', `${column * (cardWidth + gap)}px`);
        card.style.setProperty('--card-block-offset', `${top}px`);
        bottoms[column] = top + heights[i]! + gap;
      });
      gallery.style.height = `${Math.max(...bottoms) - gap}px`;
      gallery.dataset.packed = '';
    }

    layout(); // First paint, or a changed list: no intermediate empty gallery.
    let frame = 0;
    let lastWidth = -1;
    const observer = new ResizeObserver(entries => {
      // Our height write also notifies the container. Only its width matters.
      const width = entries.find(entry => entry.target === gallery)?.contentRect.width;
      if (entries.length === 1 && width === lastWidth) return;
      if (width !== undefined) lastWidth = width;
      if (!frame) frame = requestAnimationFrame(() => { frame = 0; layout(); });
    });
    observer.observe(gallery);
    cards.forEach(card => observer.observe(card, { box: 'border-box' }));
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      delete gallery.dataset.packed;
      gallery.style.removeProperty('height');
    };
  }, [children]);

  return <section className="masonry-gallery" aria-label="条目卡片" ref={ref}>{children}</section>;
}
