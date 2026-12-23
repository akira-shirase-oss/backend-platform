import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import DesiredEditor from './DesiredEditor.svelte';

describe('DesiredEditor', () => {
	it('refuses invalid project IDs and empty specs before calling onSubmit', async () => {
		const onSubmit = vi.fn().mockResolvedValue(undefined);
		render(DesiredEditor, { onSubmit });

		await fireEvent.click(screen.getByRole('button', { name: /submit desired state/i }));
		expect(screen.getByRole('alert').textContent).toMatch(/Project ID is required/i);
		expect(onSubmit).not.toHaveBeenCalled();

		await fireEvent.input(screen.getByLabelText(/Project ID/i), { target: { value: 'shop' } });
		await fireEvent.click(screen.getByRole('button', { name: /submit desired state/i }));
		expect(screen.getByRole('alert').textContent).toMatch(/at least one/i);
		expect(onSubmit).not.toHaveBeenCalled();
	});

	it('submits a validated DesiredState payload with optional idempotency key', async () => {
		const onSubmit = vi.fn().mockResolvedValue(undefined);
		render(DesiredEditor, { onSubmit });

		await fireEvent.input(screen.getByLabelText(/Project ID/i), { target: { value: 'shop' } });
		await fireEvent.input(screen.getByLabelText(/Databases/i), { target: { value: 'main' } });
		await fireEvent.input(screen.getByLabelText(/Buckets/i), { target: { value: 'uploads' } });
		await fireEvent.input(screen.getByLabelText(/Idempotency-Key/i), {
			target: { value: 'rev-1-key' },
		});
		await fireEvent.click(screen.getByRole('button', { name: /submit desired state/i }));

		expect(onSubmit).toHaveBeenCalledWith({
			project: 'shop',
			spec: { databases: ['main'], buckets: ['uploads'] },
			idempotencyKey: 'rev-1-key',
		});
	});
});
