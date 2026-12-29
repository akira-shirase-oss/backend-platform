import { describe, expect, it } from 'vitest';
import { buildSdkQuickstart, coerceColumnValue, formatBytes } from './baas.ts';

describe('baas helpers', () => {
	it('formats byte sizes cleanly', () => {
		expect(formatBytes(0)).toBe('0 B');
		expect(formatBytes(512)).toBe('512 B');
		expect(formatBytes(2048)).toBe('2.0 KiB');
		expect(formatBytes(2 * 1024 * 1024)).toBe('2.00 MiB');
	});

	it('coerces typed column inputs and catches invalid values', () => {
		expect(coerceColumnValue('text', 'hello')).toEqual({ value: 'hello', error: null });
		expect(coerceColumnValue('number', '42.5')).toEqual({ value: 42.5, error: null });
		expect(coerceColumnValue('number', 'abc').error).toContain('not a valid number');
		expect(coerceColumnValue('boolean', 'true')).toEqual({ value: true, error: null });
		expect(coerceColumnValue('boolean', 'false')).toEqual({ value: false, error: null });
		expect(coerceColumnValue('boolean', 'maybe').error).toContain('true or false');
		expect(coerceColumnValue('json', '{"a":1}')).toEqual({ value: { a: 1 }, error: null });
		expect(coerceColumnValue('json', '{bad').error).toContain('Invalid JSON');
	});

	it('builds a tailored SDK quickstart snippet', () => {
		const snippet = buildSdkQuickstart('http://127.0.0.1:61400', 'shop', 'orders');
		expect(snippet).toContain("createClient('http://127.0.0.1:61400', 'shop'");
		expect(snippet).toContain("bp.from('orders')");
		expect(snippet).toContain("bp.realtime.subscribe('db.orders'");
	});
});
