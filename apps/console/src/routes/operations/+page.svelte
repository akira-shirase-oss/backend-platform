<script lang="ts">
	import { onMount } from 'svelte';
	const base = '/console';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import { ApiError, listOperations } from '../../lib/api.ts';
	import StatusBadge from '../../lib/components/StatusBadge.svelte';
	import {
		formatTimestamp,
		type OperationListItem,
		type OperationState,
	} from '../../lib/domain.ts';
	import { consoleSession } from '../../lib/session.svelte.ts';

	let ops = $state<OperationListItem[]>([]);
	let projectFilter = $state('');
	let stateFilter = $state<OperationState | ''>('');
	let loading = $state(true);
	let error = $state<string | null>(null);

	async function load() {
		const token = consoleSession.token;
		if (!token) return;
		loading = true;
		error = null;
		try {
			ops = await listOperations(token, {
				project: projectFilter.trim() || undefined,
				state: stateFilter,
				limit: 100,
			});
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
</script>

<div class="space-y-6">
	<div class="flex flex-wrap items-center justify-between gap-4">
		<div>
			<h1 class="text-2xl font-semibold tracking-tight">Operations</h1>
			<p class="mt-0.5 text-sm text-slate-500 dark:text-zinc-400">
				Every provisioning and reconciliation run recorded in the operation log.
			</p>
		</div>
		<button
			type="button"
			onclick={() => void load()}
			class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-200 dark:hover:bg-zinc-800"
		>
			<RefreshCw class="size-3.5" /> Refresh
		</button>
	</div>

	<form
		onsubmit={(e) => {
			e.preventDefault();
			void load();
		}}
		class="flex flex-wrap items-end gap-3 rounded-2xl border border-slate-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900"
	>
		<div>
			<label for="op-project" class="mb-1 block text-xs font-medium text-slate-600 dark:text-zinc-400">
				Project
			</label>
			<input
				id="op-project"
				type="text"
				bind:value={projectFilter}
				placeholder="all projects"
				class="w-44 rounded-lg border border-slate-300 bg-white px-3 py-1.5 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950"
			/>
		</div>
		<div>
			<label for="op-state" class="mb-1 block text-xs font-medium text-slate-600 dark:text-zinc-400">
				State
			</label>
			<select
				id="op-state"
				bind:value={stateFilter}
				class="rounded-lg border border-slate-300 bg-white px-3 py-1.5 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950"
			>
				<option value="">all states</option>
				<option value="pending">pending</option>
				<option value="running">running</option>
				<option value="succeeded">succeeded</option>
				<option value="partial">partial</option>
			</select>
		</div>
		<button
			type="submit"
			class="rounded-lg bg-slate-900 px-3.5 py-1.5 text-xs font-medium text-white hover:bg-slate-800 dark:bg-zinc-100 dark:text-zinc-950"
		>
			Filter
		</button>
	</form>

	{#if error}
		<div role="alert" class="rounded-xl border border-rose-300 bg-rose-50 px-4 py-3 text-sm text-rose-800 dark:border-rose-900 dark:bg-rose-950/60 dark:text-rose-200">
			{error}
		</div>
	{/if}

	<section class="overflow-hidden rounded-2xl border border-slate-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
		{#if loading && ops.length === 0}
			<p class="p-6 text-sm text-slate-500 dark:text-zinc-400">Loading operations…</p>
		{:else if ops.length === 0}
			<p class="p-8 text-center text-sm text-slate-500 dark:text-zinc-400">No operations match the current filter.</p>
		{:else}
			<div class="overflow-x-auto">
				<table class="w-full text-left text-sm">
					<thead class="border-b border-slate-200 bg-slate-50/70 text-xs text-slate-500 dark:border-zinc-800 dark:bg-zinc-950/40 dark:text-zinc-400">
						<tr>
							<th class="px-5 py-3 font-medium">Operation ID</th>
							<th class="px-5 py-3 font-medium">Project</th>
							<th class="px-5 py-3 font-medium">State</th>
							<th class="px-5 py-3 font-medium">Progress</th>
							<th class="px-5 py-3 font-medium">Rev / Round</th>
							<th class="px-5 py-3 font-medium">Updated</th>
						</tr>
					</thead>
					<tbody class="divide-y divide-slate-200 dark:divide-zinc-800">
						{#each ops as op (op.id)}
							<tr class="hover:bg-slate-50/80 dark:hover:bg-zinc-800/40">
								<td class="px-5 py-3 font-mono text-xs">
									<a href={`${base}/operations/${op.id}`} class="font-medium hover:underline">{op.id}</a>
								</td>
								<td class="px-5 py-3 font-mono text-xs">
									<a href={`${base}/projects/${op.project}`} class="hover:underline">{op.project}</a>
								</td>
								<td class="px-5 py-3"><StatusBadge value={op.state} /></td>
								<td class="px-5 py-3 font-mono text-xs">{op.done_count} / {op.step_count}</td>
								<td class="px-5 py-3 font-mono text-xs">rev {op.revision} · r{op.round}</td>
								<td class="px-5 py-3 text-xs text-slate-500 dark:text-zinc-400">{formatTimestamp(op.updated_at)}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</section>
</div>
