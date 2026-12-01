import { Button } from '@astryxdesign/core';
import { ExternalLink, Pencil, Plus, Tag as TagIcon, Users } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { authorPath, collection, httpLink, remove, write, type Alias, type Author, type Named, type Tag } from './api';
import { Confirmation, Empty, Field, Panel, Problem, useJob } from './ui';

export type NameTarget = { kind: 'collection' | 'list'; existing?: Named; collectionId?: number };

export function NamePanel({ target, onClose, onSaved, onDeleted }: {
  target: NameTarget; onClose: () => void; onSaved: (record: Named) => void; onDeleted: () => void;
}) {
  const { kind, existing, collectionId } = target;
  const noun = kind === 'collection' ? '合集' : '列表';
  const [name, setName] = useState(existing?.name ?? '');
  const [confirm, setConfirm] = useState(false);
  const job = useJob();
  const path = existing ? `/api/${kind === 'collection' ? 'collections' : 'lists'}/${existing.id}`
    : kind === 'collection' ? '/api/collections' : `${collection(collectionId!)}/lists`;
  return (
    <Panel title={`${existing ? '编辑' : '新建'}${noun}`} onClose={onClose} busy={job.busy}>
      <form className="panel-body form-stack" onSubmit={event => {
        event.preventDefault();
        if (!name.trim()) { job.setError(`请输入${noun}名称。`); return; }
        void job.run(async () => onSaved(await write<Named>(path, existing ? 'PUT' : 'POST', { name: name.trim() })));
      }}>
        <Field label={`${noun}名称`}>
          <input required autoFocus value={name} disabled={job.busy} onChange={event => setName(event.target.value)} />
        </Field>
        <Problem message={job.error} />
        {confirm && <Confirmation question={kind === 'collection'
          ? `删除「${existing?.name}」及其中的条目、列表和附件？此操作无法撤销。` : `删除「${existing?.name}」？其中的条目仍保留在合集的「全部条目」中。`}
          onCancel={() => setConfirm(false)} busy={job.busy} onConfirm={() => void job.run(async () => { await remove(path); onDeleted(); })} />}
        <footer className="actions split">
          {existing && !confirm && <Button type="button" label={`删除${noun}`} variant="ghost" className="danger-text" isDisabled={job.busy} onClick={() => setConfirm(true)} />}
          <Button type="submit" label="保存" variant="primary" isLoading={job.busy} isDisabled={confirm} className="push-end" />
        </footer>
      </form>
    </Panel>
  );
}

type DirectoryProps = { onClose: () => void; onChanged: () => void; loading: boolean; error?: string; retry: () => void } & (
  { kind: 'tags'; items: Tag[]; scope: Named } | { kind: 'authors'; items: Author[] }
);

export function Directory(props: DirectoryProps) {
  const [editing, setEditing] = useState<Tag | Author | null | undefined>();
  const noun = props.kind === 'tags' ? '标签' : '作者';
  const title = `${noun}管理`;
  const subtitle = props.kind === 'tags' ? `仅适用于「${props.scope.name}」合集。` : '这里的作者可以被任何合集引用。';
  if (editing !== undefined) {
    const end = () => { setEditing(undefined); props.onChanged(); };
    return <DirectoryForm kind={props.kind} collectionId={props.kind === 'tags' ? props.scope.id : undefined}
      existing={editing} onEnd={end} onCancel={() => setEditing(undefined)} />;
  }
  const add = <Button type="button" label={`新建${noun}`} variant="primary" icon={<Plus size="1rem" />} onClick={() => setEditing(null)} />;
  return (
    <Panel title={title} subtitle={subtitle} onClose={props.onClose}>
      <section className="panel-body form-stack">
        <Problem message={props.error} retry={props.retry} />
        {props.items.length > 0 ? <>
          <header className="actions split"><p className="muted">{props.items.length} 个{noun}</p>{add}</header>
          <ul className="records">
            {props.items.map(item => (
              <li key={item.id} className="record">
                <section className="record-main">
                  <strong>{item.name}</strong>
                  {'aliases' in item && item.aliases.length > 0 && <ul className="tokens">
                    {item.aliases.map((alias, index) => <li key={index}>{alias.locale} · {alias.value}</li>)}
                  </ul>}
                  {'url' in item && <>
                    <code>{item.id}</code>
                    {httpLink(item.url) && <a href={item.url} target="_blank" rel="noreferrer">{item.url} <ExternalLink size=".8rem" aria-hidden="true" /></a>}
                  </>}
                </section>
                <Button type="button" label="编辑" aria-label={`编辑${noun} ${item.name}`} variant="secondary" size="sm" icon={<Pencil size=".85rem" />} onClick={() => setEditing(item)} />
              </li>
            ))}
          </ul>
        </> : props.loading ? <p role="status">正在读取{noun}…</p> : (
          <Empty icon={props.kind === 'tags' ? <TagIcon /> : <Users />} title={`还没有${noun}`}
            description={props.kind === 'tags' ? '添加标签和语言别名，让同一条资料能用不同关键词找到。' : '添加作者后，可在不同合集的条目中重复使用。'} action={add} />
        )}
      </section>
    </Panel>
  );
}

