import { ApiError } from './api.ts';

export type ApiKeyRole = 'anon' | 'service_role';
export type ColumnType = 'text' | 'number' | 'boolean' | 'json' | 'timestamp';
export type RuleLevel = 'public' | 'authenticated' | 'owner' | 'service_role';

export interface ProjectSettingsView {
	project: string;
	allow_signup: boolean;
	site_url: string;
	updated_at: string;
}

export interface ProjectOverview {
	project: string;
	tables_count: number;
	records_count: number;
	users_count: number;
	buckets_count: number;
	files_count: number;
	storage_bytes: number;
	webhooks_count: number;
	requests_24h: number;
	active_keys_count: number;
	settings: ProjectSettingsView;
}

export interface ApiKeyView {
	id: string;
	project: string;
	name: string;
	role: ApiKeyRole;
	key_prefix: string;
	created_at: string;
	revoked_at: string | null;
	last_used_at: string | null;
}

export interface CreatedApiKey {
	key: ApiKeyView;
	secret_key: string;
}

export interface ColumnDef {
	name: string;
	type: ColumnType;
	required: boolean;
	unique: boolean;
	default?: unknown;
}

export interface CollectionRules {
	list: RuleLevel;
	view: RuleLevel;
	create: RuleLevel;
	update: RuleLevel;
	delete: RuleLevel;
}

export interface Collection {
	id: string;
	project: string;
	name: string;
	columns: ColumnDef[];
	rules: CollectionRules;
	row_count: number;
	created_at: string;
	updated_at: string;
}

export interface RecordRow {
	id: string;
	project: string;
	collection: string;
	owner_id: string | null;
	data: Record<string, unknown>;
	created_at: string;
	updated_at: string;
}

export interface SqlResult {
	columns: string[];
	rows: Array<Record<string, unknown>>;
	row_count: number;
	duration_ms: number;
}

export interface EndUser {
	id: string;
	project: string;
	email: string;
	name: string;
	role: string;
	metadata: Record<string, unknown>;
	disabled: boolean;
	email_verified: boolean;
	created_at: string;
	last_sign_in_at: string | null;
}

export interface Bucket {
	id: string;
	project: string;
	name: string;
	public: boolean;
	max_file_bytes: number;
	allowed_mime_types: string[];
	file_count: number;
	total_bytes: number;
	created_at: string;
}

export interface FileObject {
	id: string;
	project: string;
	bucket: string;
	object_path: string;
	content_type: string;
	size_bytes: number;
	sha256: string;
	owner_id: string | null;
	created_at: string;
}

export interface Webhook {
	id: string;
	project: string;
	name: string;
	url: string;
	events: string[];
	secret_preview: string;
	enabled: boolean;
	created_at: string;
}

export interface WebhookDelivery {
	id: string;
	webhook_id: string;
	project: string;
	event_type: string;
	payload: unknown;
	status: 'pending' | 'delivered' | 'failed';
	attempts: number;
	response_status: number | null;
	last_error: string | null;
	created_at: string;
	delivered_at: string | null;
}

export interface RequestLog {
	id: number;
	project: string;
	method: string;
	path: string;
	status: number;
	latency_ms: number;
	auth_role: string;
	user_id: string | null;
	at: string;
}

export interface RealtimeEvent {
	id: string;
	project: string;
	topic: string;
	action: string;
	resource_id: string;
	payload: unknown;
	at: string;
}

async function baasFetch<T>(
	token: string,
	path: string,
	init: RequestInit = {},
): Promise<T> {
	const headers = new Headers(init.headers);
	headers.set('Authorization', `Bearer ${token}`);
	if (init.body !== undefined && !headers.has('Content-Type')) {
		headers.set('Content-Type', 'application/json');
	}
	const resp = await fetch(path, { ...init, headers });
	if (resp.status === 204) {
		return undefined as T;
	}
	const text = await resp.text();
	let parsed: unknown = null;
	if (text) {
		try {
			parsed = JSON.parse(text);
		} catch {
			parsed = null;
		}
	}
	if (!resp.ok) {
		const env = (parsed as { error?: { code?: string; message?: string; request_id?: string } } | null)
			?.error;
		throw new ApiError(
			resp.status,
			env?.code ?? 'request_failed',
			env?.message ?? resp.statusText,
			env?.request_id,
		);
	}
	return parsed as T;
}

