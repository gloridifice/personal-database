export interface Named { id: number; name: string }
export interface Collection extends Named { lists: Named[] }
export interface Navigation { collections: Collection[] }
export interface Alias { locale: string; value: string }
export interface Tag extends Named { aliases: Alias[] }
export interface Author { id: string; name: string; url: string }
export type CardType = 'regular' | 'illustration';
export type PreviewKind = 'image' | 'audio' | 'video' | 'pdf' | 'text';
export interface Attachment {
  id: number;
  name: string;
  size: number;
  preview_kind: PreviewKind | null;
}
export interface Repo {
  owner: string;
  repo: string;
  stars: number | null;
  last_commit_at: string | null;
  status: 'pending' | 'ready' | 'stale' | 'unavailable';
}
export interface EntryInput {
  title: string;
  subtitle: string;
  description: string;
  card_type: CardType;
  links: string[];
  author_ids: string[];
  list_ids: number[];
  tag_ids: number[];
}
export interface Entry extends EntryInput {
  id: number;
  collection_id: number;
  attachments: Attachment[];
  cover_attachment_id: number | null;
  github: Repo[];
}

export type TrashKind = 'collection' | 'list' | 'entry';
export interface TrashItem extends Named {
  kind: TrashKind;
  collection_name: string | null;
  trashed_at: number;
  revision: string;
}
export interface PurgePreview {
  confirmation: string;
  preview: { object: TrashItem; effects: Record<string, { count: number }> };
}
export const trashPath = '/api/trash';
export const trashItemPath = ({ kind, id }: TrashItem) => `${trashPath}/${kind}/${id}`;

export const collection = (id: number) => `/api/collections/${id}`;
export const entryPath = (id: number) => `/api/entries/${id}`;
export const attachmentPath = (id: number) => `/api/attachments/${id}`;
export const authorPath = (id: string) => `/api/authors/${encodeURIComponent(id)}`;

export function reason(error: unknown) {
  return error instanceof Error ? error.message : '操作失败，请重试。';
}
export class ApiError extends Error {
  constructor(message: string, readonly status: number) { super(message); }
}
export async function response(path: string, init?: RequestInit): Promise<Response> {
  let result: Response;
  try {
    result = await fetch(path, init);
  } catch (error) {
    if (init?.signal?.aborted) throw error;
    throw new Error('无法连接资料库服务，请确认服务已启动。');
  }
  if (!result.ok) {
    const body: { error?: string } | null = await result.json().catch(() => null);
    throw new ApiError(body?.error || `请求失败（HTTP ${result.status}）。`, result.status);
  }
  return result;
}
export async function read<T>(path: string, signal?: AbortSignal): Promise<T> {
  return (await response(path, { signal })).json();
}
export async function write<T>(path: string, method: 'POST' | 'PUT', body: object): Promise<T> {
  return (await sendJson(path, method, body)).json();
}
export function sendJson(path: string, method: 'POST' | 'PUT', body: object) {
  return response(path, { method, headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
}
export async function remove(path: string) {
  await response(path, { method: 'DELETE' });
}
export async function upload(entryId: number, file: File): Promise<Attachment> {
  const params = new URLSearchParams({ name: file.name });
  return (await response(`${entryPath(entryId)}/attachments?${params}`, {
    method: 'POST', body: file,
  })).json();
}
export function entriesPath(id: number, listId: number | undefined, q: string) {
  const params = new URLSearchParams();
  if (q.trim()) params.set('q', q.trim());
  if (listId !== undefined) params.set('list_id', String(listId));
  const query = params.toString();
  return `${collection(id)}/entries${query ? `?${query}` : ''}`;
}
export function httpLink(value: string) {
  try {
    const parsed = new URL(value);
    return /^https?:\/\//i.test(value) && parsed.hostname && !parsed.username && !parsed.password &&
      (parsed.protocol === 'https:' || parsed.protocol === 'http:') ? parsed.href : null;
  } catch {
    return null;
  }
}
