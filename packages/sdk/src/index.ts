/**
 * Zero-dependency TypeScript client SDK for Backend Platform.
 *
 * Works in browsers and Node 20+ (`fetch` + `ReadableStream` SSE).
 */

export interface ClientOptions {
	fetch?: typeof globalThis.fetch;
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

export interface AuthSession {
	user: EndUser;
	access_token: string;
	refresh_token: string;
	token_type: 'Bearer';
	expires_in: number;
}

export interface RecordRow<T = Record<string, unknown>> {
	id: string;
	project: string;
	collection: string;
	owner_id: string | null;
	data: T;
	created_at: string;
	updated_at: string;
}

export interface SelectOptions {
	filter?: string;
	search?: string;
	sort?: 'asc' | 'desc';
	limit?: number;
	offset?: number;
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

export interface RealtimeEvent {
	id: string;
	project: string;
	topic: string;
	action: string;
	resource_id: string;
	payload: unknown;
	at: string;
}

export class PlatformSdkError extends Error {
	readonly status: number;
	readonly code: string;
	readonly requestId?: string;

	constructor(status: number, code: string, message: string, requestId?: string) {
		super(message);
		this.name = 'PlatformSdkError';
		this.status = status;
		this.code = code;
		this.requestId = requestId;
	}
}

export class PlatformClient {
	private readonly baseUrl: string;
	private readonly project: string;
	private readonly apiKey: string;
	private readonly fetchImpl: typeof globalThis.fetch;
	private accessToken: string | null = null;
	private refreshToken: string | null = null;

	constructor(baseUrl: string, project: string, apiKey: string, options: ClientOptions = {}) {
		this.baseUrl = baseUrl.replace(/\/+$/, '');
		this.project = project;
		this.apiKey = apiKey;
		this.fetchImpl = options.fetch ?? globalThis.fetch.bind(globalThis);
	}

	/** Manually set or clear the active end-user JWT access token. */
	setAccessToken(token: string | null): void {
		this.accessToken = token;
	}

	getAccessToken(): string | null {
		return this.accessToken;
	}

	private apiUrl(path: string): string {
		return `${this.baseUrl}/api/v1/${encodeURIComponent(this.project)}${path}`;
	}

	private headers(extra?: Record<string, string>): Record<string, string> {
		const out: Record<string, string> = {
			'X-API-Key': this.apiKey,
			...extra,
		};
		if (this.accessToken) {
			out.Authorization = `Bearer ${this.accessToken}`;
		}
		return out;
	}

	private async requestJson<T>(
		path: string,
		init: RequestInit = {},
	): Promise<T> {
		const extra: Record<string, string> = {};
		if (init.body !== undefined) {
			extra['Content-Type'] = 'application/json';
		}
		const resp = await this.fetchImpl(this.apiUrl(path), {
			...init,
			headers: { ...this.headers(extra), ...(init.headers as Record<string, string> | undefined) },
		});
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
			throw new PlatformSdkError(
				resp.status,
				env?.code ?? 'request_failed',
				env?.message ?? resp.statusText,
				env?.request_id,
			);
		}
		return parsed as T;
	}

	/** End-user authentication API. */
	readonly auth = {
		signUp: async (input: { email: string; password: string; name?: string }): Promise<AuthSession> => {
			const session = await this.requestJson<AuthSession>('/auth/signup', {
				method: 'POST',
				body: JSON.stringify(input),
			});
			this.accessToken = session.access_token;
			this.refreshToken = session.refresh_token;
			return session;
		},

		signIn: async (input: { email: string; password: string }): Promise<AuthSession> => {
			const session = await this.requestJson<AuthSession>('/auth/login', {
				method: 'POST',
				body: JSON.stringify(input),
			});
			this.accessToken = session.access_token;
			this.refreshToken = session.refresh_token;
			return session;
		},

		getUser: async (): Promise<EndUser> => {
			const res = await this.requestJson<{ user: EndUser }>('/auth/me');
			return res.user;
		},

		refresh: async (refreshToken?: string): Promise<AuthSession> => {
			const rt = refreshToken ?? this.refreshToken;
			if (!rt) {
				throw new PlatformSdkError(401, 'unauthorized', 'No refresh token available');
			}
			const session = await this.requestJson<AuthSession>('/auth/refresh', {
				method: 'POST',
				body: JSON.stringify({ refresh_token: rt }),
			});
			this.accessToken = session.access_token;
			this.refreshToken = session.refresh_token;
			return session;
		},

		signOut: async (): Promise<void> => {
			if (this.refreshToken) {
				await this.requestJson<void>('/auth/logout', {
					method: 'POST',
					body: JSON.stringify({ refresh_token: this.refreshToken }),
				});
			}
			this.accessToken = null;
			this.refreshToken = null;
		},
	};