export function formatBytes(bytes: number): string {
	if (bytes < 1024) return `${bytes} B`;
	if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
	return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

export function coerceColumnValue(type: ColumnType, raw: string): { value: unknown; error: string | null } {
	const trimmed = raw.trim();
	if (trimmed === '') return { value: undefined, error: null };
	if (type === 'text' || type === 'timestamp') {
		return { value: raw, error: null };
	}
	if (type === 'number') {
		const n = Number(trimmed);
		if (Number.isNaN(n)) return { value: undefined, error: `"${raw}" is not a valid number` };
		return { value: n, error: null };
	}
	if (type === 'boolean') {
		if (trimmed === 'true' || trimmed === '1') return { value: true, error: null };
		if (trimmed === 'false' || trimmed === '0') return { value: false, error: null };
		return { value: undefined, error: `"${raw}" must be true or false` };
	}
	try {
		return { value: JSON.parse(trimmed), error: null };
	} catch {
		return { value: undefined, error: `Invalid JSON: ${raw}` };
	}
}

export function buildSdkQuickstart(origin: string, project: string, tableName = 'todos'): string {
	return `import { createClient } from '@backend-platform/sdk';

const bp = createClient('${origin}', '${project}', 'YOUR_ANON_API_KEY');

// 1. Authenticate an end-user
await bp.auth.signUp({ email: 'dev@example.com', password: 'password123', name: 'Dev' });

// 2. Insert & query rows (with Row-Level Security)
await bp.from('${tableName}').insert({ title: 'Hello Backend Platform' });
const rows = await bp.from('${tableName}').select({ limit: 20 });

// 3. Subscribe to live Realtime SSE events
const stop = bp.realtime.subscribe('db.${tableName}', (event) => {
  console.log(event.action, event.payload);
});`;
}

// ---------- Overview, Settings & Keys ----------

export const getProjectOverview = (token: string, project: string) =>
	baasFetch<ProjectOverview>(token, `/v1/projects/${encodeURIComponent(project)}/overview`);

export const updateProjectSettings = (
	token: string,
	project: string,
	body: { allow_signup: boolean; site_url: string },
) =>
	baasFetch<ProjectSettingsView>(token, `/v1/projects/${encodeURIComponent(project)}/settings`, {
		method: 'PATCH',
		body: JSON.stringify(body),
	});

export const listApiKeys = async (token: string, project: string) =>
	(await baasFetch<{ keys: ApiKeyView[] }>(token, `/v1/projects/${encodeURIComponent(project)}/keys`)).keys;

export const createApiKey = (
	token: string,
	project: string,
	body: { name: string; role: ApiKeyRole },
) =>
	baasFetch<CreatedApiKey>(token, `/v1/projects/${encodeURIComponent(project)}/keys`, {
		method: 'POST',
		body: JSON.stringify(body),
	});

export const revokeApiKey = (token: string, project: string, keyId: string) =>
	baasFetch<void>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/keys/${encodeURIComponent(keyId)}`,
		{ method: 'DELETE' },
	);

// ---------- Tables, Rows & SQL ----------

export const listTables = async (token: string, project: string) =>
	(await baasFetch<{ tables: Collection[] }>(token, `/v1/projects/${encodeURIComponent(project)}/tables`)).tables;

export const createTable = (
	token: string,
	project: string,
	body: { name: string; columns: ColumnDef[]; rules: CollectionRules },
) =>
	baasFetch<Collection>(token, `/v1/projects/${encodeURIComponent(project)}/tables`, {
		method: 'POST',
		body: JSON.stringify(body),
	});

export const updateTable = (
	token: string,
	project: string,
	table: string,
	body: { columns: ColumnDef[]; rules: CollectionRules },
) =>
	baasFetch<Collection>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/tables/${encodeURIComponent(table)}`,
		{ method: 'PUT', body: JSON.stringify(body) },
	);

export const deleteTable = (token: string, project: string, table: string) =>
	baasFetch<void>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/tables/${encodeURIComponent(table)}`,
		{ method: 'DELETE' },
	);

export const listRows = async (
	token: string,
	project: string,
	table: string,
	search = '',
) => {
	const qs = search.trim() ? `?search=${encodeURIComponent(search.trim())}` : '';
	const res = await baasFetch<{ rows: RecordRow[] }>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/tables/${encodeURIComponent(table)}/rows${qs}`,
	);
	return res.rows;
};

export const insertRow = (
	token: string,
	project: string,
	table: string,
	data: Record<string, unknown>,
) =>
	baasFetch<RecordRow>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/tables/${encodeURIComponent(table)}/rows`,
		{ method: 'POST', body: JSON.stringify(data) },
	);

export const updateRow = (
	token: string,
	project: string,
	table: string,
	id: string,
	data: Record<string, unknown>,
) =>
	baasFetch<RecordRow>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/tables/${encodeURIComponent(table)}/rows/${encodeURIComponent(id)}`,
		{ method: 'PATCH', body: JSON.stringify(data) },
	);

