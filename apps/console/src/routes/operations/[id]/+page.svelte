<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	const base = '/console';
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
	import {
		ApiError,
		getOperation,
		getOperationEvents,
		retryOperation,
	} from '../../../lib/api.ts';
	import StatusBadge from '../../../lib/components/StatusBadge.svelte';
	import {
		formatTimestamp,
		type OperationEvent,
		type OperationSummary,
	} from '../../../lib/domain.ts';
	import { consoleSession } from '../../../lib/session.svelte.ts';

	const opId = $derived(page.params.id ?? '');
	let op = $state<OperationSummary | null>(null);
	let events = $state<OperationEvent[]>([]);
	let loading = $state(true);
	let retrying = $state(false);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	async function load() {
		const token = consoleSession.token;
		if (!token || !opId) return;
		loading = true;
		error = null;
		try {
			const [summary, timeline] = await Promise.all([
				getOperation(token, opId),
				getOperationEvents(token, opId),
			]);
			op = summary;
			events = timeline;
		} catch (err) {
			if (err instanceof ApiError && err.status === 401) {
				consoleSession.signOut();
				return;
			}
			error = err instanceof Error ? err.message : String(err);
		} finally {
			loading = false;
		}
	}

	onMount(() => {
		void load();
	});

	async function handleRetry() {
		const token = consoleSession.token;
		if (!token || !op) return;
		retrying = true;
		error = null;
		notice = null;
		try {
			await retryOperation(token, op.id);
			notice = 'Retry round queued for the reconciler worker.';
			await load();
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		} finally {
			retrying = false;
		}
	}
</script>

<div class="space-y-6">
	<div class="flex flex-wrap items-center justify-between gap-4">
		<div>
			<a href={`${base}/operations`} class="inline-flex items-center gap-1 text-xs font-medium text-slate-500 hover:text-slate-900 dark:text-zinc-400 dark:hover:text-zinc-100">
				<ArrowLeft class="size-3.5" /> Back to operations
			</a>
			<div class="mt-1 flex flex-wrap items-center gap-3">
				<h1 class="font-mono text-xl font-semibold tracking-tight">{opId}</h1>
				{#if op}
					<StatusBadge value={op.state} />
				{/if}
			</div>
			{#if op}
				<p class="mt-1 font-mono text-xs text-slate-500 dark:text-zinc-400">
					project <a href={`${base}/projects/${op.project}`} class="underline">{op.project}</a> · rev {op.revision} · round {op.round}
				</p>
			{/if}
		</div>

		<div class="flex items-center gap-2">
			{#if op?.state === 'partial'}
				<button
					type="button"
					disabled={retrying}
					onclick={() => void handleRetry()}
					class="inline-flex items-center gap-1.5 rounded-lg bg-rose-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-rose-700 disabled:opacity-50"
				>
					<RotateCcw class="size-3.5" />
					{retrying ? 'Retrying…' : 'Retry partial operation'}
				</button>
			{/if}
			<button
				type="button"
				onclick={() => void load()}
				class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-200 dark:hover:bg-zinc-800"
			>
				<RefreshCw class="size-3.5" /> Refresh
			</button>
		</div>
	</div>

	{#if notice}
		<div class="rounded-xl border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-900 dark:border-emerald-900/70 dark:bg-emerald-950/50 dark:text-emerald-200">
			{notice}
		</div>
	{/if}

	{#if error}
		<div role="alert" class="rounded-xl border border-rose-300 bg-rose-50 px-4 py-3 text-sm text-rose-800 dark:border-rose-900 dark:bg-rose-950/60 dark:text-rose-200">
			{error}
		</div>
	{:else if loading && !op}
		<p class="text-sm text-slate-500 dark:text-zinc-400">Loading operation…</p>
	{:else if op}
		<section class="overflow-hidden rounded-2xl border border-slate-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
			<div class="border-b border-slate-200 px-5 py-3.5 dark:border-zinc-800">
				<h2 class="text-sm font-semibold">Recorded Steps ({op.steps.length})</h2>
			</div>
			<div class="overflow-x-auto">
				<table class="w-full text-left text-sm">
					<thead class="border-b border-slate-200 bg-slate-50/70 text-xs text-slate-500 dark:border-zinc-800 dark:bg-zinc-950/40 dark:text-zinc-400">
						<tr>
							<th class="px-4 py-3 font-medium">#</th>
							<th class="px-4 py-3 font-medium">Kind</th>
							<th class="px-4 py-3 font-medium">Logical / Provider Name</th>
							<th class="px-4 py-3 font-medium">Status</th>
							<th class="px-4 py-3 font-medium">Attempts</th>
							<th class="px-4 py-3 font-medium">Resource ID</th>
							<th class="px-4 py-3 font-medium">Last Error</th>
						</tr>
					</thead>
					<tbody class="divide-y divide-slate-200 dark:divide-zinc-800">
						{#each op.steps as step (step.position)}
							<tr>
								<td class="px-4 py-3 font-mono text-xs">{step.position}</td>
								<td class="px-4 py-3 font-mono text-xs">{step.kind}</td>
								<td class="px-4 py-3">
									<p class="font-mono text-xs font-medium">{step.name}</p>
									<p class="font-mono text-[11px] text-slate-500 dark:text-zinc-400">{step.provider_name}</p>
								</td>
								<td class="px-4 py-3"><StatusBadge value={step.status} /></td>
								<td class="px-4 py-3 font-mono text-xs">{step.attempts}</td>
								<td class="px-4 py-3 font-mono text-xs">
									{step.resource_id ?? '—'}
									{#if step.adopted}
										<span class="ml-1 rounded bg-slate-100 px-1.5 py-0.5 text-[10px] dark:bg-zinc-800">adopted</span>
									{/if}
								</td>
								<td class="px-4 py-3 font-mono text-xs text-rose-600 dark:text-rose-400">
									{step.last_error ?? '—'}
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</section>

		<section class="overflow-hidden rounded-2xl border border-slate-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
			<div class="flex items-center justify-between border-b border-slate-200 px-5 py-3.5 dark:border-zinc-800">
				<h2 class="text-sm font-semibold">Append-Only Operation Events ({events.length})</h2>
				<span class="font-mono text-xs text-slate-500 dark:text-zinc-400">immutable log</span>
			</div>
			<ol class="divide-y divide-slate-200 dark:divide-zinc-800">
				{#each events as ev (ev.id)}
					<li class="flex flex-wrap items-center justify-between gap-2 px-5 py-3 text-xs">
						<div class="flex flex-wrap items-center gap-2.5">
							<span class="font-mono text-slate-400">#{ev.id}</span>
							<StatusBadge value={ev.event} />
							{#if ev.position !== null}
								<span class="font-mono text-slate-600 dark:text-zinc-300">step {ev.position}</span>
							{/if}
							{#if ev.attempts !== null}
								<span class="font-mono text-slate-500 dark:text-zinc-400">attempt {ev.attempts}</span>
							{/if}
							{#if ev.lease_token !== null}
								<span class="font-mono text-slate-500 dark:text-zinc-400">lease #{ev.lease_token}</span>
							{/if}
							{#if ev.detail}
								<span class="font-mono text-slate-700 dark:text-zinc-200">{ev.detail}</span>
							{/if}
						</div>
						<span class="font-mono text-[11px] text-slate-500 dark:text-zinc-400">{formatTimestamp(ev.at)}</span>
					</li>
				{/each}
			</ol>
		</section>
	{/if}
</div>
