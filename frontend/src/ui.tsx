import { Button } from '@astryxdesign/core';
import { AlertCircle, X } from 'lucide-react';
import { motion, useReducedMotion } from 'motion/react';
import { EASE_OUT, SPRING_PANEL } from '../vendor/motion-ui/ease';
import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, type FocusEvent, type ReactNode, type SyntheticEvent } from 'react';
import { read, reason, type Repo } from './api';

export function useResource<T>(path?: string) {
  const [version, setVersion] = useState(0);
  const [state, setState] = useState<{ path?: string; value?: T; error?: string; loading: boolean }>({ loading: true });
  const reload = useCallback(() => setVersion(n => n + 1), []);
  useEffect(() => {
    if (path === undefined) return;
    const controller = new AbortController();
    setState(previous => ({ path, value: previous.path === path ? previous.value : undefined, loading: true }));
    void read<T>(path, controller.signal).then(
      value => { if (!controller.signal.aborted) setState({ path, value, loading: false }); },
      error => {
        if (!controller.signal.aborted) setState(previous => ({ ...previous, error: reason(error), loading: false }));
      },
    );
    return () => controller.abort();
  }, [path, version]);
  if (path === undefined || state.path !== path) return { loading: path !== undefined, reload, value: undefined, error: undefined };
  return { ...state, reload };
}

export function useGitHubRefresh(records: readonly { github: Repo[] }[] | undefined, reload: () => void) {
  useEffect(() => {
    const repos = records?.flatMap(record => record.github) ?? [];
    const delay = repos.some(repo => repo.status === 'pending') ? 3_000
      : repos.some(repo => repo.status === 'stale') ? 60_000 : null;
    if (delay === null) return;
    const timer = window.setTimeout(reload, delay);
    return () => window.clearTimeout(timer);
  }, [records, reload]);
}

export function useJob() {
  const running = useRef(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  async function run(task: () => Promise<void>) {
    if (running.current) return;
    running.current = true;
    setBusy(true);
    setError('');
    try { await task(); }
    catch (error) { setError(reason(error)); }
    finally { running.current = false; setBusy(false); }
  }
  return { busy, error, setError, run };
}

export function Problem({ message, retry }: { message?: string; retry?: () => void }) {
  if (!message) return null;
  return (
    <aside className="problem" role="alert">
      <AlertCircle size="1rem" aria-hidden="true" />
      <p>{message}</p>
      {retry && <Button type="button" label="重试" size="sm" variant="secondary" onClick={retry} />}
    </aside>
  );
}

export function Panel({ title, subtitle, eyebrow, children, busy, drawer, alert, preview, onClose }: {
  title: string; subtitle?: string; eyebrow?: string; children: ReactNode;
  busy?: boolean; drawer?: boolean; alert?: boolean;
  preview?: { entryId: number; stage: ReactNode }; onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const startedOnBackdrop = useRef(false);
  const heading = useId();
  const description = useId();
  const reduced = useReducedMotion();
  // Keep the Drawer spring and scroll lock; let the native dialog own focus
  // and Escape. No exit presence: attachment viewers disappear on close.
  useLayoutEffect(() => {
    const node = dialog.current!;
    const previous = document.body.style.overflow;
    node.showModal();
    node.querySelector<HTMLElement>('[data-initial-focus]')?.focus({ preventScroll: true });
    document.body.style.overflow = 'hidden';
    return () => { node.close(); document.body.style.overflow = previous; };
  }, []);
  const scrollKey = preview?.entryId ?? title;
  useLayoutEffect(() => {
    const body = dialog.current?.querySelector<HTMLElement>('.panel-body');
    if (body) body.scrollTop = 0;
  }, [scrollKey]);
  const content = <>
    <header className="panel-head">
      <hgroup>
        {eyebrow && <p className="panel-eyebrow">{eyebrow}</p>}
        <h2 id={heading}>{title}</h2>
        {subtitle && <p id={description}>{subtitle}</p>}
      </hgroup>
      <Button type="button" label="关闭面板" aria-label="关闭面板" isIconOnly variant="ghost" size="sm" icon={<X size="1.125rem" />}
        data-initial-focus={preview ? '' : undefined} isDisabled={busy} onClick={onClose} />
    </header>
    {children}
  </>;
  const dismissOnEscape = (event: SyntheticEvent<HTMLDialogElement>) => {
    event.preventDefault(); if (!busy) onClose();
  };
  function revealFocus({ target }: FocusEvent<HTMLDialogElement>) {
    // Native focus scrolling may reveal the caret without revealing the whole field.
    if (target instanceof HTMLElement && target.matches(':focus-visible') && target.closest('.panel-body')) {
      target.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
    }
  }
  if (preview) return (
    <dialog ref={dialog} className="entry-view" aria-labelledby={heading} aria-describedby={subtitle ? description : undefined}
      onCancel={dismissOnEscape} onFocus={revealFocus}
      onPointerDown={event => { startedOnBackdrop.current = event.target === event.currentTarget; }}
      onClick={event => {
        if (!busy && startedOnBackdrop.current && event.target === event.currentTarget) onClose();
        startedOnBackdrop.current = false;
      }}>
      {preview.stage}
      <motion.section className="panel panel-drawer entry-view-details"
        initial={reduced ? false : { x: 'var(--drawer-enter-x)' }} animate={{ x: '0%' }} transition={reduced ? { duration: 0 } : SPRING_PANEL}>
        {content}
      </motion.section>
    </dialog>
  );
  return (
    <motion.dialog ref={dialog}
      initial={reduced ? false : drawer ? { x: 'var(--drawer-enter-x)' } : { opacity: 0 }}
      animate={drawer ? { x: '0%' } : { opacity: 1 }}
      transition={reduced ? { duration: 0 } : drawer ? SPRING_PANEL : { duration: .16, ease: EASE_OUT }} className={drawer ? 'panel panel-drawer' : 'panel'}
      role={alert ? 'alertdialog' : undefined} aria-labelledby={heading} aria-describedby={subtitle ? description : undefined}
      onCancel={dismissOnEscape} onFocus={revealFocus}>
      {content}
    </motion.dialog>
  );
}

export function Field({ label, children, description }: { label: string; children: ReactNode; description?: string }) {
  return <section className="field"><label><strong>{label}</strong>{children}</label>{description && <small>{description}</small>}</section>;
}

export function Confirmation({ question, onConfirm, onCancel, busy, toTrash }: {
  question: string; onConfirm: () => void; onCancel: () => void; busy: boolean; toTrash?: boolean;
}) {
  return (
    <aside className="confirm" data-reversible={toTrash || undefined}>
      <p>{question}</p>
      <footer className="actions">
        <Button type="button" label={toTrash ? '取消' : '取消删除'} variant="secondary" isDisabled={busy} onClick={onCancel} />
        <Button type="button" label={toTrash ? '确认移入回收站' : '确认删除'} variant={toTrash ? 'primary' : 'destructive'} isLoading={busy} onClick={onConfirm} />
      </footer>
    </aside>
  );
}

export function Empty({ icon, title, description, action }: {
  icon: ReactNode; title: string; description: string; action?: ReactNode;
}) {
  return (
    <section className="empty">
      <i className="empty-icon" aria-hidden="true">{icon}</i>
      <h2>{title}</h2>
      <p>{description}</p>
      {action}
    </section>
  );
}