export const deleteRow = (token: string, project: string, table: string, id: string) =>
	baasFetch<void>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/tables/${encodeURIComponent(table)}/rows/${encodeURIComponent(id)}`,
		{ method: 'DELETE' },
	);

export const runProjectSql = (token: string, project: string, sql: string) =>
	baasFetch<SqlResult>(token, `/v1/projects/${encodeURIComponent(project)}/sql`, {
		method: 'POST',
		body: JSON.stringify({ sql }),
	});

// ---------- End-User Auth Admin ----------

export const listUsers = async (token: string, project: string, search = '') => {
	const qs = search.trim() ? `?search=${encodeURIComponent(search.trim())}` : '';
	return (
		await baasFetch<{ users: EndUser[] }>(
			token,
			`/v1/projects/${encodeURIComponent(project)}/users${qs}`,
		)
	).users;
};

export const createUser = (
	token: string,
	project: string,
	body: { email: string; password: string; name: string; email_verified: boolean },
) =>
	baasFetch<EndUser>(token, `/v1/projects/${encodeURIComponent(project)}/users`, {
		method: 'POST',
		body: JSON.stringify(body),
	});

export const updateUser = (
	token: string,
	project: string,
	id: string,
	body: { disabled?: boolean; email_verified?: boolean; name?: string },
) =>
	baasFetch<EndUser>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/users/${encodeURIComponent(id)}`,
		{ method: 'PATCH', body: JSON.stringify(body) },
	);

export const revokeUserSessions = (token: string, project: string, id: string) =>
	baasFetch<{ revoked_sessions: number }>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/users/${encodeURIComponent(id)}/revoke-sessions`,
		{ method: 'POST' },
	);

export const deleteUser = (token: string, project: string, id: string) =>
	baasFetch<void>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/users/${encodeURIComponent(id)}`,
		{ method: 'DELETE' },
	);

// ---------- Object Storage ----------

export const listBuckets = async (token: string, project: string) =>
	(await baasFetch<{ buckets: Bucket[] }>(token, `/v1/projects/${encodeURIComponent(project)}/buckets`))
		.buckets;

export const createBucket = (
	token: string,
	project: string,
	body: { name: string; public: boolean; max_file_bytes?: number },
) =>
	baasFetch<Bucket>(token, `/v1/projects/${encodeURIComponent(project)}/buckets`, {
		method: 'POST',
		body: JSON.stringify(body),
	});

export const updateBucket = (
	token: string,
	project: string,
	bucket: string,
	body: { public?: boolean; max_file_bytes?: number },
) =>
	baasFetch<Bucket>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/buckets/${encodeURIComponent(bucket)}`,
		{ method: 'PATCH', body: JSON.stringify(body) },
	);

export const deleteBucket = (token: string, project: string, bucket: string) =>
	baasFetch<void>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/buckets/${encodeURIComponent(bucket)}`,
		{ method: 'DELETE' },
	);

export const listBucketFiles = async (token: string, project: string, bucket: string) =>
	(
		await baasFetch<{ bucket: Bucket; files: FileObject[] }>(
			token,
			`/v1/projects/${encodeURIComponent(project)}/buckets/${encodeURIComponent(bucket)}/files`,
		)
	).files;

export async function uploadBucketFile(
	token: string,
	project: string,
	bucket: string,
	objectPath: string,
	file: File | Blob,
	contentType: string,
): Promise<FileObject> {
	const cleanPath = objectPath.replace(/^\/+/, '');
	const resp = await fetch(
		`/v1/projects/${encodeURIComponent(project)}/buckets/${encodeURIComponent(bucket)}/files/${cleanPath}`,
		{
			method: 'PUT',
			headers: {
				Authorization: `Bearer ${token}`,
				'Content-Type': contentType || 'application/octet-stream',
			},
			body: file,
		},
	);
	const data = (await resp.json()) as FileObject & { error?: { code?: string; message?: string } };
	if (!resp.ok) {
		throw new ApiError(resp.status, data.error?.code ?? 'upload_failed', data.error?.message ?? resp.statusText);
	}
	return data;
}

export async function downloadBucketFileBlob(
	token: string,
	project: string,
	bucket: string,
	objectPath: string,
): Promise<Blob> {
	const cleanPath = objectPath.replace(/^\/+/, '');
	const resp = await fetch(
		`/v1/projects/${encodeURIComponent(project)}/buckets/${encodeURIComponent(bucket)}/files/${cleanPath}`,
		{ headers: { Authorization: `Bearer ${token}` } },
	);
	if (!resp.ok) {
		throw new ApiError(resp.status, 'download_failed', resp.statusText);
	}
	return resp.blob();
}

