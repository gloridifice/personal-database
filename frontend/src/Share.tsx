import { Button } from '@astryxdesign/core';
import { Download, FileUp, PackageOpen } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { ApiError, read, reason, response, write } from './api';
import { Panel, Problem, useJob, useResource } from './ui';

const path = '/api/share';
const chunkSize = 8 * 1024 * 1024;
const maxBytes = 64 * 1024 ** 3;
const states = {
  queued_export: '等待打包', exporting: '正在打包', uploading: '上传未完成',
  queued_validation: '等待校验', validating: '正在校验', awaiting_confirmation: '待确认',
  queued_import: '等待导入', importing: '正在导入', completed: '已完成',
  duplicate: '已导入', failed: '任务失败', expired: '已过期',
} as const;
const countNames = { collections: '合集', lists: '列表', tags: '标签', authors: '作者', entries: '条目', attachments: '附件' } as const;
type NameChange = { from: string; to: string };
type Preview = {
  id: string; counts: Record<keyof typeof countNames, number>;
  renamed_collections: number; reused_authors: number; remapped_authors: number;
  collection_examples: NameChange[]; author_examples: NameChange[];
};
type Progress = { unit: 'bytes' | 'items'; done: number; total: number | null };
type Task = {
  id: string; kind: 'import' | 'export'; status: keyof typeof states; name: string;
  size: number | null; uploaded_bytes: number; sha256: string | null;
  created_at: number; expires_at: number | null; error: string | null;
  preview: Preview | null; progress: Progress | null;
};
type Transfer = { name: string; progress: Progress; id?: string };
const taskUrl = (id: string) => `${path}/tasks/${id}`;
const uploadUrl = (id: string) => `${path}/imports/${id}/upload`;
const date = new Intl.DateTimeFormat('zh-CN', { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' });

function fingerprint(file: File, signal: AbortSignal, progress: (done: number) => void) {
  const worker = new Worker(new URL('./shareFingerprint.worker.ts', import.meta.url), { type: 'module' });
  let abort = () => {};
  return new Promise<string>((resolve, reject) => {
    abort = () => reject(signal.reason);
    signal.addEventListener('abort', abort, { once: true });
    if (signal.aborted) { abort(); return; }
    worker.onmessage = ({ data }: MessageEvent<{ done: number } | { hash: string } | { error: string }>) => {
      if ('hash' in data) resolve(data.hash);
      else if ('error' in data) reject(new Error(data.error));
      else progress(data.done);
    };
    worker.onerror = () => reject(new Error('无法校验所选 ZIP。请重试。'));
    worker.postMessage(file);
  }).finally(() => { signal.removeEventListener('abort', abort); worker.terminate(); });
}

function byteCount(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  const power = Math.min(3, Math.floor(Math.log(bytes) / Math.log(1024)));
  return `${(bytes / 1024 ** power).toLocaleString('zh-CN', { maximumFractionDigits: 1 })} ${['B', 'KiB', 'MiB', 'GiB'][power]}`;
}

function ProgressMeter({ value, label }: { value: Progress; label: string }) {
  const format = (count: number) => value.unit === 'bytes' ? byteCount(count) : `${count} 项`;
  return <section className="share-progress">
    {value.total !== null && value.total > 0 && <progress aria-label={label} max={value.total} value={value.done} />}
    <small>{value.total === null ? `已处理 ${format(value.done)}` : `${format(value.done)} / ${format(value.total)}`}</small>
  </section>;
}

function ImportReview({ preview, busy, disabled, onConfirm }: { preview: Preview; busy: boolean; disabled: boolean; onConfirm: () => void }) {
  const changes = (label: string, count: number, examples: NameChange[]) => count > 0 && <section className="share-changes">
    <p>{label}：{count}</p>
    <ul>{examples.map(({ from, to }) => <li key={to}>{from} → {to}</li>)}</ul>
    {count > examples.length && <small>另有 {count - examples.length} 项同类变更。</small>}
  </section>;
  return <section className="share-review" aria-label="导入预览">
    <h5>导入预览</h5>
    <ul className="share-counts">
      {(Object.keys(countNames) as (keyof typeof countNames)[]).map(key => <li key={key}>
        <small>{countNames[key]}</small> <strong>{preview.counts[key]}</strong>
      </li>)}
    </ul>
    <p>将新建合集，不覆盖现有资料。复用相同资料的作者：{preview.reused_authors}。</p>
    {changes('合集改名', preview.renamed_collections, preview.collection_examples)}
    {changes('作者 ID 重新分配', preview.remapped_authors, preview.author_examples)}
    <footer className="actions">
      <Button type="button" variant="primary" label="确认导入" isLoading={busy} isDisabled={disabled} onClick={event => {
        event.currentTarget.closest('li')?.querySelector('h4')?.focus();
        onConfirm();
      }} />
    </footer>
  </section>;
}

export function Share({ open, onClose, onImported }: { open: boolean; onClose: () => void; onImported: () => void }) {
  const [following, setFollowing] = useState<{ id: string; preview: string }[]>([]);
  const list = useResource<Task[]>(open || following.length ? `${path}/tasks` : undefined);
  const seen = useRef(new Set<string>());
  const picker = useRef<HTMLInputElement>(null);
  const resumeTarget = useRef<Task>(undefined);
  const abortUpload = useRef<AbortController>(undefined);
  const [transfer, setTransfer] = useState<Transfer>();
  const [uploadError, setUploadError] = useState('');
  const [notice, setNotice] = useState('');
  const [confirming, setConfirming] = useState<string>();
  const actions = useJob();

  useEffect(() => {
    if (!list.value || list.loading || list.error) return;
    if (list.value.some(task => task.kind === 'import' && task.status === 'completed' && !seen.current.has(task.id))) {
      for (const task of list.value) if (task.kind === 'import' && task.status === 'completed') seen.current.add(task.id);
      onImported();
    }
    if (following.length) {
      const next = following.filter(item => list.value!.some(task => task.id === item.id && (
        task.status === 'queued_import' || task.status === 'importing'
        || (task.status === 'awaiting_confirmation' && task.preview?.id === item.preview && !task.error)
      )));
      if (next.length !== following.length) setFollowing(next);
    }
  }, [following, list.value, list.loading, list.error, onImported]);
  useEffect(() => {
    if ((!open && !following.length) || list.loading) return;
    const interval = list.value?.some(task => ['queued_export', 'exporting', 'queued_validation', 'validating', 'queued_import', 'importing'].includes(task.status)) ? 650 : 1_500;
    const timer = window.setTimeout(list.reload, interval);
    return () => window.clearTimeout(timer);
  }, [open, following.length, list.value, list.loading, list.error, list.reload]);
  useEffect(() => () => abortUpload.current?.abort(), []);

  function choose(task?: Task) {
    resumeTarget.current = task;
    picker.current?.click();
  }
  async function send(file: File, resume?: Task) {
    if (abortUpload.current) return;
    const controller = new AbortController();
    const signal = controller.signal;
    abortUpload.current = controller;
    let taskId = resume?.id;
    setUploadError(''); setNotice('');
    const update = (done: number, id?: string) => setTransfer({ name: file.name, progress: { unit: 'bytes', done, total: file.size }, id });
    try {
      if (file.size < 1 || file.size > maxBytes) throw new Error('请选择不超过 64 GiB 的非空 ZIP。');
      if (resume && resume.size !== file.size) throw new Error('文件大小不同。请选择此任务原来的 ZIP。');
      update(0);
      const hash = await fingerprint(file, signal, done => update(done));
      signal.throwIfAborted();
      if (resume && resume.sha256 !== hash) throw new Error('文件内容不同。请选择此任务原来的 ZIP。');
      const task = resume ? await read<Task>(taskUrl(resume.id), signal) : await (await response(`${path}/imports`, {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name: file.name, size: file.size, sha256: hash }), signal,
      })).json() as Task;
      taskId = task.id;
      if (task.status !== 'uploading') throw new Error('任务已不在上传阶段，请查看最新状态。');
      let offset = task.uploaded_bytes;
      list.reload();
      update(offset, taskId);
      while (offset < file.size) {
        const end = Math.min(file.size, offset + chunkSize);
        let saved: Task;
        try {
          saved = await (await response(uploadUrl(taskId), {
            method: 'PUT', headers: { 'Content-Range': `bytes ${offset}-${end - 1}/${file.size}` },
            body: file.slice(offset, end), signal,
          })).json();
        } catch (error) {
          if (!(error instanceof ApiError) || error.status !== 409) throw error;
          saved = await read<Task>(taskUrl(taskId), signal);
        }
        if (saved.uploaded_bytes <= offset || saved.uploaded_bytes > file.size) throw new Error(saved.error ?? '上传偏移未前进，请重新选择原 ZIP 续传。');
        offset = saved.uploaded_bytes;
        update(offset, taskId);
        signal.throwIfAborted();
      }
      setNotice('ZIP 已上传，后台正在校验。');
    } catch (error) {
      if (signal.aborted) setNotice(taskId ? '已暂停。可以重新选择同一个 ZIP 继续。' : '已取消选择文件。');
      else setUploadError(reason(error));
    } finally {
      abortUpload.current = undefined;
      setTransfer(undefined);
      list.reload();
    }
  }
  function confirm(id: string, preview: string) {
    void actions.run(async () => {
      setConfirming(id);
      try {
        await write<Task>(`${path}/imports/${id}/confirm`, 'POST', { preview_id: preview });
        setFollowing(previous => [...previous.filter(item => item.id !== id), { id, preview }]);
      } finally { setConfirming(undefined); list.reload(); }
    });
  }

  if (!open) return null;
  return <Panel title="整库分享" eyebrow="资料库" subtitle="把正常合集和附件打包发给别人，或把收到的分享 ZIP 导入本机。" drawer onClose={() => {
    abortUpload.current?.abort();
    onClose();
  }}>
    <section className="panel-body share-board">
      <header className="share-controls">
        <section className="actions" aria-label="分享操作">
          <Button type="button" label="导出整库" variant="primary" icon={<PackageOpen size="1rem" />} data-initial-focus=""
            isLoading={actions.busy && !confirming} isDisabled={!!confirming} onClick={() => void actions.run(async () => {
              await write<Task>(`${path}/exports`, 'POST', {});
              list.reload();
            })} />
          <Button type="button" label="导入 ZIP" variant="secondary" icon={<FileUp size="1rem" />} isDisabled={!!transfer} onClick={() => choose()} />
          <input ref={picker} type="file" accept=".zip,application/zip" aria-label="选择分享 ZIP" hidden onChange={event => {
            const file = event.currentTarget.files?.[0];
            event.currentTarget.value = '';
            if (file) void send(file, resumeTarget.current);
          }} />
        </section>
        <p>不含回收站。下载和待确认的包保留 24 小时；上传中断后可选择原 ZIP 续传。</p>
        {transfer && <section className="share-transfer">
          <p role="status">{transfer.id ? '上传 ZIP' : '正在校验所选文件'}：{transfer.name}</p>
          <ProgressMeter value={transfer.progress} label={transfer.id ? '上传进度' : '本地校验进度'} />
          <Button type="button" label="暂停上传" size="sm" variant="secondary" onClick={() => abortUpload.current?.abort()} />
        </section>}
        <Problem message={uploadError || actions.error} />
        {notice && <p role="status">{notice}</p>}
      </header>
      <section className="share-history" aria-labelledby="share-task-heading">
        <h3 id="share-task-heading">分享任务</h3>
        <Problem message={list.error} retry={list.reload} />
        {!list.value && list.loading && <p role="status" className="muted">正在读取任务…</p>}
        {list.value?.length === 0 && <p className="muted">暂无任务。导出整库，或选择一个分享 ZIP 开始。</p>}
        <ul className="share-rows">
          {list.value?.map(task => <li key={task.id} className="share-row">
            <header className="actions split">
              <h4 tabIndex={-1}>{task.kind === 'export' ? '整库导出' : task.name}</h4>
              <small className="share-state" data-state={task.status}>{task.id === transfer?.id && task.status === 'uploading' ? '正在上传' : states[task.status]}</small>
            </header>
            <p className="share-time">
              <time dateTime={new Date(task.created_at * 1000).toISOString()}>{date.format(task.created_at * 1000)}</time>
              {task.kind === 'export' && task.size !== null && ` · ${byteCount(task.size)}`}
              {task.expires_at && task.status !== 'expired' && ` · ${date.format(task.expires_at * 1000)} 到期`}
            </p>
            {task.progress && task.id !== transfer?.id && <ProgressMeter value={task.progress} label={`${states[task.status]}进度`} />}
            {task.status === 'duplicate' && <p>原包已成功导入，未创建新副本。</p>}
            {task.error && <p className="share-error" role="status">{task.error}</p>}
            {task.status === 'awaiting_confirmation' && task.preview && <ImportReview preview={task.preview}
              busy={confirming === task.id} disabled={actions.busy && confirming !== task.id} onConfirm={() => confirm(task.id, task.preview!.id)} />}
            {task.status === 'uploading' && task.id !== transfer?.id && <footer className="actions">
              <Button type="button" label="继续上传" variant="secondary" size="sm" isDisabled={!!transfer} onClick={() => choose(task)} />
            </footer>}
            {task.kind === 'export' && task.status === 'completed' && <footer className="actions">
              <Button href={`${path}/exports/${task.id}/download`} download={task.name} label="下载 ZIP" variant="secondary" size="sm" icon={<Download size="1rem" />} />
            </footer>}
          </li>)}
        </ul>
      </section>
    </section>
  </Panel>;
}
