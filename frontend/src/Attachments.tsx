import { Button } from '@astryxdesign/core';
import { Download, File, Image as ImageIcon, Paperclip, X } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import { attachmentPath, reason, response, type Attachment, type PreviewKind } from './api';
import { Confirmation, Problem } from './ui';

const kinds: Record<PreviewKind, string> = { image: '图片', audio: '音频', video: '视频', pdf: 'PDF', text: '文本' };
const sizeLabels = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
export function fileSize(bytes: number) {
  const unit = Math.min(sizeLabels.length - 1, bytes > 0 ? Math.max(0, Math.floor(Math.log2(bytes) / 10)) : 0);
  return `${(bytes / 1024 ** unit).toLocaleString('zh-CN', { maximumFractionDigits: 1 })} ${sizeLabels[unit]}`;
}
function supportsPreview(kind: PreviewKind | null): kind is PreviewKind {
  return kind !== null && (kind !== 'pdf' || navigator.pdfViewerEnabled === true);
}

function Preview({ file }: { file: Attachment }) {
  const [error, setError] = useState('');
  const [retries, setRetries] = useState(0);
  const [content, setContent] = useState<{ text: string } | { pdf: string }>();
  const src = `${attachmentPath(file.id)}/preview`;
  const kind = file.preview_kind;
  useEffect(() => {
    if (kind !== 'text' && kind !== 'pdf') return;
    const controller = new AbortController();
    let objectUrl: string | undefined;
    void (async () => {
      try {
        const payload = await response(src, { signal: controller.signal });
        if (kind === 'text') {
          const text = await payload.text();
          if (!controller.signal.aborted) setContent({ text });
        } else {
          const blob = await payload.blob();
          if (!controller.signal.aborted) {
            objectUrl = URL.createObjectURL(blob.slice(0, blob.size, 'application/pdf'));
            setContent({ pdf: objectUrl });
          }
        }
      } catch (error) {
        if (!controller.signal.aborted) setError(reason(error));
      }
    })();
    return () => { controller.abort(); if (objectUrl) URL.revokeObjectURL(objectUrl); };
  }, [src, kind, retries]);

  if (error) return <Problem message={error} retry={() => { setError(''); setContent(undefined); setRetries(n => n + 1); }} />;
  const onError = () => setError('浏览器无法预览此文件，请下载原件查看。');
  if (kind === 'image') return <img src={src} alt={file.name} onError={onError} />;
  if (kind === 'audio' || kind === 'video') return <MediaPlayer kind={kind} src={src} name={file.name} onError={onError} />;
  if (content && 'text' in content) return <pre className="text-preview" tabIndex={0}>{content.text}</pre>;
  if (content && 'pdf' in content) return <iframe className="pdf-preview" src={content.pdf} title={file.name} />;
  return <p role="status">正在加载预览…</p>;
}

function MediaPlayer({ kind, src, name, onError }: { kind: 'audio' | 'video'; src: string; name: string; onError: () => void }) {
  const audio = useRef<HTMLAudioElement>(null);
  const video = useRef<HTMLVideoElement>(null);
  useEffect(() => {
    const media = audio.current ?? video.current;
    return () => {
      media?.pause();
      media?.removeAttribute('src');
      media?.load();
    };
  }, []);
  return kind === 'audio'
    ? <audio ref={audio} src={src} aria-label={name} preload="metadata" controls onError={onError} />
    : <video ref={video} src={src} aria-label={name} preload="metadata" controls playsInline onError={onError} />;
}

