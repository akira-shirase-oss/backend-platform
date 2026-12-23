<script lang="ts">
	import { onMount } from 'svelte';
	const base = '/console';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import { ApiError, listAudit } from '../../lib/api.ts';
	import StatusBadge from '../../lib/components/StatusBadge.svelte';
	import { formatTimestamp, type AuditEvent } from '../../lib/domain.ts';
	import { consoleSession } from '../../lib/session.svelte.ts';

	let events = $state<AuditEvent[]>([]);
	let projectFilter = $state('');
	let loading = $state(true);
	let error = $state<string | null>(null);

	async function load() {
		const token = consoleSession.token;
		if (!token) return;
		loading = true;
		error = null;
		try {
			events = await listAudit(token, {
				project: projectFilter.trim() || undefined,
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
			<h1 class="text-2xl font-semibold tracking-tight">Audit Log</h1>
			<p class="mt-0.5 text-sm text-slate-500 dark:text-zinc-400">
				Append-only administrative actions enforced by PostgreSQL triggers.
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
			<label for="audit-project" class="mb-1 block text-xs font-medium text-slate-600 dark:text-zinc-400">
				Project
			</label>
			<input
				id="audit-project"
				type="text"
				bind:value={projectFilter}
				placeholder="all projects"
				class="w-44 rounded-lg border border-slate-300 bg-white px-3 py-1.5 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950"
			/>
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
		{#if loading && events.length === 0}
			<p class="p-6 text-sm text-slate-500 dark:text-zinc-400">Loading audit events…</p>
		{:else if events.length === 0}
			<p class="p-8 text-center text-sm text-slate-500 dark:text-zinc-400">No audit events recorded yet.</p>
		{:else}
			<div class="overflow-x-auto">
				<table class="w-full text-left text-sm">
					<thead class="border-b border-slate-200 bg-slate-50/70 text-xs text-slate-500 dark:border-zinc-800 dark:bg-zinc-950/40 dark:text-zinc-400">
						<tr>
							<th class="px-5 py-3 font-medium">ID</th>
							<th class="px-5 py-3 font-medium">Principal</th>
							<th class="px-5 py-3 font-medium">Action</th>
							<th class="px-5 py-3 font-medium">Project</th>
							<th class="px-5 py-3 font-medium">Outcome</th>
							<th class="px-5 py-3 font-medium">Detail</th>
							<th class="px-5 py-3 font-medium">Time</th>
						</tr>
					</thead>
					<tbody class="divide-y divide-slate-200 dark:divide-zinc-800">
						{#each events as ev (ev.id)}
							<tr>
								<td class="px-5 py-3 font-mono text-xs text-slate-400">#{ev.id}</td>
								<td class="px-5 py-3 font-mono text-xs">{ev.principal}</td>
								<td class="px-5 py-3 font-mono text-xs font-medium">{ev.action}</td>
								<td class="px-5 py-3 font-mono text-xs">
									{#if ev.project}
										<a href={`${base}/projects/${ev.project}`} class="hover:underline">{ev.project}</a>
									{:else}
										—
									{/if}
								</td>
								<td class="px-5 py-3"><StatusBadge value={ev.outcome} /></td>
								<td class="px-5 py-3 font-mono text-xs text-slate-600 dark:text-zinc-300">
									{ev.detail ?? ev.target_id ?? '—'}
								</td>
								<td class="px-5 py-3 text-xs text-slate-500 dark:text-zinc-400">{formatTimestamp(ev.at)}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</section>
</div>
