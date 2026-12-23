import { describe, expect, it } from 'vitest';
import {
	buildDesiredPayload,
	deriveProjectStatus,
	formatRelativeTime,
	parseCommaList,
	validateIdempotencyKey,
	validateLogicalName,
	validateProjectId,
} from './domain.ts';

describe('project & resource validation', () => {
	it('accepts valid project IDs and refuses invalid shapes', () => {
		expect(validateProjectId('shop')).toBeNull();
		expect(validateProjectId('billing2')).toBeNull();
		expect(validateProjectId('')).toMatch(/required/i);
		expect(validateProjectId('ab')).toMatch(/3–20/);
		expect(validateProjectId('Shop')).toMatch(/lowercase/);
		expect(validateProjectId('1shop')).toMatch(/lowercase/);
		expect(validateProjectId('shop-app')).toMatch(/lowercase/);
	});

	it('validates logical names and idempotency keys', () => {
		expect(validateLogicalName('main')).toBeNull();
		expect(validateLogicalName('user-uploads')).toBeNull();
		expect(validateLogicalName('-bad')).not.toBeNull();
		expect(validateLogicalName('bad-')).not.toBeNull();
		expect(validateLogicalName('bad--name')).not.toBeNull();

		expect(validateIdempotencyKey('')).toBeNull();
		expect(validateIdempotencyKey('deploy-rev-1')).toBeNull();
		expect(validateIdempotencyKey('has space')).not.toBeNull();
	});

	it('builds valid DesiredState payloads and enforces bounds', () => {
		const ok = buildDesiredPayload({
			databasesRaw: 'main, analytics',
			bucketsRaw: 'uploads',
			enableIdentity: true,
			clientsRaw: 'web, cli',
		});
		expect(ok.error).toBeNull();
		expect(ok.spec).toEqual({
			databases: ['main', 'analytics'],
			buckets: ['uploads'],
			identity: { clients: ['web', 'cli'] },
		});

		const empty = buildDesiredPayload({
			databasesRaw: '',
			bucketsRaw: '',
			enableIdentity: false,
			clientsRaw: '',
		});
		expect(empty.spec).toBeNull();
		expect(empty.error).toMatch(/at least one/i);

		const dup = buildDesiredPayload({
			databasesRaw: 'main, main',
			bucketsRaw: '',
			enableIdentity: false,
			clientsRaw: '',
		});
		expect(dup.spec).toBeNull();
		expect(dup.error).toMatch(/Duplicate/);

		const tooMany = buildDesiredPayload({
			databasesRaw: 'a, b, c, d, e, f, g, h, i',
			bucketsRaw: '',
			enableIdentity: false,
			clientsRaw: '',
		});
		expect(tooMany.spec).toBeNull();
		expect(tooMany.error).toMatch(/16-resource/);
	});

	it('parses comma-separated lists cleanly', () => {
		expect(parseCommaList(' main , , uploads , ')).toEqual(['main', 'uploads']);
	});
});

describe('derived project status (desired != observed)', () => {
	it('reports honest statuses without hiding partial or drifted states', () => {
		expect(
			deriveProjectStatus({
				desired_count: 5,
				observed_count: 5,
				latest_operation_state: 'succeeded',
			}),
		).toBe('converged');
		expect(
			deriveProjectStatus({
				desired_count: 5,
				observed_count: 3,
				latest_operation_state: 'succeeded',
			}),
		).toBe('drifted');
		expect(
			deriveProjectStatus({
				desired_count: 5,
				observed_count: 2,
				latest_operation_state: 'partial',
			}),
		).toBe('partial');
		expect(
			deriveProjectStatus({
				desired_count: 5,
				observed_count: 1,
				latest_operation_state: 'running',
			}),
		).toBe('reconciling');
		expect(
			deriveProjectStatus({
				desired_count: 5,
				observed_count: 0,
				latest_operation_state: 'pending',
			}),
		).toBe('pending');
	});

	it('formats relative timestamps cleanly', () => {
		const now = Date.parse('2026-12-23T12:00:00Z');
		expect(formatRelativeTime('2026-12-23T11:59:58Z', now)).toBe('just now');
		expect(formatRelativeTime('2026-12-23T11:59:30Z', now)).toBe('30s ago');
		expect(formatRelativeTime('2026-12-23T11:45:00Z', now)).toBe('15m ago');
		expect(formatRelativeTime(null, now)).toBe('never');
	});
});
