import { describe, expect, it, vi } from 'vitest';
import { createClient, PlatformSdkError } from './index.ts';

function jsonResponse(body: unknown, status = 200): Response {
	return new Response(status === 204 ? null : JSON.stringify(body), {
		status,
		headers: status === 204 ? {} : { 'Content-Type': 'application/json' },
	});
}

describe('@backend-platform/sdk', () => {
	it('signs up, stores JWT automatically, and attaches it to table queries', async () => {
		const calls: Array<{ url: string; headers: Record<string, string>; method?: string }> = [];
		const mockFetch = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
			const url = String(input);
			calls.push({
				url,
				method: init?.method,
				headers: (init?.headers as Record<string, string>) ?? {},
			});
			if (url.endsWith('/auth/signup')) {
				return jsonResponse(
					{
						user: { id: 'u1', email: 'a@b.com', project: 'shop', name: 'A', role: 'authenticated', metadata: {}, disabled: false, email_verified: false, created_at: '2026-01-01T00:00:00Z', last_sign_in_at: null },
						access_token: 'jwt-abc',
						refresh_token: 'rt-123',
						token_type: 'Bearer',
						expires_in: 3600,
					},
					201,
				);
			}
			return jsonResponse({ table: 'todos', rows: [{ id: 'r1', data: { title: 'Test' } }] });
		}) as unknown as typeof globalThis.fetch;

		const client = createClient('http://127.0.0.1:61400', 'shop', 'bp_anon_testkey', {
			fetch: mockFetch,
		});
		const session = await client.auth.signUp({ email: 'a@b.com', password: 'password123' });
		expect(session.access_token).toBe('jwt-abc');
		expect(client.getAccessToken()).toBe('jwt-abc');

		const rows = await client.from<{ title: string }>('todos').select({ filter: 'done:false', limit: 10 });
		expect(rows).toHaveLength(1);
		expect(calls[1].url).toBe('http://127.0.0.1:61400/api/v1/shop/tables/todos/rows?filter=done%3Afalse&limit=10');
		expect(calls[1].headers['X-API-Key']).toBe('bp_anon_testkey');
		expect(calls[1].headers.Authorization).toBe('Bearer jwt-abc');
	});

	it('surfaces typed PlatformSdkError on API error envelopes', async () => {
		const mockFetch = vi.fn(async () =>
			jsonResponse({ error: { code: 'forbidden', message: 'RLS denied', request_id: 'req-9' } }, 403),
		) as unknown as typeof globalThis.fetch;

		const client = createClient('http://127.0.0.1:61400', 'shop', 'bp_anon_testkey', {
			fetch: mockFetch,
		});
		await expect(client.from('todos').select()).rejects.toMatchObject({
			name: 'PlatformSdkError',
			status: 403,
			code: 'forbidden',
			message: 'RLS denied',
			requestId: 'req-9',
		} satisfies Partial<PlatformSdkError>);
	});

	it('uploads and creates signed URLs for storage objects', async () => {
		const mockFetch = vi.fn(async (input: RequestInfo | URL) => {
			const url = String(input);
			if (url.endsWith('/sign')) {
				return jsonResponse({ url: '/api/v1/shop/storage/buckets/docs/objects/a.txt?exp=999&token=sig', expires_at: 999 });
			}
			return jsonResponse({ id: 'f1', object_path: 'a.txt', size_bytes: 5 }, 201);
		}) as unknown as typeof globalThis.fetch;

		const client = createClient('http://127.0.0.1:61400', 'shop', 'bp_srv_testkey', {
			fetch: mockFetch,
		});
		const file = await client.storage.from('docs').upload('a.txt', 'hello', 'text/plain');
		expect(file.object_path).toBe('a.txt');
		const signed = await client.storage.from('docs').createSignedUrl('a.txt', 120);
		expect(signed.url).toBe('http://127.0.0.1:61400/api/v1/shop/storage/buckets/docs/objects/a.txt?exp=999&token=sig');
	});

	it('parses SSE realtime events and ignores connected heartbeat', async () => {
		const encoder = new TextEncoder();
		const stream = new ReadableStream<Uint8Array>({
			start(controller) {
				controller.enqueue(encoder.encode('event: connected\ndata: {"project":"shop"}\n\n'));
				controller.enqueue(
					encoder.encode(
						'id: 1\nevent: db.todos.insert\ndata: {"id":"1","project":"shop","topic":"db.todos","action":"insert","resource_id":"r1","payload":{"title":"Hi"},"at":"2026-01-01T00:00:00Z"}\n\n',
					),
				);
				controller.close();
			},
		});
		const mockFetch = vi.fn(async () => new Response(stream, { status: 200 })) as unknown as typeof globalThis.fetch;
		const client = createClient('http://127.0.0.1:61400', 'shop', 'bp_anon_testkey', {
			fetch: mockFetch,
		});

		const received: unknown[] = [];
		const done = new Promise<void>((resolve) => {
			client.realtime.subscribe('db.todos', (ev) => {
				received.push(ev);
				resolve();
			});
		});
		await done;
		expect(received).toHaveLength(1);
		expect((received[0] as { action: string }).action).toBe('insert');
	});
});
