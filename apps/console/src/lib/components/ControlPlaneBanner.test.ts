import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import ControlPlaneBanner from './ControlPlaneBanner.svelte';

describe('ControlPlaneBanner', () => {
	it('renders an honest degraded alert when the control plane is unreachable', async () => {
		const onRetry = vi.fn();
		render(ControlPlaneBanner, {
			state: 'degraded',
			reason: 'control database unavailable',
			lastObservedAt: '2026-12-23T12:00:00Z',
			onRetry,
		});

		const alert = screen.getByRole('alert');
		expect(alert.textContent).toContain('Control plane degraded');
		expect(alert.textContent).toContain('Running applications remain unaffected');
		expect(alert.textContent).toContain('control database unavailable');

		await fireEvent.click(screen.getByRole('button', { name: /retry probe/i }));
		expect(onRetry).toHaveBeenCalledOnce();
	});

	it('renders nothing when the control plane is ready', () => {
		render(ControlPlaneBanner, {
			state: 'ready',
			reason: null,
			lastObservedAt: '2026-12-23T12:00:00Z',
		});
		expect(screen.queryByRole('alert')).toBeNull();
	});
});
