import { Button, CheckboxInput } from '@astryxdesign/core';
import { ArrowUpRight, CalendarDays, ChevronLeft, ChevronRight, FileText, Github, Image as ImageIcon, Link2, Pencil, Plus, Star, UserRound } from 'lucide-react';
import { useId, useMemo, useState } from 'react';
import {
  attachmentPath, collection, entryPath, httpLink, reason, remove, upload, write,
  type Author, type CardType, type Collection, type Entry, type EntryInput, type Repo, type Tag,
} from './api';
import { AttachmentList, FilePicker, fileSize } from './Attachments';
import { Confirmation, Field, Panel, Problem, useGitHubRefresh, useJob, useResource } from './ui';

const typeLabel: Record<CardType, string> = { regular: '常规', illustration: '插画' };
const repoStatus: Record<Repo['status'], string> = { pending: '获取中', ready: '已更新', stale: '缓存数据', unavailable: '暂不可用' };

function RepoList({ repos }: { repos: Repo[] }) {
  return <ul className="repos" aria-label="GitHub 仓库">{repos.map(repo => (
    <li key={`${repo.owner}/${repo.repo}`}>
      <a href={`https://github.com/${encodeURIComponent(repo.owner)}/${encodeURIComponent(repo.repo)}`} target="_blank" rel="noreferrer">
        <Github size=".875rem" aria-hidden="true" />{repo.owner}/{repo.repo}
      </a>
      <p className="repo-metrics">
        <b data-status={repo.status}>{repoStatus[repo.status]}</b>
        {(repo.stars !== null || repo.last_commit_at !== null) && <>
          {repo.stars !== null && <small title="Star 数"><Star size=".75rem" aria-hidden="true" /><i className="sr-only">Star：</i>{repo.stars.toLocaleString('zh-CN')}</small>}
          {repo.last_commit_at && <small title="默认分支最新提交日期"><CalendarDays size=".75rem" aria-hidden="true" /><i className="sr-only">最新提交：</i><time dateTime={repo.last_commit_at}>{repo.last_commit_at.slice(0, 10)}</time></small>}
        </>}
      </p>
    </li>
  ))}</ul>;
}

function Cover({ entry }: { entry: Entry }) {
  const [failed, setFailed] = useState(false);
  const attachment = entry.attachments.find(a => a.id === entry.cover_attachment_id);
  return <figure className={!attachment || failed ? 'card-cover no-cover' : 'card-cover'}>
    {attachment && !failed
      ? <img src={`${attachmentPath(attachment.id)}/preview`} alt={`封面：${attachment.name}`} loading="lazy" decoding="async" onError={() => setFailed(true)} />
      : <>{entry.card_type === 'illustration' ? <ImageIcon aria-hidden="true" /> : <FileText aria-hidden="true" />}{failed && <figcaption>封面无法显示</figcaption>}</>}
  </figure>;
}

function Tokens({ labels }: { labels: string[] }) {
  return <ul className="tokens">{labels.map((label, i) => <li key={i}>{label}</li>)}</ul>;
}

type Lookups = { authors: Author[]; tags: Tag[] };

