<script lang="ts">
	import { onMount } from 'svelte';
	const base = '/console';
	import ArrowRight from '@lucide/svelte/icons/arrow-right';
	import Plus from '@lucide/svelte/icons/plus';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import { ApiError, getOperationCounts, listProjects, putDesired } from '../lib/api.ts';
	import DesiredEditor from '../lib/components/DesiredEditor.svelte';
	import StatusBadge from '../lib/components/StatusBadge.svelte';
	import {
		deriveProjectStatus,
		formatRelativeTime,
		type AdmittedResponse,
		type DesiredSpec,
		type OperationCounts,
		type ProjectListItem,
	} from '../lib/domain.ts';
	import { consoleSession } from '../lib/session.svelte.ts';

	let projects = $state<ProjectListItem[]>([]);
	let counts = $state<OperationCounts>({ pending: 0, running: 0, succeeded: 0, partial: 0 });
	let loading = $state(true);
	let loadError = $state<string | null>(null);
	let showCreate = $state(false);
	let lastAdmitted = $state<AdmittedResponse | null>(null);

	async function load() {
		const token = consoleSession.token;
		if (!token) return;
		loading = true;
		loadError = null;
		try {
			const [projList, opCounts] = await Promise.all([
				listProjects(token, 100),
				getOperationCounts(token),
			]);
			projects = projList;
			counts = opCounts;
			consoleSession.counts = opCounts;
		} catch (err) {
			if (err instanceof ApiError && err.status === 401) {
				consoleSession.signOut();
				return;
			}
			loadError = err instanceof Error ? err.message : String(err);
		} finally {
			loading = false;
		}
	}

	onMount(() => {
		void load();
	});

	async function handleCreate(payload: {
		project: string;
		spec: DesiredSpec;
		idempotencyKey: string | null;
	}) {
		const token = consoleSession.token;
		if (!token) return;
		const admitted = await putDesired(token, payload.project, payload.spec, payload.idempotencyKey);
		lastAdmitted = admitted;
		showCreate = false;
		await load();
	}
</script>