export function AttachmentList({ attachments, coverId, edit }: {
  attachments: Attachment[];
  coverId: number | null;
  edit?: { busy: boolean; setCover: (id: number | null) => void; remove: (id: number) => Promise<void> };
}) {
  const [active, setActive] = useState<number | null>(null);
  const [confirm, setConfirm] = useState<number | null>(null);
  const activeTrigger = useRef<HTMLButtonElement | null>(null);
  const panelId = useId();
  const close = () => { setActive(null); activeTrigger.current?.focus(); };
  return (
    <section className="detail-section">
      <header className="actions split"><h3>附件</h3>
        {edit && coverId !== null && <Button type="button" label="清除封面" variant="secondary" size="sm" isDisabled={edit.busy} onClick={() => edit.setCover(null)} />}
      </header>
      {attachments.length === 0 ? <p className="muted">还没有附件。</p> : <ul className="records">
        {attachments.map(file => {
          const preview = supportsPreview(file.preview_kind);
          const isOpen = preview && active === file.id;
          return (
            <li key={file.id} className="attachment">
              <section className="record attachment-record">
                <i className="file-icon" aria-hidden="true">{file.preview_kind === 'image' ? <ImageIcon size="1.125rem" /> : <File size="1.125rem" />}</i>
                <section className="record-main">
                  <strong>{file.name}</strong>
                  <p className="muted">{fileSize(file.size)} · {preview ? kinds[file.preview_kind!] : '仅下载'}{coverId === file.id ? ' · 封面' : ''}</p>
                </section>
                <section className="actions attachment-actions">
                  {preview && <Button type="button" label={isOpen ? '收起' : '预览'} aria-label={isOpen ? `收起 ${file.name}` : `预览 ${file.name}`}
                    aria-expanded={isOpen} aria-controls={isOpen ? panelId : undefined} size="sm" variant="secondary" onClick={event => {
                      if (isOpen) close();
                      else { activeTrigger.current = event.currentTarget; setActive(file.id); }
                    }} />}
                  <a className="download" href={`${attachmentPath(file.id)}/download`} download={file.name} aria-label={`下载 ${file.name}`}>
                    <Download size=".875rem" aria-hidden="true" /> 下载
                  </a>
                  {edit && file.preview_kind === 'image' && coverId !== file.id &&
                    <Button type="button" label="设为封面" aria-label={`设为封面 ${file.name}`} size="sm" variant="ghost" isDisabled={edit.busy} onClick={() => edit.setCover(file.id)} />}
                  {edit && confirm !== file.id && <Button type="button" label="删除" aria-label={`删除附件 ${file.name}`} size="sm" variant="ghost" className="danger-text" isDisabled={edit.busy} onClick={() => setConfirm(file.id)} />}
                </section>
              </section>
              {edit && confirm === file.id && <Confirmation question={`永久删除附件「${file.name}」？`} busy={edit.busy} onCancel={() => setConfirm(null)}
                onConfirm={() => { if (isOpen) close(); void edit.remove(file.id); }} />}
              {isOpen && <section id={panelId} className="preview" aria-label={`附件预览 ${file.name}`}>
                <header className="actions split">
                  <strong>{file.name}</strong>
                  <Button type="button" label="关闭预览" aria-label="关闭预览" size="sm" variant="ghost" isIconOnly icon={<X size="1rem" />} onClick={close} />
                </header>
                <Preview key={file.id} file={file} />
              </section>}
            </li>
          );
        })}
      </ul>}
    </section>
  );
}

export function FilePicker({ disabled, onPick }: { disabled: boolean; onPick: (files: File[]) => void }) {
  const input = useRef<HTMLInputElement>(null);
  return (
    <section className="file-picker">
      <i className="file-icon" aria-hidden="true"><Paperclip size="1.25rem" /></i>
      <hgroup><strong>添加附件</strong><p className="muted">可选择多个文件，不限格式。</p></hgroup>
      <input ref={input} type="file" multiple hidden aria-label="选择附件文件" disabled={disabled} onChange={event => {
        const files = Array.from(event.target.files ?? []);
        event.target.value = '';
        if (files.length) onPick(files);
      }} />
      <Button type="button" label="选择文件" variant="secondary" isDisabled={disabled} onClick={() => input.current?.click()} />
    </section>
  );
}