export function EntryCard({ entry, authors, tags, showDescription, showRegularAuthors, onOpen }: Lookups & {
  entry: Entry; showDescription: boolean; showRegularAuthors: boolean; onOpen: () => void;
}) {
  const subtitleId = useId();
  const tagNames = entry.tag_ids.map(id => tags.find(tag => tag.id === id)?.name ?? `#${id}`);
  const authorNames = showRegularAuthors || entry.card_type === 'illustration'
    ? entry.author_ids.map(id => authors.find(author => author.id === id)?.name ?? id)
    : [];
  const showCover = entry.cover_attachment_id !== null || entry.card_type === 'illustration';
  const repos = entry.github.length > 0 ? <RepoList repos={entry.github} /> : null;
  const description = showDescription && entry.description.trim() ? entry.description : null;
  const hasAttribution = authorNames.length > 0 || tagNames.length > 0;
  const inlineRepos = showCover ? repos : null;
  return (
    <article className="entry-card" data-type={entry.card_type} aria-label={entry.title}>
      {showCover && <Cover key={entry.cover_attachment_id} entry={entry} />}
      <section className="card-info">
        {!showCover && repos}
        <hgroup>
          <h3><button type="button" className="card-target" aria-describedby={entry.subtitle ? subtitleId : undefined} onClick={onOpen}>{entry.title}<ArrowUpRight size="1rem" aria-hidden="true" /></button></h3>
          {entry.subtitle && <p id={subtitleId} className="entry-subtitle">{entry.subtitle}</p>}
        </hgroup>
        {(description || inlineRepos || hasAttribution) && <section className="card-details">
          {description && <p className="description">{description}</p>}
          {inlineRepos}
          {hasAttribution && <footer className="card-meta">
            {authorNames.length > 0 && <p className="card-authors"><UserRound size="var(--space-4)" aria-hidden="true" /><i className="sr-only">作者：</i>{authorNames.join('、')}</p>}
            {tagNames.length > 0 && <Tokens labels={tagNames} />}
          </footer>}
        </section>}
      </section>
    </article>
  );
}

function DetailCover({ entry }: { entry: Entry }) {
  const [failed, setFailed] = useState(false);
  const cover = entry.attachments.find(file => file.id === entry.cover_attachment_id);
  return cover && !failed
    ? <img src={`${attachmentPath(cover.id)}/preview`} alt={`封面：${cover.name}`} decoding="async" onError={() => setFailed(true)} />
    : <p className="entry-view-placeholder">{failed ? '封面无法显示' : '未设置封面'}</p>;
}

