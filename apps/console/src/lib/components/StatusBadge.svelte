<script lang="ts">
	interface Props {
		value: string;
	}

	let { value }: Props = $props();

	const tone = $derived.by(() => {
		switch (value) {
			case 'converged':
			case 'succeeded':
			case 'done':
			case 'accepted':
			case 'ready':
				return 'border-emerald-200 bg-emerald-50 text-emerald-800 dark:border-emerald-900/70 dark:bg-emerald-950/60 dark:text-emerald-300';
			case 'reconciling':
			case 'running':
			case 'pending':
			case 'uncertain':
			case 'replayed':
				return 'border-amber-200 bg-amber-50 text-amber-800 dark:border-amber-900/70 dark:bg-amber-950/60 dark:text-amber-300';
			case 'partial':
			case 'blocked':
			case 'gave_up':
			case 'drifted':
			case 'refused':
			case 'degraded':
				return 'border-rose-200 bg-rose-50 text-rose-800 dark:border-rose-900/70 dark:bg-rose-950/60 dark:text-rose-300';
			default:
				return 'border-slate-200 bg-slate-100 text-slate-700 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300';
		}
	});
</script>

<span
	class="inline-flex items-center rounded-md border px-2 py-0.5 font-mono text-xs font-medium {tone}"
>
	{value}
</span>
