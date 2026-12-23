<script lang="ts">
	import AlertTriangle from '@lucide/svelte/icons/alert-triangle';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import { formatTimestamp } from '../domain.ts';
	import type { HealthState } from '../session.svelte.ts';

	interface Props {
		state: HealthState;
		reason: string | null;
		lastObservedAt: string | null;
		onRetry?: () => void;
	}

	let { state, reason, lastObservedAt, onRetry }: Props = $props();
</script>

{#if state === 'degraded'}
	<div
		role="alert"
		data-testid="degraded-banner"
		class="mb-6 flex flex-wrap items-start justify-between gap-4 rounded-xl border border-rose-300 bg-rose-50 px-4 py-3.5 text-rose-950 dark:border-rose-900/70 dark:bg-rose-950/50 dark:text-rose-100"
	>
		<div class="flex items-start gap-3">
			<AlertTriangle class="mt-0.5 size-5 shrink-0 text-rose-600 dark:text-rose-400" />
			<div class="space-y-1 text-sm">
				<p class="font-semibold">Control plane degraded — cannot manage right now</p>
				<p class="text-rose-900/85 dark:text-rose-200/85">
					{reason ?? 'The control API or database is unreachable.'}
					Running applications remain unaffected because the control plane is not in their request path.
				</p>
				<p class="font-mono text-xs text-rose-800/80 dark:text-rose-300/80">
					Last observed healthy: {formatTimestamp(lastObservedAt)}
				</p>
			</div>
		</div>
		{#if onRetry}
			<button
				type="button"
				onclick={onRetry}
				class="inline-flex items-center gap-1.5 rounded-lg border border-rose-300 bg-white px-3 py-1.5 text-xs font-medium text-rose-900 hover:bg-rose-100 dark:border-rose-800 dark:bg-rose-900/40 dark:text-rose-100 dark:hover:bg-rose-900/70"
			>
				<RefreshCw class="size-3.5" />
				Retry probe
			</button>
		{/if}
	</div>
{/if}