export function EntryPanel({ id, scope, currentList, authors, tags, canEdit, previousId, nextId, onNavigate, onClose, onChanged, onCreated, onMovedToTrash }: Lookups & {
  id?: number; scope: Collection; currentList?: number; canEdit: boolean; onClose: () => void;
  previousId?: number; nextId?: number; onNavigate: (id: number) => void;
  onChanged: () => void; onCreated: (id: number) => void; onMovedToTrash: (entry: Entry) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const record = useResource<Entry>(id === undefined ? undefined : entryPath(id));
  const recordList = useMemo(() => record.value ? [record.value] : undefined, [record.value]);
  useGitHubRefresh(editing || record.error ? undefined : recordList, record.reload);
  const job = useJob();
  if (id === undefined || editing) return (
    <EntryEditor existing={record.value} scope={scope} currentList={currentList} tags={tags} authors={authors} onChanged={onChanged}
      onDone={entry => {
        if (id === undefined) onCreated(entry.id);
        else { record.reload(); setEditing(false); }
      }} onCancel={() => {
        if (id === undefined) onClose();
        else { record.reload(); setEditing(false); }
      }} />
  );
  const entry = record.value;
  function step(target?: number) {
    if (target === undefined || job.busy || confirm) return;
    job.setError('');
    onNavigate(target);
  }
  const stage = <section className="entry-view-stage" aria-label="条目封面与切换">
    <Button type="button" label="上一条" title="上一条" isIconOnly variant="secondary" size="lg"
      isDisabled={previousId === undefined || job.busy || confirm} className="catalog-icon-button entry-view-arrow"
      icon={<ChevronLeft size="1.25rem" aria-hidden="true" />} onClick={() => step(previousId)} />
    <figure className="entry-view-cover">{entry && <DetailCover key={entry.cover_attachment_id} entry={entry} />}</figure>
    <Button type="button" label="下一条" title="下一条" isIconOnly variant="secondary" size="lg"
      isDisabled={nextId === undefined || job.busy || confirm} className="catalog-icon-button entry-view-arrow"
      icon={<ChevronRight size="1.25rem" aria-hidden="true" />} onClick={() => step(nextId)} />
    <p className="sr-only" role="status">{entry?.title}</p>
  </section>;
  return (
    <Panel title={entry?.title ?? '条目详情'} subtitle={entry?.subtitle} eyebrow={`${scope.name}${entry ? ` · ${typeLabel[entry.card_type]}` : ''}`}
      preview={{ entryId: id, stage }} onClose={onClose} busy={job.busy}>
      <section className="panel-body detail">
        <Problem message={record.error} retry={record.reload} />
        <Problem message={job.error} />
        {!entry && record.loading && <p role="status">正在读取条目…</p>}
        {entry && <>
          <section className="detail-section">
            <header className="actions split">
              <h3>{entry.description ? '简介' : '条目信息'}</h3>
              <Button type="button" label="编辑条目" variant="primary" icon={<Pencil size=".9rem" />} isDisabled={!canEdit || job.busy || confirm} onClick={() => setEditing(true)} />
            </header>
            {entry.description && <p className="description">{entry.description}</p>}
          </section>
          <section className="detail-section">
            <h3>归档信息</h3>
            <dl className="metadata">
              <dt>列表</dt><dd>{entry.list_ids.length ? <Tokens labels={entry.list_ids.map(id => scope.lists.find(list => list.id === id)?.name ?? `#${id}`)} /> : '未加入列表'}</dd>
              <dt>标签</dt><dd>{entry.tag_ids.length ? <Tokens labels={entry.tag_ids.map(id => tags.find(tag => tag.id === id)?.name ?? `#${id}`)} /> : '无'}</dd>
              <dt>作者</dt><dd>{entry.author_ids.length ? <ul className="tokens">
                {entry.author_ids.map(id => {
                  const author = authors.find(item => item.id === id);
                  const link = author ? httpLink(author.url) : null;
                  return <li key={id}>{link ? <a href={link} title={id} target="_blank" rel="noreferrer">{author?.name}<ArrowUpRight size=".8rem" aria-hidden="true" /></a> : author?.name ?? id}</li>;
                })}
              </ul> : '无'}</dd>
            </dl>
          </section>
          {entry.links.length > 0 && <section className="detail-section">
            <h3>链接</h3>
            <ul className="link-list">{entry.links.map((link, i) => {
              const href = httpLink(link);
              return <li key={i}><Link2 size=".9rem" aria-hidden="true" />{href ? <a href={href} target="_blank" rel="noreferrer">{link}</a> : link}</li>;
            })}</ul>
          </section>}
          {entry.github.length > 0 && <section className="detail-section"><h3>GitHub 仓库</h3><RepoList repos={entry.github} /></section>}
          <AttachmentList attachments={entry.attachments} coverId={entry.cover_attachment_id} />
          {confirm && <Confirmation toTrash question={`将「${entry.title}」移入回收站？附件会保留，条目可以恢复。`} busy={job.busy} onCancel={() => setConfirm(false)}
            onConfirm={() => void job.run(async () => { await remove(entryPath(entry.id)); onMovedToTrash(entry); })} />}
          {!confirm && <footer className="actions"><Button type="button" label="移入回收站" variant="ghost" onClick={() => setConfirm(true)} /></footer>}
        </>}
      </section>
    </Panel>
  );
}

type EditorProps = Lookups & {
  existing?: Entry; scope: Collection; currentList?: number;
  onChanged: () => void; onDone: (entry: Entry) => void; onCancel: () => void;
};

function EntryEditor({ existing, scope, currentList, authors, tags, onChanged, onDone, onCancel }: EditorProps) {
  const [entry, setEntry] = useState(existing);
  const [draft, setDraft] = useState<EntryInput>(() => existing ? {
    title: existing.title, subtitle: existing.subtitle, description: existing.description, card_type: existing.card_type,
    links: existing.links, author_ids: existing.author_ids, list_ids: existing.list_ids, tag_ids: existing.tag_ids,
  } : {
    title: '', subtitle: '', description: '', card_type: 'regular', links: [], author_ids: [],
    list_ids: currentList === undefined ? [] : [currentList], tag_ids: [],
  });
  const [linkRows, setLinkRows] = useState(() => draft.links.map((value, key) => ({ key, value })));
  const [nextLinkKey, setNextLinkKey] = useState(linkRows.length);
  const [queued, setQueued] = useState<File[]>([]);
  const [activity, setActivity] = useState('');
  const job = useJob();
  function set<K extends keyof EntryInput>(key: K, value: EntryInput[K]) { setDraft(previous => ({ ...previous, [key]: value })); }
  async function uploadFiles(files: File[], current: Entry) {
    const failures: { file: File; error: string }[] = [];
    let result = current;
    for (let i = 0; i < files.length; i++) {
      const file = files[i]!;
      setActivity(`正在上传 ${i + 1}/${files.length}：${file.name}`);
      try {
        const attachment = await upload(current.id, file);
        result = { ...result, attachments: [...result.attachments, attachment] };
        setEntry(result);
      } catch (error) { failures.push({ file, error: reason(error) }); }
    }
    setActivity('');
    setQueued(failures.map(failure => failure.file));
    onChanged();
    if (failures.length) {
      throw new Error(`条目已保存，以下附件未上传。可重试或移除后再保存。\n${failures.map(({ file, error }) => `${file.name}：${error}`).join('\n')}`);
    }
    return result;
  }
  function save() {
    const links = linkRows.map(row => row.value.trim()).filter(Boolean);
    if (!draft.title.trim()) { job.setError('请输入主标题。'); return; }
    if (links.some(link => !httpLink(link))) { job.setError('链接必须以 http:// 或 https:// 开头。'); return; }
    void job.run(async () => {
      const path = entry ? entryPath(entry.id) : `${collection(scope.id)}/entries`;
      const saved = await write<Entry>(path, entry ? 'PUT' : 'POST', { ...draft, title: draft.title.trim(), links });
      setEntry(saved);
      onChanged();
      const result = queued.length ? await uploadFiles(queued, saved) : saved;
      onDone(result);
    });
  }
  function pick(files: File[]) {
    setQueued(previous => [...previous, ...files]);
    job.setError('');
  }
  return (
    <Panel title={existing ? '编辑条目' : '新建条目'} eyebrow={`归属合集：${scope.name}`} drawer onClose={onCancel} busy={job.busy}>
      <form className="editor-form" onSubmit={event => { event.preventDefault(); save(); }}>
        <section className="panel-body form-stack">
          <fieldset className="form-stack" disabled={job.busy}>
            <Field label="主标题"><input required autoFocus value={draft.title} onChange={e => set('title', e.target.value)} /></Field>
            <Field label="副标题（可选）"><input value={draft.subtitle} onChange={e => set('subtitle', e.target.value)} /></Field>
            <Field label="简介（可选）"><textarea rows={4} placeholder="写下这份资料的内容或用途" value={draft.description} onChange={e => set('description', e.target.value)} /></Field>
            <Field label="卡片类型" description="常规封面居中裁切；插画封面按原比例完整显示。">
              <select value={draft.card_type} onChange={e => set('card_type', e.target.value as CardType)}>
                <option value="regular">常规</option><option value="illustration">插画</option>
              </select>
            </Field>
            <section className="detail-section">
              <header className="actions split">
                <h3>链接</h3>
                <Button type="button" label="添加链接" size="sm" variant="secondary" icon={<Plus size=".85rem" />} onClick={() => {
                  setLinkRows(rows => [...rows, { key: nextLinkKey, value: '' }]); setNextLinkKey(key => key + 1);
                }} />
              </header>
              {linkRows.length === 0 && <p className="muted">可添加原文、参考链接或公开 GitHub 仓库。</p>}
              {linkRows.map((row, i) => <section key={row.key} className="link-row">
                <Field label={`链接 ${i + 1}`}><input type="url" placeholder="https://" value={row.value} onChange={e => setLinkRows(rows => rows.map(item => item.key === row.key ? { ...item, value: e.target.value } : item))} /></Field>
                <Button type="button" label="移除" aria-label={`移除链接 ${i + 1}`} size="sm" variant="ghost" onClick={() => setLinkRows(rows => rows.filter(item => item.key !== row.key))} />
              </section>)}
            </section>
            <Choices legend="加入列表" empty="本合集还没有列表；条目仍会保存在「全部条目」。" items={scope.lists} checked={draft.list_ids} onChange={ids => set('list_ids', ids)} />
            <Choices legend="关联标签" empty="可在本合集的标签管理中创建标签。" items={tags} checked={draft.tag_ids} onChange={ids => set('tag_ids', ids)} />
            <Choices legend="关联作者" empty="可在侧栏的作者管理中创建全库作者。" items={authors} checked={draft.author_ids} onChange={ids => set('author_ids', ids)} />
          </fieldset>
          <AttachmentList attachments={entry?.attachments ?? []} coverId={entry?.cover_attachment_id ?? null} edit={entry ? {
            busy: job.busy,
            setCover: id => { void job.run(async () => {
              setEntry(await write<Entry>(`${entryPath(entry.id)}/cover`, 'PUT', { attachment_id: id })); onChanged();
            }); },
            remove: id => job.run(async () => {
              await remove(attachmentPath(id));
              setEntry({ ...entry, attachments: entry.attachments.filter(file => file.id !== id), cover_attachment_id: entry.cover_attachment_id === id ? null : entry.cover_attachment_id });
              onChanged();
            }),
          } : undefined} />
          <FilePicker disabled={job.busy} onPick={pick} />
          {queued.length > 0 && <section className="detail-section">
            <header className="actions split"><h3>待上传（{queued.length}）</h3>
              {entry && <Button type="button" label="上传附件" variant="secondary" size="sm" isDisabled={job.busy} onClick={() => void job.run(async () => { await uploadFiles(queued, entry); })} />}
            </header>
            <p className="muted">{entry ? '可单独上传，或与条目修改一起保存。' : '创建条目后会上传这些文件。'}</p>
            <ul className="records">{queued.map((file, index) => <li className="record" key={index}>
              <section className="record-main"><strong>{file.name}</strong><small>{fileSize(file.size)}</small></section>
              <Button type="button" label="移除" aria-label={`移除待上传 ${file.name}`} variant="ghost" size="sm" isDisabled={job.busy} onClick={() => setQueued(files => files.filter((_, i) => i !== index))} />
            </li>)}</ul>
          </section>}
        </section>
        <footer className="editor-foot">
          <Problem message={job.error} />
          {activity && <p role="status" className="muted">{activity}</p>}
          <section className="actions">
            <Button type="button" label="返回" variant="secondary" isDisabled={job.busy} onClick={onCancel} />
            <Button type="submit" label="保存条目" variant="primary" isLoading={job.busy} />
          </section>
        </footer>
      </form>
    </Panel>
  );
}

function Choices<T extends number | string>({ legend, empty, items, checked, onChange }: {
  legend: string; empty: string; items: { id: T; name: string }[]; checked: T[]; onChange: (ids: T[]) => void;
}) {
  return <fieldset className="choices">
    <legend>{legend}</legend>
    {items.length ? <ul>{items.map(item => (
      <li key={item.id}><CheckboxInput label={item.name} value={checked.includes(item.id)}
        onChange={value => onChange(value ? [...checked, item.id] : checked.filter(id => id !== item.id))} /></li>
    ))}</ul> : <p className="muted">{empty}</p>}
  </fieldset>;
}