function DirectoryForm({ kind, collectionId, existing, onEnd, onCancel }: {
  kind: 'tags' | 'authors'; collectionId?: number; existing: Tag | Author | null; onEnd: () => void; onCancel: () => void;
}) {
  const tag = existing && 'aliases' in existing ? existing : null;
  const author = existing && 'url' in existing ? existing : null;
  const noun = kind === 'tags' ? '标签' : '作者';
  const [name, setName] = useState(existing?.name ?? '');
  const [id, setId] = useState(author?.id ?? '');
  const [url, setUrl] = useState(author?.url ?? '');
  const [aliases, setAliases] = useState<(Alias & { key: number })[]>(() => (tag?.aliases ?? []).map((alias, key) => ({ ...alias, key })));
  const [nextAliasKey, setNextAliasKey] = useState(aliases.length);
  const [confirm, setConfirm] = useState(false);
  const job = useJob();
  const path = kind === 'tags' ? (tag ? `/api/tags/${tag.id}` : `${collection(collectionId!)}/tags`)
    : author ? authorPath(author.id) : '/api/authors';
  function aliasChange(key: number, field: keyof Alias, value: string) {
    setAliases(rows => rows.map(row => row.key === key ? { ...row, [field]: value } : row));
  }
  const authorFields: ReactNode = <>
    <Field label="作者 ID" description={author ? '作者 ID 固定，已引用此作者的条目会自动显示更新后的名称。' : '使用小写英文 snake_case，例如 hayao_miyazaki；保存后不可修改。'}>
      <input className="mono" autoFocus={!author} required readOnly={Boolean(author)} placeholder="hayao_miyazaki" value={id} onChange={event => setId(event.target.value)} />
    </Field>
    <Field label="个人链接（可选）"><input type="url" placeholder="https://" value={url} onChange={event => setUrl(event.target.value)} /></Field>
  </>;
  return (
    <Panel title={`${existing ? '编辑' : '新建'}${noun}`} onClose={onCancel} busy={job.busy}>
      <form className="panel-body form-stack" onSubmit={event => {
        event.preventDefault();
        if (!name.trim()) { job.setError(`请输入${noun}名称。`); return; }
        if (kind === 'authors' && !/^[a-z][a-z0-9]*(?:_[a-z0-9]+)*$/.test(id)) { job.setError('作者 ID 必须是小写英文 snake_case。'); return; }
        if (kind === 'authors' && url.trim() && !httpLink(url.trim())) { job.setError('个人链接必须以 http:// 或 https:// 开头。'); return; }
        const cleanAliases = aliases.map(({ locale, value }) => ({ locale: locale.trim(), value: value.trim() }));
        if (kind === 'tags' && cleanAliases.some(alias => !alias.locale || !alias.value)) { job.setError('请填写每个别名的语言和文字，或移除该行。'); return; }
        const data = kind === 'tags' ? { name: name.trim(), aliases: cleanAliases }
          : { ...(author ? {} : { id }), name: name.trim(), url: url.trim() };
        void job.run(async () => { await write(path, existing ? 'PUT' : 'POST', data); onEnd(); });
      }}>
        <fieldset className="form-stack" disabled={job.busy}>
          <Field label={kind === 'tags' ? '标签名称' : '显示名称'}>
            <input autoFocus={kind === 'tags' || Boolean(author)} required value={name} onChange={event => setName(event.target.value)} />
          </Field>
          {kind === 'authors' ? authorFields : (
            <section className="form-stack">
              <header className="actions split">
                <h3>多语言别名</h3>
                <Button type="button" label="添加别名" size="sm" variant="secondary" icon={<Plus size=".85rem" />} onClick={() => {
                  setAliases(rows => [...rows, { key: nextAliasKey, locale: '', value: '' }]);
                  setNextAliasKey(key => key + 1);
                }} />
              </header>
              {aliases.length === 0 && <p className="muted">例如 zh-CN · 图形学。每种拼写都可用于搜索。</p>}
              {aliases.map(({ key, locale, value }, index) => (
                <section key={key} className="alias-row">
                  <Field label={`语言 ${index + 1}`}><input required placeholder="zh-CN" value={locale} onChange={e => aliasChange(key, 'locale', e.target.value)} /></Field>
                  <Field label={`别名 ${index + 1}`}><input required placeholder="图形学" value={value} onChange={e => aliasChange(key, 'value', e.target.value)} /></Field>
                  <Button type="button" label="移除" aria-label={`移除别名 ${index + 1}`} variant="ghost" size="sm" onClick={() => setAliases(rows => rows.filter(row => row.key !== key))} />
                </section>
              ))}
            </section>
          )}
        </fieldset>
        <Problem message={job.error} />
        {confirm && <Confirmation question={kind === 'authors'
          ? `删除作者「${existing?.name}」？若仍有条目引用，将无法删除。` : `删除标签「${existing?.name}」及其与条目的关联？`}
          onCancel={() => setConfirm(false)} busy={job.busy} onConfirm={() => void job.run(async () => { await remove(path); onEnd(); })} />}
        <footer className="actions split">
          {existing && !confirm && <Button type="button" label={`删除${noun}`} variant="ghost" className="danger-text" isDisabled={job.busy} onClick={() => setConfirm(true)} />}
          <Button type="button" label="返回" variant="secondary" className="push-end" isDisabled={job.busy} onClick={onCancel} />
          <Button type="submit" label="保存" variant="primary" isLoading={job.busy} isDisabled={confirm} />
        </footer>
      </form>
    </Panel>
  );
}