export const createSignedFileUrl = (
	token: string,
	project: string,
	bucket: string,
	objectPath: string,
	expiresIn = 3600,
) =>
	baasFetch<{ url: string; expires_at: number }>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/buckets/${encodeURIComponent(bucket)}/sign`,
		{ method: 'POST', body: JSON.stringify({ object_path: objectPath, expires_in: expiresIn }) },
	);

export const deleteBucketFile = (
	token: string,
	project: string,
	bucket: string,
	objectPath: string,
) => {
	const cleanPath = objectPath.replace(/^\/+/, '');
	return baasFetch<void>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/buckets/${encodeURIComponent(bucket)}/files/${cleanPath}`,
		{ method: 'DELETE' },
	);
};

// ---------- Webhooks, Realtime & Request Logs ----------

export const listWebhooks = async (token: string, project: string) =>
	(await baasFetch<{ webhooks: Webhook[] }>(token, `/v1/projects/${encodeURIComponent(project)}/webhooks`))
		.webhooks;

export const createWebhook = (
	token: string,
	project: string,
	body: { name: string; url: string; events: string[] },
) =>
	baasFetch<{ webhook: Webhook; signing_secret: string }>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/webhooks`,
		{ method: 'POST', body: JSON.stringify(body) },
	);

export const toggleWebhook = (token: string, project: string, id: string, enabled: boolean) =>
	baasFetch<Webhook>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/webhooks/${encodeURIComponent(id)}`,
		{ method: 'PATCH', body: JSON.stringify({ enabled }) },
	);

export const deleteWebhook = (token: string, project: string, id: string) =>
	baasFetch<void>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/webhooks/${encodeURIComponent(id)}`,
		{ method: 'DELETE' },
	);

export const triggerTestWebhook = (token: string, project: string) =>
	baasFetch<{ enqueued_event: RealtimeEvent }>(
		token,
		`/v1/projects/${encodeURIComponent(project)}/webhooks/test`,
		{ method: 'POST' },
	);

export const listWebhookDeliveries = async (token: string, project: string) =>
	(
		await baasFetch<{ deliveries: WebhookDelivery[] }>(
			token,
			`/v1/projects/${encodeURIComponent(project)}/webhooks/deliveries`,
		)
	).deliveries;

export const listRequestLogs = async (token: string, project: string, limit = 100) =>
	(
		await baasFetch<{ logs: RequestLog[] }>(
			token,
			`/v1/projects/${encodeURIComponent(project)}/logs?limit=${limit}`,
		)
	).logs;

/** Authenticated SSE stream over `fetch()` so the admin token stays in the Authorization header. */
export function subscribeAdminRealtime(
	token: string,
	project: string,
	topic: string,
	callbacks: {
		onConnected?: () => void;
		onEvent: (event: RealtimeEvent) => void;
		onError?: (msg: string) => void;
	},
): () => void {
	const controller = new AbortController();
	const url = `/v1/projects/${encodeURIComponent(project)}/realtime?topic=${encodeURIComponent(topic)}`;
	void (async () => {
		try {
			const resp = await fetch(url, {
				headers: {
					Authorization: `Bearer ${token}`,
					Accept: 'text/event-stream',
				},
				signal: controller.signal,
			});
			if (!resp.ok || !resp.body) {
				callbacks.onError?.(`Realtime stream failed (HTTP ${resp.status})`);
				return;
			}
			const reader = resp.body.getReader();
			const decoder = new TextDecoder();
			let buffer = '';
			while (true) {
				const { done, value } = await reader.read();
				if (done) break;
				buffer += decoder.decode(value, { stream: true });
				const frames = buffer.split('\n\n');
				buffer = frames.pop() ?? '';
				for (const frame of frames) {
					let eventName = '';
					let dataLine = '';
					for (const line of frame.split('\n')) {
						if (line.startsWith('event:')) eventName = line.slice(6).trim();
						if (line.startsWith('data:')) dataLine += line.slice(5).trim();
					}
					if (eventName === 'connected') {
						callbacks.onConnected?.();
					} else if (eventName && dataLine) {
						try {
							callbacks.onEvent(JSON.parse(dataLine) as RealtimeEvent);
						} catch {
							// ignore malformed event
						}
					}
				}
			}
		} catch (err) {
			if (!controller.signal.aborted) {
				callbacks.onError?.(err instanceof Error ? err.message : String(err));
			}
		}
	})();
	return () => controller.abort();
}
