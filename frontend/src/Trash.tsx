import { Badge, Button } from '@astryxdesign/core';
import { FileText, Folder, List, RotateCcw, Search, Trash2 } from 'lucide-react';
import { useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { ApiError, sendJson, trashItemPath, trashPath, type PurgePreview, type TrashItem } from './api';
import { CatalogSearch } from './CatalogControls';
import { Empty, Panel, Problem, useJob, useResource } from './ui';

const kindLabel = { collection: '合集', list: '列表', entry: '条目' } as const;
const kindIcon = { collection: Folder, list: List, entry: FileText } as const;
const dateFormat = new Intl.DateTimeFormat('zh-CN', { dateStyle: 'medium', timeStyle: 'short' });
const isConflict = (error: unknown) => error instanceof ApiError && error.status === 409;

export function Trash({ search, heading, onChanged }: {
  search: RefObject<HTMLInputElement | null>;
  heading: RefObject<HTMLHeadingElement | null>;
  onChanged: () => void;
}) {
  const trash = useResource<TrashItem[]>(trashPath);
  const job = useJob();
  const [query, setQuery] = useState('');
  const [notice, setNotice] = useState('');
  const [purging, setPurging] = useState<TrashItem>();
  const rows = useRef<HTMLUListElement>(null);
  const focusAfter = useRef<{ index: number; previous?: TrashItem[] }>(null);
  const needle = query.trim().toLocaleLowerCase();
  const items = trash.value?.filter(item => !needle || [item.name, item.collection_name, kindLabel[item.kind]]
    .some(field => field?.toLocaleLowerCase().includes(needle)));

  useLayoutEffect(() => {
    const pending = focusAfter.current;
    if (!pending || trash.loading || (trash.value === pending.previous && !trash.error)) return;
    focusAfter.current = null;
    const action = rows.current?.children[pending.index]?.querySelector<HTMLButtonElement>('button');
    (action ?? heading.current)?.focus();
  }, [trash.loading, trash.value, trash.error, heading]);

  function finish(item: TrashItem, label: string) {
    focusAfter.current = { index: Math.max(0, items?.findIndex(row => row.revision === item.revision) ?? 0), previous: trash.value };
    setNotice(`${label}「${item.name}」。`);
    trash.reload();
    onChanged();
  }

  function restore(item: TrashItem) {
    setNotice('');
    void job.run(async () => {
      try {
        await sendJson(`${trashItemPath(item)}/restore`, 'POST', { revision: item.revision });
      } catch (error) {
        if (!isConflict(error)) throw error;
        trash.reload();
        onChanged();
        throw new Error('此项已变化，已重新读取回收站。');
      }
      finish(item, '已恢复');
    });
  }

  return <>
    <section className="catalog-tools">
      <CatalogSearch input={search} value={query} onChange={setQuery} clear={() => setQuery('')}
        scope="回收站" label="搜索回收站" placeholder="按名称、类型或原位置搜索…" />
    </section>
    <p className={notice ? 'trash-notice' : 'sr-only'} role="status">{notice}</p>
    <Problem message={trash.error} retry={trash.reload} />
    <Problem message={job.error} />
    <section className="results" aria-label="回收站内容">
      <header className="results-head">
        <h2>{needle ? '搜索结果' : '已移入的项目'}</h2>
        {items && <Badge label={`${items.length} 项`} />}
        {!trash.value && trash.loading && <p className="muted" role="status">正在读取回收站…</p>}
      </header>
      {items?.length ? <ul className="trash-rows" ref={rows}>
        {items.map(item => {
          const Icon = kindIcon[item.kind];
          const date = new Date(item.trashed_at);
          return <li className="record trash-row" key={item.revision}>
            <i className="file-icon" aria-hidden="true"><Icon size="1rem" /></i>
            <hgroup className="record-main">
              <h3>{item.name}</h3>
              <p className="muted">{kindLabel[item.kind]} · 原位置：{item.collection_name ?? '资料库'} · 移入于 <time dateTime={date.toISOString()}>{dateFormat.format(date)}</time></p>
            </hgroup>
            <section className="actions trash-actions" aria-label={`${item.name}的回收站操作`}>
              <Button type="button" label="恢复" aria-label={`恢复 ${item.name}`} variant="secondary" size="sm"
                icon={<RotateCcw size="1rem" aria-hidden="true" />} isDisabled={trash.loading || job.busy} onClick={() => restore(item)} />
              <Button type="button" label="永久删除" aria-label={`永久删除 ${item.name}`} variant="ghost" size="sm"
                className="danger-text" isDisabled={trash.loading || job.busy} onClick={() => { setNotice(''); job.setError(''); setPurging(item); }} />
            </section>
          </li>;
        })}
      </ul> : items && <Empty icon={needle ? <Search size="1.65rem" /> : <Trash2 size="1.65rem" />}
        title={needle ? '没有匹配的项目' : '回收站为空'}
        description={needle ? '试试其他关键词，或清空搜索查看所有项目。' : '移入回收站的合集、列表和条目会显示在这里。'} />}
    </section>
    {purging && <PurgePanel item={purging} close={() => setPurging(undefined)} onStale={() => { trash.reload(); onChanged(); }}
      onPurged={item => { setPurging(undefined); finish(item, '已永久删除'); }} />}
  </>;
}

function impact({ object, effects }: PurgePreview['preview']) {
  const count = (kind: string) => effects[kind]?.count ?? 0;
  if (object.kind === 'list') return `将移除 ${count('entries_unlinked')} 个条目与此列表的关联，不会删除这些条目或附件。`;
  if (object.kind === 'entry') return `将永久删除此条目及其 ${count('attachments')} 个附件。`;
  return `将永久删除此合集及其中的 ${count('entries')} 个条目、${count('lists')} 张列表、${count('tags')} 个标签和 ${count('attachments')} 个附件。`;
}

function PurgePanel({ item, close, onStale, onPurged }: {
  item: TrashItem; close: () => void; onStale: () => void; onPurged: (item: TrashItem) => void;
}) {
  const path = trashItemPath(item);
  const preview = useResource<PurgePreview>(`${path}/purge-preview`);
  const job = useJob();
  const confirmation = !preview.loading && !preview.error ? preview.value : undefined;
  return <Panel title={`永久删除「${confirmation?.preview.object.name ?? item.name}」？`} alert
    subtitle="此操作无法撤销。" busy={job.busy} onClose={close}>
    <section className="panel-body form-stack">
      {preview.loading && <p role="status">正在检查删除影响…</p>}
      {confirmation && <p>{impact(confirmation.preview)}</p>}
      <Problem message={preview.error && '无法读取删除影响，项目可能已不在回收站。'} retry={preview.reload} />
      <Problem message={job.error} />
      <footer className="actions trash-actions">
        <Button type="button" label="取消" variant="secondary" data-initial-focus isDisabled={job.busy} onClick={close} />
        <Button type="button" label="永久删除" variant="destructive" isDisabled={!confirmation} isLoading={job.busy}
          onClick={() => void job.run(async () => {
            if (!confirmation) return;
            try {
              await sendJson(`${path}/purge`, 'POST', { confirmation: confirmation.confirmation });
            } catch (error) {
              if (!isConflict(error)) throw error;
              onStale();
              preview.reload();
              throw new Error('删除影响已变化，请核对最新内容后再确认。');
            }
            onPurged(confirmation.preview.object);
          })} />
      </footer>
    </section>
  </Panel>;
}
