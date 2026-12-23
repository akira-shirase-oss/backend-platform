import type {
	AdmittedResponse,
	AuditEvent,
	DesiredSpec,
	OperationCounts,
	OperationEvent,
	OperationListItem,
	OperationState,
	OperationSummary,
	ProjectListItem,
	ProjectStatus,
} from './domain.ts';

export class ApiError extends Error {
	readonly status: number;
	readonly code: string;
	readonly requestId: string | null;
	readonly retryAfter: string | null;

	constructor(
		status: number,
		code: string,
		message: string,
		requestId: string | null = null,
		retryAfter: string | null = null,
	) {
		super(message);
		this.name = 'ApiError';
		this.status = status;
		this.code = code;
		this.requestId = requestId;
		this.retryAfter = retryAfter;
	}

	get isUnavailable(): boolean {
		return this.status === 0 || this.status === 503 || this.code === 'control_plane_unavailable';
	}
}

export type FetchLike = typeof fetch;

interface EnvelopeShape {
	error?: {
		code?: string;
		message?: string;
		request_id?: string;
	};
}

async function request<T>(
	path: string,
	options: {
		method?: string;
		token?: string | null;
		body?: unknown;
		headers?: Record<string, string>;
		fetchFn?: FetchLike;
	} = {},
): Promise<T> {
	const fetchFn = options.fetchFn ?? fetch;
	const headers: Record<string, string> = {
		Accept: 'application/json',
		...(options.headers ?? {}),
	};
	if (options.token) {
		headers.Authorization = `Bearer ${options.token}`;
	}
	let body: string | undefined;
	if (options.body !== undefined) {
		headers['Content-Type'] = 'application/json';
		body = JSON.stringify(options.body);
	}

	let res: Response;
	try {
		res = await fetchFn(path, {
			method: options.method ?? 'GET',
			headers,
			body,
		});
	} catch (err) {
		throw new ApiError(
			0,
			'network_unreachable',
			err instanceof Error ? `Control plane unreachable: ${err.message}` : 'Control plane unreachable',
		);
	}

	const text = await res.text();
	let parsed: unknown = null;
	if (text) {
		try {
			parsed = JSON.parse(text);
		} catch {
			parsed = null;
		}
	}

	if (!res.ok) {
		const env = (parsed as EnvelopeShape | null)?.error;
		throw new ApiError(
			res.status,
			env?.code ?? `http_${res.status}`,
			env?.message ?? (text || res.statusText || 'Request failed'),
			env?.request_id ?? res.headers.get('x-request-id'),
			res.headers.get('retry-after'),
		);
	}

	return parsed as T;
}

export async function checkReady(fetchFn?: FetchLike): Promise<{ ready: boolean; error?: ApiError }> {
	try {
		await request<{ status: string }>('/readyz', { fetchFn });
		return { ready: true };
	} catch (err) {
		if (err instanceof ApiError) return { ready: false, error: err };
		return {
			ready: false,
			error: new ApiError(0, 'network_unreachable', 'Control plane unreachable'),
		};
	}
}

export function getOperationCounts(token: string, fetchFn?: FetchLike): Promise<OperationCounts> {
	return request<OperationCounts>('/v1/operation-counts', { token, fetchFn });
}

export async function listProjects(
	token: string,
	limit = 50,
	fetchFn?: FetchLike,
): Promise<ProjectListItem[]> {
	const res = await request<{ projects: ProjectListItem[] }>(`/v1/projects?limit=${limit}`, {
		token,
		fetchFn,
	});
	return res.projects;
}

export function getProjectStatus(
	token: string,
	project: string,
	fetchFn?: FetchLike,
): Promise<ProjectStatus> {
	return request<ProjectStatus>(`/v1/projects/${encodeURIComponent(project)}`, { token, fetchFn });
}

export function putDesired(
	token: string,
	project: string,
	spec: DesiredSpec,
	idempotencyKey?: string | null,
	fetchFn?: FetchLike,
): Promise<AdmittedResponse> {
	const headers: Record<string, string> = {};
	if (idempotencyKey && idempotencyKey.trim()) {
		headers['Idempotency-Key'] = idempotencyKey.trim();
	}
	return request<AdmittedResponse>(`/v1/projects/${encodeURIComponent(project)}/desired`, {
		method: 'PUT',
		token,
		body: spec,
		headers,
		fetchFn,
	});
}

export async function listOperations(
	token: string,
	filters: { project?: string; state?: OperationState | ''; limit?: number } = {},
	fetchFn?: FetchLike,
): Promise<OperationListItem[]> {
	const params = new URLSearchParams();
	if (filters.project) params.set('project', filters.project);
	if (filters.state) params.set('state', filters.state);
	params.set('limit', String(filters.limit ?? 50));
	const res = await request<{ operations: OperationListItem[] }>(
		`/v1/operations?${params.toString()}`,
		{ token, fetchFn },
	);
	return res.operations;
}

export function getOperation(
	token: string,
	id: string,
	fetchFn?: FetchLike,
): Promise<OperationSummary> {
	return request<OperationSummary>(`/v1/operations/${encodeURIComponent(id)}`, { token, fetchFn });
}

export async function getOperationEvents(
	token: string,
	id: string,
	limit = 200,
	fetchFn?: FetchLike,
): Promise<OperationEvent[]> {
	const res = await request<{ events: OperationEvent[] }>(
		`/v1/operations/${encodeURIComponent(id)}/events?limit=${limit}`,
		{ token, fetchFn },
	);
	return res.events;
}

export function retryOperation(
	token: string,
	id: string,
	fetchFn?: FetchLike,
): Promise<{ operation_id: string }> {
	return request<{ operation_id: string }>(`/v1/operations/${encodeURIComponent(id)}/retry`, {
		method: 'POST',
		token,
		fetchFn,
	});
}

export async function listAudit(
	token: string,
	filters: { project?: string; limit?: number } = {},
	fetchFn?: FetchLike,
): Promise<AuditEvent[]> {
	const params = new URLSearchParams();
	if (filters.project) params.set('project', filters.project);
	params.set('limit', String(filters.limit ?? 50));
	const res = await request<{ events: AuditEvent[] }>(`/v1/audit?${params.toString()}`, {
		token,
		fetchFn,
	});
	return res.events;
}
