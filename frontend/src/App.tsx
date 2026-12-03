// Catalog frame adapted from Astryx's library template.
// Copyright (c) Meta Platforms, Inc. and affiliates. See vendor/astryx/LICENSE.
import { Badge, Button } from '@astryxdesign/core';
import {
  Archive, ChevronRight, FolderPlus, LayoutGrid, Layers3, Menu,
  PackageOpen, Pencil, Plus, Search, Trash2, Users, X,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { collection as collectionPath, entriesPath, type Author, type Collection, type Entry, type Named, type Navigation, type Tag } from './api';
import { CatalogSearch, CatalogViewTools, CollectionGroup } from './CatalogControls';
import { LibrarySidebar } from './LibrarySidebar';
import { MasonryGallery } from './MasonryGallery';
import { EntryCard, EntryPanel } from './Entries';
import { Directory, NamePanel, type NameTarget } from './Manage';
import { Trash } from './Trash';
import { Share } from './Share';
import { Empty, Problem, useGitHubRefresh, useResource } from './ui';

type Overlay = { kind: 'name'; target: NameTarget } | { kind: 'tags'; collectionId: number }
  | { kind: 'authors' | 'share' } | { kind: 'entry'; id?: number; resultIds?: number[] };
const noAuthors: Author[] = [];
const noTags: Tag[] = [];
const noCollections: Collection[] = [];

export default function App() {
  const [selection, setSelection] = useState<{ collectionId?: number; listId?: number }>({});
  const [text, setText] = useState('');
  const [query, setQuery] = useState('');
  const [overlay, setOverlay] = useState<Overlay>();
  const [navOpen, setNavOpen] = useState(false);
  const [inTrash, setInTrash] = useState(false);
  const [moveNotice, setMoveNotice] = useState('');
  const [showDescriptions, setShowDescriptions] = useState(false);
  const [showRegularAuthors, setShowRegularAuthors] = useState(false);
  const search = useRef<HTMLInputElement>(null);
  const main = useRef<HTMLElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const navigation = useResource<Navigation>('/api/navigation');
  const authors = useResource<Author[]>('/api/authors');
  const reloadNavigation = navigation.reload;
  const reloadAuthors = authors.reload;
  const imported = useCallback(() => { reloadNavigation(); reloadAuthors(); }, [reloadNavigation, reloadAuthors]);
  const collections = navigation.value?.collections ?? noCollections;
  const scope = collections.find(item => item.id === selection.collectionId) ?? collections[0];
  const list = selection.collectionId === scope?.id ? scope?.lists.find(item => item.id === selection.listId) : undefined;
  const tags = useResource<Tag[]>(scope && !inTrash ? `${collectionPath(scope.id)}/tags` : undefined);
  const tagScope = overlay?.kind === 'tags' ? collections.find(group => group.id === overlay.collectionId) : undefined;
  const otherTags = useResource<Tag[]>(tagScope && tagScope.id !== scope?.id ? `${collectionPath(tagScope.id)}/tags` : undefined);
  const directoryTags = tagScope?.id === scope?.id ? tags : otherTags;
  const entries = useResource<Entry[]>(scope && !inTrash ? entriesPath(scope.id, list?.id, query) : undefined);
  useGitHubRefresh(entries.error ? undefined : entries.value, entries.reload);
  const canEdit = authors.value !== undefined && tags.value !== undefined && !authors.error && !tags.error;
  const resultIds = overlay?.kind === 'entry' ? overlay.resultIds : undefined;
  const resultIndex = overlay?.kind === 'entry' && overlay.id !== undefined ? resultIds?.indexOf(overlay.id) ?? -1 : -1;

  useEffect(() => {
    const timer = window.setTimeout(() => setQuery(text), 220);
    return () => window.clearTimeout(timer);
  }, [text]);
  useEffect(() => {
    if (overlay) return;
    function shortcut(event: KeyboardEvent) {
      if (event.target instanceof Element && event.target.closest('dialog')) return;
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k' && search.current) {
        event.preventDefault(); setNavOpen(false); search.current.focus();
      }
    }
    window.addEventListener('keydown', shortcut);
    return () => window.removeEventListener('keydown', shortcut);
  }, [overlay]);
  function select(collectionId?: number, listId?: number) {
    setSelection({ collectionId, listId }); setText(''); setQuery(''); setNavOpen(false);
    setInTrash(false); setMoveNotice('');
    if (navOpen || inTrash) main.current?.focus();
  }
  function openTrash() {
    setInTrash(true); setNavOpen(false); setMoveNotice('');
    main.current?.focus();
  }
  const close = () => setOverlay(undefined);
  function moved(name: string) {
    close();
    setMoveNotice(`已将「${name}」移入回收站。`);
    requestAnimationFrame(() => main.current?.focus());
  }
  const createCollection = () => setOverlay({ kind: 'name', target: { kind: 'collection' } });
  const editList = (collectionId: number, existing?: Named) => setOverlay({ kind: 'name', target: { kind: 'list', collectionId, existing } });
  const createEntry = () => setOverlay({ kind: 'entry' });
  const openEntry = (id: number) => setOverlay({ kind: 'entry', id, resultIds: entries.value?.map(entry => entry.id) });
  const newEntry = <Button type="button" label="新建条目" variant="primary" icon={<Plus size="1rem" />} isDisabled={!canEdit} onClick={createEntry} />;
  const title = inTrash ? '回收站' : list?.name ?? (scope ? '全部条目' : '工作台');

  return (
    <section className="library-shell">
      <a className="skip-link" href="#catalog">跳到资料内容</a>
      <LibrarySidebar onKeyDown={event => {
        if (event.key === 'Escape' && navOpen) { setNavOpen(false); document.getElementById('nav-toggle')?.focus(); }
      }}>
        <header className="brand">
          <i className="brand-mark" aria-hidden="true"><Layers3 size="1.3rem" strokeWidth={1.8} /></i>
          <hgroup><strong>个人资料库</strong><p>本地工作空间</p></hgroup>
          <Button type="button" className="nav-toggle" id="nav-toggle" label={navOpen ? '收起合集导航' : '展开合集导航'} aria-label={navOpen ? '收起合集导航' : '展开合集导航'}
            aria-controls="site-navigation" aria-expanded={navOpen} isIconOnly variant="secondary" size="sm" icon={navOpen ? <X size="1rem" /> : <Menu size="1rem" />} onClick={() => setNavOpen(open => !open)} />
        </header>
        <nav id="site-navigation" className="navigation" aria-label="资料库导航" data-open={navOpen}>
          <section className="collection-nav">
            <header className="nav-label">
              <h2>我的合集</h2>
              <Button type="button" label="新建合集" aria-label="新建合集" title="新建合集" isIconOnly variant="ghost" size="sm" icon={<Plus size="1rem" />} onClick={createCollection} />
            </header>
            {collections.map(group => <CollectionGroup key={group.id} group={group} current={!inTrash && scope?.id === group.id} listId={list?.id} select={select}
              edit={() => setOverlay({ kind: 'name', target: { kind: 'collection', existing: group } })}
              manageTags={() => setOverlay({ kind: 'tags', collectionId: group.id })}
              editList={item => editList(group.id, item)} />)}
            {!scope && <p className="nav-empty">{navigation.loading ? '正在读取合集…' : '尚无合集'}</p>}
          </section>
          <footer className="nav-footer">
            <Button type="button" className="nav-row" label="回收站" variant="ghost" size="sm"
              aria-current={inTrash ? 'page' : undefined} icon={<Trash2 size="1rem" aria-hidden="true" />} onClick={openTrash} />
            <button type="button" className="nav-row" onClick={() => setOverlay({ kind: 'authors' })}><Users size="1rem" aria-hidden="true" />作者管理</button>
            <Button type="button" className="nav-row" label="整库分享" variant="ghost" size="sm" icon={<PackageOpen size="1rem" aria-hidden="true" />}
              onClick={() => setOverlay({ kind: 'share' })} />
          </footer>
        </nav>
      </LibrarySidebar>
      <section className="workspace" data-view-tools={!inTrash && scope ? '' : undefined}>
        <header className="topbar">
          <ol className="breadcrumb" aria-label="当前位置">
            <li><Archive size="1rem" aria-hidden="true" />资料库</li>
            {inTrash ? <li><ChevronRight size=".85rem" aria-hidden="true" />回收站</li> : <>
              {scope && <li><ChevronRight size=".85rem" aria-hidden="true" />{scope.name}</li>}
              {list && <li><ChevronRight size=".85rem" aria-hidden="true" />{list.name}</li>}
            </>}
          </ol>
          <p className="local-state" title={navigation.error ? '资料库连接失败' : '资料由本机服务保存'} data-state={navigation.error ? 'error' : navigation.loading ? 'loading' : 'ready'}>
            <i aria-hidden="true" />{navigation.error ? '连接失败' : navigation.loading ? '连接中' : '本地资料库'}
          </p>
        </header>
        <main ref={main} id="catalog" className="catalog" tabIndex={-1} aria-labelledby="workspace-title">
          <header className="workspace-head">
            <hgroup>
              <p className="eyebrow">{!inTrash && scope ? `${list ? '列表' : '合集'} / ${scope.name}` : '资料工作台'}</p>
              <h1 ref={heading} id="workspace-title" tabIndex={-1}>{title}</h1>
              {inTrash && <p>这里的项目可以恢复。永久删除后无法撤销，回收站不会自动清理。</p>}
            </hgroup>
            {inTrash ? <Button type="button" label="返回资料库" variant="secondary" onClick={() => select(scope?.id, list?.id)} /> : scope && newEntry}
          </header>
          <Problem message={navigation.error} retry={navigation.reload} />
          {!inTrash && <Problem message={authors.error} retry={authors.reload} />}
          {!inTrash && <aside className={moveNotice ? 'trash-notice actions split' : 'sr-only'}>
            <p role="status">{moveNotice}</p>
            {moveNotice && <Button type="button" label="查看回收站" variant="ghost" size="sm" onClick={openTrash} />}
          </aside>}
          {inTrash ? <Trash search={search} heading={heading} onChanged={navigation.reload} /> : !scope ? (!navigation.value && navigation.loading ? <p role="status" className="muted">正在读取资料库…</p> : navigation.value && <Empty
            icon={<FolderPlus size="1.75rem" strokeWidth={1.45} />} title="从第一个合集开始"
            description="合集是资料的归属地。建立合集后，就能添加条目，再用列表与标签组织它们。"
            action={<Button type="button" label="新建合集" variant="primary" icon={<Plus size="1rem" />} onClick={createCollection} />} />) : <>
            <section className="catalog-tools">
              <CatalogSearch input={search} value={text} onChange={setText} scope={list ? `${scope.name} / ${list.name}` : scope.name}
                submit={() => setQuery(text)} clear={() => { setText(''); setQuery(''); }} />
              {list && <section className="actions catalog-actions" aria-label="组织工具">
                <Button type="button" label="编辑列表" variant="ghost" size="sm" icon={<Pencil size=".875rem" />} onClick={() => editList(scope.id, list)} />
              </section>}
            </section>
            <Problem message={tags.error} retry={tags.reload} />
            <Problem message={entries.error} retry={entries.reload} />
            <section className="catalog-results" aria-label="条目结果">
              <section className="results">
                <header className="results-head">
                  <h2>{query.trim() ? '搜索结果' : '条目一览'}</h2>
                  {entries.value && <Badge label={`${entries.value.length} 条`} />}
                  {!entries.value && entries.loading && <p className="muted" role="status">正在读取…</p>}
                </header>
                {entries.value?.length ? <MasonryGallery>
                  {entries.value.map(entry => <EntryCard key={entry.id} entry={entry} authors={authors.value ?? noAuthors} tags={tags.value ?? noTags}
                    showDescription={showDescriptions} showRegularAuthors={showRegularAuthors} onOpen={() => openEntry(entry.id)} />)}
                </MasonryGallery> : entries.value && <Empty icon={query.trim() ? <Search size="1.65rem" strokeWidth={1.45} /> : <LayoutGrid size="1.65rem" strokeWidth={1.45} />}
                  title={query.trim() ? '没有匹配的条目' : list ? '这个列表还没有条目' : '这个合集还没有条目'}
                  description={query.trim() ? '试试其他关键词，或清空搜索查看当前范围内的全部条目。' : list ? '新建条目，或从「全部条目」编辑现有条目并加入这个列表。' : '可以先收藏一个链接，写一段笔记，或上传一份文件。'} />}
              </section>
              <CatalogViewTools showDescriptions={showDescriptions} toggleDescriptions={() => setShowDescriptions(value => !value)}
                showRegularAuthors={showRegularAuthors} toggleRegularAuthors={() => setShowRegularAuthors(value => !value)} />
            </section>
          </>}
        </main>
      </section>
      {overlay?.kind === 'name' && <NamePanel target={overlay.target} onClose={close}
        onSaved={item => {
          const target = overlay.target;
          if (!target.existing) target.kind === 'collection' ? select(item.id) : select(target.collectionId, item.id);
          navigation.reload(); close();
        }} onDeleted={() => {
          const target = overlay.target;
          const activeId = target.kind === 'collection' ? scope?.id : list?.id;
          if (!inTrash && target.existing?.id === activeId) {
            select(target.kind === 'collection' ? undefined : target.collectionId); entries.reload();
          }
          navigation.reload(); moved(target.existing?.name ?? (target.kind === 'list' ? '列表' : '合集'));
        }} />}
      <Share open={overlay?.kind === 'share'} onClose={close} onImported={imported} />
      {overlay?.kind === 'authors' && <Directory kind="authors" items={authors.value ?? noAuthors} loading={authors.loading} error={authors.error} retry={authors.reload} onClose={close} onChanged={authors.reload} />}
      {tagScope && <Directory kind="tags" scope={tagScope} items={directoryTags.value ?? noTags} loading={directoryTags.loading} error={directoryTags.error} retry={directoryTags.reload} onClose={close}
        onChanged={() => { directoryTags.reload(); if (tagScope.id === scope?.id) entries.reload(); }} />}
      {overlay?.kind === 'entry' && scope && <EntryPanel key={overlay.id === undefined ? 'new' : 'existing'} id={overlay.id} scope={scope} currentList={list?.id}
        previousId={resultIndex > 0 ? resultIds?.[resultIndex - 1] : undefined} nextId={resultIndex >= 0 ? resultIds?.[resultIndex + 1] : undefined}
        onNavigate={id => setOverlay({ ...overlay, id })}
        authors={authors.value ?? noAuthors} tags={tags.value ?? noTags} canEdit={canEdit} onClose={close} onChanged={entries.reload}
        onMovedToTrash={entry => { entries.reload(); moved(entry.title); }}
        onCreated={id => { setOverlay({ kind: 'entry', id }); }} />}
    </section>
  );
}