<div class="space-y-6">
	<div class="flex flex-wrap items-center justify-between gap-4">
		<div>
			<h1 class="text-2xl font-semibold tracking-tight">Fleet Overview</h1>
			<p class="mt-0.5 text-sm text-slate-500 dark:text-zinc-400">
				Desired configuration reconciled against observed provider state.
			</p>
		</div>
		<div class="flex items-center gap-2">
			<button
				type="button"
				onclick={() => void load()}
				class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-200 dark:hover:bg-zinc-800"
			>
				<RefreshCw class="size-3.5" />
				Refresh
			</button>
			<button
				type="button"
				onclick={() => (showCreate = !showCreate)}
				class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3.5 py-2 text-xs font-medium text-white hover:bg-slate-800 dark:bg-zinc-100 dark:text-zinc-950 dark:hover:bg-zinc-200"
			>
				<Plus class="size-3.5" />
				{showCreate ? 'Close form' : 'New project / desired state'}
			</button>
		</div>
	</div>

	<div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
		<div class="rounded-xl border border-slate-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
			<p class="text-xs font-medium text-slate-500 dark:text-zinc-400">Pending ops</p>
			<p class="mt-1 font-mono text-2xl font-semibold">{counts.pending}</p>
		</div>
		<div class="rounded-xl border border-slate-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
			<p class="text-xs font-medium text-slate-500 dark:text-zinc-400">Running ops</p>
			<p class="mt-1 font-mono text-2xl font-semibold text-amber-600 dark:text-amber-400">{counts.running}</p>
		</div>
		<div class="rounded-xl border border-slate-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
			<p class="text-xs font-medium text-slate-500 dark:text-zinc-400">Succeeded ops</p>
			<p class="mt-1 font-mono text-2xl font-semibold text-emerald-600 dark:text-emerald-400">{counts.succeeded}</p>
		</div>
		<div class="rounded-xl border border-slate-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
			<p class="text-xs font-medium text-slate-500 dark:text-zinc-400">Partial ops</p>
			<p class="mt-1 font-mono text-2xl font-semibold {counts.partial > 0 ? 'text-rose-600 dark:text-rose-400' : ''}">
				{counts.partial}
			</p>
		</div>
	</div>

	{#if lastAdmitted}
		<div class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-900 dark:border-emerald-900/70 dark:bg-emerald-950/50 dark:text-emerald-200">
			<span>
				Desired revision <strong>#{lastAdmitted.revision}</strong>
				{lastAdmitted.replayed ? 'replayed' : 'accepted'} ({lastAdmitted.steps} planned steps).
			</span>
			<a
				href={`${base}/operations/${lastAdmitted.operation_id}`}
				class="inline-flex items-center gap-1 font-mono text-xs font-semibold underline"
			>
				Inspect operation <ArrowRight class="size-3.5" />
			</a>
		</div>
	{/if}

	{#if showCreate}
		<section class="rounded-2xl border border-slate-200 bg-white p-5 shadow-sm dark:border-zinc-800 dark:bg-zinc-900">
			<h2 class="mb-4 text-base font-semibold">Write Desired State</h2>
			<DesiredEditor onSubmit={handleCreate} submitLabel="Commit desired state" />
		</section>
	{/if}

	{#if loadError}
		<div role="alert" class="rounded-xl border border-rose-300 bg-rose-50 px-4 py-3 text-sm text-rose-800 dark:border-rose-900 dark:bg-rose-950/60 dark:text-rose-200">
			{loadError}
		</div>
	{/if}

	<section class="overflow-hidden rounded-2xl border border-slate-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
		<div class="flex items-center justify-between border-b border-slate-200 px-5 py-3.5 dark:border-zinc-800">
			<h2 class="text-sm font-semibold">Projects ({projects.length})</h2>
			<span class="font-mono text-xs text-slate-500 dark:text-zinc-400">desired ≠ observed</span>
		</div>

		{#if loading && projects.length === 0}
			<p class="p-6 text-sm text-slate-500 dark:text-zinc-400">Loading projects…</p>
		{:else if projects.length === 0}
			<div class="p-8 text-center">
				<p class="text-sm font-medium">No projects recorded yet</p>
				<p class="mt-1 text-xs text-slate-500 dark:text-zinc-400">
					Submit a desired state above to create a project and schedule reconciliation.
				</p>
			</div>
		{:else}
			<div class="overflow-x-auto">
				<table class="w-full text-left text-sm">
					<thead class="border-b border-slate-200 bg-slate-50/70 text-xs text-slate-500 dark:border-zinc-800 dark:bg-zinc-950/40 dark:text-zinc-400">
						<tr>
							<th class="px-5 py-3 font-medium">Project</th>
							<th class="px-5 py-3 font-medium">Status</th>
							<th class="px-5 py-3 font-medium">Revision</th>
							<th class="px-5 py-3 font-medium">Observed / Desired</th>
							<th class="px-5 py-3 font-medium">Latest Op</th>
							<th class="px-5 py-3 font-medium">Updated</th>
						</tr>
					</thead>
					<tbody class="divide-y divide-slate-200 dark:divide-zinc-800">
						{#each projects as item (item.project)}
							{@const derived = deriveProjectStatus(item)}
							<tr class="hover:bg-slate-50/80 dark:hover:bg-zinc-800/40">
								<td class="px-5 py-3.5 font-mono font-medium">
									<a href={`${base}/projects/${item.project}`} class="hover:underline">
										{item.project}
									</a>
								</td>
								<td class="px-5 py-3.5"><StatusBadge value={derived} /></td>
								<td class="px-5 py-3.5 font-mono text-xs">rev {item.desired_revision}</td>
								<td class="px-5 py-3.5 font-mono text-xs">
									{item.observed_count} / {item.desired_count}
								</td>
								<td class="px-5 py-3.5 font-mono text-xs">
									{#if item.latest_operation_id}
										<a href={`${base}/operations/${item.latest_operation_id}`} class="text-slate-600 hover:underline dark:text-zinc-300">
											{item.latest_operation_id.slice(0, 8)}… ({item.latest_operation_state})
										</a>
									{:else}
										—
									{/if}
								</td>
								<td class="px-5 py-3.5 text-xs text-slate-500 dark:text-zinc-400">
									{formatRelativeTime(item.updated_at)}
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</section>
</div>
