import { describe, expect, it, vi } from 'vitest';
import {
	ApiError,
	checkReady,
	getOperationEvents,
	listAudit,
	listOperations,
	listProjects,
	putDesired,
	retryOperation,
} from './api.ts';

function jsonResponse(body: unknown, status = 200, headers: Record<string, string> = {}): Response {
	return new Response(JSON.stringify(body), {
		status,
		headers: { 'content-type': 'application/json', ...headers },
	});
}

describe('control-plane API client', () => {
	it('sends Bearer auth and parses project list', async () => {
		const fetchFn = vi.fn<typeof fetch>().mockResolvedValue(
			jsonResponse({
				projects: [
					{
						project: 'shop',
						desired_revision: 2,
						desired_count: 5,
						observed_count: 5,
						latest_operation_id: 'op-1',
						latest_operation_state: 'succeeded',
						updated_at: '2026-12-23T10:00:00Z',
					},
				],
			}),
		);

		const projects = await listProjects('secret-token-32-chars-minimum-000', 25, fetchFn);
		expect(projects).toHaveLength(1);
		expect(projects[0]?.project).toBe('shop');
		const [url, init] = fetchFn.mock.calls[0]!;
		expect(url).toBe('/v1/projects?limit=25');
		expect((init?.headers as Record<string, string>).Authorization).toBe(
			'Bearer secret-token-32-chars-minimum-000',
		);
	});

	it('forwards Idempotency-Key on putDesired and surfaces envelope errors', async () => {
		const fetchFn = vi
			.fn<typeof fetch>()
			.mockResolvedValueOnce(
				jsonResponse(
					{ operation_id: 'op-9', revision: 1, replayed: false, steps: 2 },
					202,
				),
			)
			.mockResolvedValueOnce(
				jsonResponse(
					{
						error: {
							code: 'control_plane_unavailable',
							message: 'control database unreachable',
							request_id: 'req-123',
						},
					},
					503,
					{ 'retry-after': '1' },
				),
			);

		const admitted = await putDesired(
			'tok',
			'shop',
			{ databases: ['main'], buckets: [] },
			'idem-1',
			fetchFn,
		);
		expect(admitted.operation_id).toBe('op-9');
		const [, init] = fetchFn.mock.calls[0]!;
		expect((init?.headers as Record<string, string>)['Idempotency-Key']).toBe('idem-1');

		await expect(listAudit('tok', { project: 'shop' }, fetchFn)).rejects.toMatchObject({
			status: 503,
			code: 'control_plane_unavailable',
			requestId: 'req-123',
			retryAfter: '1',
			isUnavailable: true,
		});
	});

	it('reports readyz failures and network errors honestly without throwing', async () => {
		const okFetch = vi.fn<typeof fetch>().mockResolvedValue(jsonResponse({ status: 'ready' }));
		expect((await checkReady(okFetch)).ready).toBe(true);

		const downFetch = vi.fn<typeof fetch>().mockRejectedValue(new TypeError('Failed to fetch'));
		const probe = await checkReady(downFetch);
		expect(probe.ready).toBe(false);
		expect(probe.error).toBeInstanceOf(ApiError);
		expect(probe.error?.isUnavailable).toBe(true);
	});

	it('builds query filters for operations, events, and retries', async () => {
		const fetchFn = vi
			.fn<typeof fetch>()
			.mockResolvedValueOnce(jsonResponse({ operations: [] }))
			.mockResolvedValueOnce(jsonResponse({ operation_id: 'op-1', events: [] }))
			.mockResolvedValueOnce(jsonResponse({ operation_id: 'op-1' }, 202));

		await listOperations('tok', { project: 'shop', state: 'partial', limit: 20 }, fetchFn);
		expect(fetchFn.mock.calls[0]?.[0]).toBe('/v1/operations?project=shop&state=partial&limit=20');

		await getOperationEvents('tok', 'op-1', 50, fetchFn);
		expect(fetchFn.mock.calls[1]?.[0]).toBe('/v1/operations/op-1/events?limit=50');

		await retryOperation('tok', 'op-1', fetchFn);
		expect(fetchFn.mock.calls[2]?.[0]).toBe('/v1/operations/op-1/retry');
		expect(fetchFn.mock.calls[2]?.[1]?.method).toBe('POST');
	});
});
