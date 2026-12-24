import {
  AGENT_PROBLEMS,
  DIRECTIONS_PROBLEMS,
  ITINERARY_PROBLEMS,
  PROBLEM_TYPE_BASE,
  SAVE_PLAN_PROBLEMS,
  WEATHER_PROBLEMS,
} from '@atp/shared';

/** Web chỉ nói chuyện với api của mình; mọi key dịch vụ ngoài nằm ở backend. */
// `||`, not `??`: an empty value copied from .env.example means "not set".
export const API_URL = process.env.NEXT_PUBLIC_API_URL || 'http://localhost:4000';

export async function apiGet<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${API_URL}${path}`, init);
  if (!res.ok) throw new Error(`${path} → ${res.status}`);
  return (await res.json()) as T;
}

/** Slugs of the contracts this client knows; a 5xx with another slug is treated as `internal`. */
const KNOWN_SLUGS = new Set<string>([
  ...Object.keys(AGENT_PROBLEMS),
  ...Object.keys(DIRECTIONS_PROBLEMS),
  ...Object.keys(ITINERARY_PROBLEMS),
  ...Object.keys(SAVE_PLAN_PROBLEMS),
  ...Object.keys(WEATHER_PROBLEMS),
]);

/**
 * Lỗi api trả về (RFC 9457): `slug` là phần cuối của `type`, `pointers` là các trường sai,
 * `detail` là câu api viết cho lần lỗi này (chỉ hiện cho lỗi 4xx mà client không biết `type`).
 * `extra`: các thành viên thêm mà contract đặt tên (`current` của `409 itinerary-conflict`, ...),
 * chưa parse: người đọc parse bằng schema của nó.
 */
export class ApiProblem extends Error {
  constructor(
    readonly status: number,
    readonly slug: string,
    readonly pointers: string[] = [],
    readonly detail: string = '',
    readonly extra: Record<string, unknown> = {},
  ) {
    super(`api ${status} ${slug}`);
  }
}

/** Thành viên chuẩn của một problem; mọi thành viên khác vào `ApiProblem.extra`. */
const STANDARD_MEMBERS = new Set(['type', 'title', 'status', 'detail', 'instance', 'errors']);

function readProblem(status: number, body: unknown): ApiProblem {
  const obj: Record<string, unknown> = typeof body === 'object' && body !== null ? { ...body } : {};
  const type = typeof obj.type === 'string' ? obj.type : '';
  let slug = type.startsWith(PROBLEM_TYPE_BASE) ? type.slice(PROBLEM_TYPE_BASE.length) : 'unknown';
  // Contract section 2: a type the client does not know is handled by its status.
  if (status >= 500 && !KNOWN_SLUGS.has(slug)) slug = 'internal';
  const detail = typeof obj.detail === 'string' ? obj.detail : '';
  const pointers = Array.isArray(obj.errors)
    ? obj.errors.flatMap((e: unknown) =>
        typeof e === 'object' && e !== null && 'pointer' in e && typeof e.pointer === 'string'
          ? [e.pointer]
          : [],
      )
    : [];
  const extra = Object.fromEntries(
    Object.entries(obj).filter(([key]) => !STANDARD_MEMBERS.has(key)),
  );
  return new ApiProblem(status, slug, pointers, detail, extra);
}

type Schema<T> = { parse: (value: unknown) => T };

type CallOptions = {
  /** Access token of the Supabase session; omitted for a guest. */
  token?: string | null;
  /** Sent as JSON. */
  body?: unknown;
  signal?: AbortSignal;
  /** `Idempotency-Key` header: created once per user action and reused for its retries. */
  idempotencyKey?: string;
  /** Server only: keep the answer this many seconds (Next's data cache) instead of `no-store`. */
  revalidate?: number;
};

/**
 * Every call to the api goes through here: the response is parsed with its schema from
 * `@atp/shared`, and a non-2xx answer becomes an `ApiProblem`.
 */
export async function apiCall<T>(
  method: string,
  path: string,
  schema: Schema<T>,
  options?: CallOptions,
): Promise<T>;
export async function apiCall(
  method: string,
  path: string,
  schema: null,
  options?: CallOptions,
): Promise<void>;
export async function apiCall<T>(
  method: string,
  path: string,
  schema: Schema<T> | null,
  { token, body, signal, idempotencyKey, revalidate }: CallOptions = {},
): Promise<T | void> {
  const headers: Record<string, string> = {};
  if (token) headers.authorization = `Bearer ${token}`;
  if (body !== undefined) headers['content-type'] = 'application/json';
  if (idempotencyKey) headers['idempotency-key'] = idempotencyKey;

  const res = await fetch(`${API_URL}${path}`, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
    ...(revalidate === undefined ? { cache: 'no-store' as const } : { next: { revalidate } }),
    signal,
  });
  if (!res.ok) {
    throw readProblem(res.status, await res.json().catch(() => null));
  }
  if (!schema) return;
  return schema.parse(await res.json());
}
