import { ChevronDown, Folder, LayoutGrid, List, Search, X } from 'lucide-react';
import { motion, useReducedMotion } from 'motion/react';
import { useId, useState, type RefObject } from 'react';
import { EASE_OUT, SPRING_LAYOUT, SPRING_PRESS } from '../vendor/motion-ui/ease';
import { motionTokens } from '../vendor/motion-ui/spring-tokens';
import type { Collection } from './api';

// Motion UI Collapsible. Keep the controlled region mounted but immediately
// inert on collapse, so a Tab during the height transition skips its links.
export function CollectionGroup({ group, current, listId, select }: {
  group: Collection; current: boolean; listId?: number; select: (collectionId: number, listId?: number) => void;
}) {
  const [open, setOpen] = useState(true);
  const id = useId();
  const reduced = useReducedMotion();
  return <section className="nav-group" aria-label={group.name} data-current={current}>
    <h3><motion.button type="button" className="group-trigger" aria-controls={id} aria-expanded={open}
      onClick={() => setOpen(value => !value)} whileTap={reduced ? undefined : { scale: .99 }} transition={SPRING_PRESS}>
      <Folder size="1rem" aria-hidden="true" />{group.name}
      <motion.i aria-hidden="true" initial={false} animate={{ rotate: open ? 0 : -90 }} transition={reduced ? { duration: 0 } : SPRING_LAYOUT}>
        <ChevronDown size=".9rem" />
      </motion.i>
    </motion.button></h3>
    <motion.section className="group-content" id={id} inert={!open} aria-hidden={!open} initial={false}
      animate={{ height: open ? 'auto' : 0, opacity: open ? 1 : 0 }}
      transition={reduced ? { duration: 0 } : { height: open ? SPRING_LAYOUT : { duration: .2 }, opacity: { duration: .15, ease: EASE_OUT } }}>
      <ul><li><button type="button" className="nav-row" aria-current={current && listId === undefined ? 'page' : undefined} onClick={() => select(group.id)}>
        <LayoutGrid size=".9rem" aria-hidden="true" />全部条目
      </button></li>
        {group.lists.map(item => <li key={item.id}><button type="button" className="nav-row" aria-current={current && item.id === listId ? 'page' : undefined} onClick={() => select(group.id, item.id)}>
          <List size=".9rem" aria-hidden="true" />{item.name}
        </button></li>)}
      </ul>
    </motion.section>
  </section>;
}

// Motion UI SearchField: the shortcut and clear affordance share a stable slot.
export function CatalogSearch({ input, value, onChange, submit, clear, scope }: {
  input: RefObject<HTMLInputElement | null>; value: string; onChange: (value: string) => void;
  submit: () => void; clear: () => void; scope: string;
}) {
  const reduced = useReducedMotion();
  const hint = useId();
  function reset() { clear(); input.current?.focus(); }
  return <form aria-label="搜索当前范围" className="catalog-search" onSubmit={event => { event.preventDefault(); submit(); }}>
    <Search size="1.1rem" aria-hidden="true" />
    <small id={hint} className="sr-only">搜索范围：{scope}</small>
    <input ref={input} type="search" aria-label="搜索条目" aria-describedby={hint} placeholder="搜索主标题、副标题、简介或标签…" value={value}
      onChange={e => onChange(e.target.value)} onKeyDown={e => { if (e.key === 'Escape' && value && !e.nativeEvent.isComposing) { e.preventDefault(); reset(); } }} />
    <i className="search-slot">{value ? <motion.button type="button" aria-label="清空搜索" onClick={reset}
      initial={reduced ? false : { opacity: 0, scale: .8, filter: `blur(${motionTokens.blur.subtle}px)` }}
      animate={{ opacity: 1, scale: 1, filter: 'blur(0px)' }} whileTap={reduced ? undefined : { scale: .96 }}
      transition={reduced ? { duration: 0 } : { ...motionTokens.spring.snappy, opacity: { duration: motionTokens.duration.fast } }}>
      <X size="1rem" aria-hidden="true" />
    </motion.button> : <kbd aria-hidden="true">{/Mac|iPhone|iPad/.test(navigator.platform) ? '⌘ K' : 'Ctrl K'}</kbd>}</i>
  </form>;
}