	/** Table / Collection CRUD API with Row-Level Security. */
	from<T = Record<string, unknown>>(table: string) {
		const encodedTable = encodeURIComponent(table);
		return {
			select: async (options: SelectOptions = {}): Promise<RecordRow<T>[]> => {
				const params = new URLSearchParams();
				if (options.filter) params.set('filter', options.filter);
				if (options.search) params.set('search', options.search);
				if (options.sort) params.set('sort', options.sort);
				if (options.limit !== undefined) params.set('limit', String(options.limit));
				if (options.offset !== undefined) params.set('offset', String(options.offset));
				const qs = params.toString() ? `?${params.toString()}` : '';
				const res = await this.requestJson<{ rows: RecordRow<T>[] }>(
					`/tables/${encodedTable}/rows${qs}`,
				);
				return res.rows;
			},

			get: async (id: string): Promise<RecordRow<T>> => {
				return this.requestJson<RecordRow<T>>(
					`/tables/${encodedTable}/rows/${encodeURIComponent(id)}`,
				);
			},

			insert: async (data: Partial<T>): Promise<RecordRow<T>> => {
				return this.requestJson<RecordRow<T>>(`/tables/${encodedTable}/rows`, {
					method: 'POST',
					body: JSON.stringify(data),
				});
			},

			update: async (id: string, data: Partial<T>): Promise<RecordRow<T>> => {
				return this.requestJson<RecordRow<T>>(
					`/tables/${encodedTable}/rows/${encodeURIComponent(id)}`,
					{
						method: 'PATCH',
						body: JSON.stringify(data),
					},
				);
			},

			delete: async (id: string): Promise<void> => {
				await this.requestJson<void>(
					`/tables/${encodedTable}/rows/${encodeURIComponent(id)}`,
					{ method: 'DELETE' },
				);
			},
		};
	}

	/** Object storage buckets & files API. */
	readonly storage = {
		from: (bucket: string) => {
			const encodedBucket = encodeURIComponent(bucket);
			return {
				list: async (): Promise<FileObject[]> => {
					const res = await this.requestJson<{ files: FileObject[] }>(
						`/storage/buckets/${encodedBucket}/objects`,
					);
					return res.files;
				},

				upload: async (
					path: string,
					body: Blob | Uint8Array | ArrayBuffer | string,
					contentType = 'application/octet-stream',
				): Promise<FileObject> => {
					const cleanPath = path.replace(/^\/+/, '');
					const resp = await this.fetchImpl(
						this.apiUrl(`/storage/buckets/${encodedBucket}/objects/${cleanPath}`),
						{
							method: 'PUT',
							headers: this.headers({ 'Content-Type': contentType }),
							body: body as BodyInit,
						},
					);
					const json = (await resp.json()) as FileObject & {
						error?: { code?: string; message?: string; request_id?: string };
					};
					if (!resp.ok) {
						throw new PlatformSdkError(
							resp.status,
							json.error?.code ?? 'upload_failed',
							json.error?.message ?? resp.statusText,
							json.error?.request_id,
						);
					}
					return json;
				},

				download: async (path: string): Promise<ArrayBuffer> => {
					const cleanPath = path.replace(/^\/+/, '');
					const resp = await this.fetchImpl(
						this.apiUrl(`/storage/buckets/${encodedBucket}/objects/${cleanPath}`),
						{ headers: this.headers() },
					);
					if (!resp.ok) {
						throw new PlatformSdkError(resp.status, 'download_failed', resp.statusText);
					}
					return resp.arrayBuffer();
				},

				createSignedUrl: async (
					path: string,
					expiresInSeconds = 3600,
				): Promise<{ url: string; expires_at: number }> => {
					const res = await this.requestJson<{ url: string; expires_at: number }>(
						`/storage/buckets/${encodedBucket}/sign`,
						{
							method: 'POST',
							body: JSON.stringify({
								object_path: path.replace(/^\/+/, ''),
								expires_in: expiresInSeconds,
							}),
						},
					);
					return {
						url: `${this.baseUrl}${res.url}`,
						expires_at: res.expires_at,
					};
				},

				remove: async (path: string): Promise<void> => {
					const cleanPath = path.replace(/^\/+/, '');
					await this.requestJson<void>(
						`/storage/buckets/${encodedBucket}/objects/${cleanPath}`,
						{ method: 'DELETE' },
					);
				},
			};
		},
	};

	/** Realtime Server-Sent Events subscription helper. Returns an unsubscribe function. */
	readonly realtime = {
		subscribe: (
			topic: string,
			onEvent: (event: RealtimeEvent) => void,
			onError?: (err: unknown) => void,
		): (() => void) => {
			const controller = new AbortController();
			const url = `${this.apiUrl('/realtime')}?topic=${encodeURIComponent(topic)}`;
			void (async () => {
				try {
					const resp = await this.fetchImpl(url, {
						headers: this.headers({ Accept: 'text/event-stream' }),
						signal: controller.signal,
					});
					if (!resp.ok || !resp.body) {
						throw new PlatformSdkError(resp.status, 'realtime_error', resp.statusText);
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
							if (eventName && eventName !== 'connected' && dataLine) {
								try {
									onEvent(JSON.parse(dataLine) as RealtimeEvent);
								} catch {
									// ignore malformed frame
								}
							}
						}
					}
				} catch (err) {
					if (!controller.signal.aborted && onError) {
						onError(err);
					}
				}
			})();
			return () => controller.abort();
		},
	};
}

/** Creates a typed Backend Platform client for one project. */
export function createClient(
	baseUrl: string,
	project: string,
	apiKey: string,
	options?: ClientOptions,
): PlatformClient {
	return new PlatformClient(baseUrl, project, apiKey, options);
}
