<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	const base = '/console';
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import {
		ApiError,
		getProjectStatus,
		listOperations,
		putDesired,
	} from '../../../lib/api.ts';
	import DesiredEditor from '../../../lib/components/DesiredEditor.svelte';
	import StatusBadge from '../../../lib/components/StatusBadge.svelte';
	import {
		formatTimestamp,
		type DesiredSpec,
		type OperationListItem,
		type ProjectStatus,
	} from '../../../lib/domain.ts';
	import { consoleSession } from '../../../lib/session.svelte.ts';

	const projectId = $derived(page.params.id ?? '');
	let status = $state<ProjectStatus | null>(null);
	let ops = $state<OperationListItem[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	async function load() {
		const token = consoleSession.token;
		if (!token || !projectId) return;
		loading = true;
		error = null;
		try {
			const [proj, opList] = await Promise.all([
				getProjectStatus(token, projectId),
				listOperations(token, { project: projectId, limit: 25 }),
			]);
			status = proj;
			ops = opList;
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

	async function handleUpdate(payload: {
		project: string;
		spec: DesiredSpec;
		idempotencyKey: string | null;
	}) {
		const token = consoleSession.token;
		if (!token) return;
		const admitted = await putDesired(token, payload.project, payload.spec, payload.idempotencyKey);
		notice = `Revision #${admitted.revision} ${admitted.replayed ? 'replayed' : 'submitted'} (operation ${admitted.operation_id}).`;
		await load();
	}
</script>

<div class="space-y-6">
	<div class="flex flex-wrap items-center justify-between gap-4">
		<div>
			<a href={`${base}/`} class="inline-flex items-center gap-1 text-xs font-medium text-slate-500 hover:text-slate-900 dark:text-zinc-400 dark:hover:text-zinc-100">
				<ArrowLeft class="size-3.5" /> Back to fleet
			</a>
			<div class="mt-1 flex items-center gap-3">
				<h1 class="font-mono text-2xl font-semibold tracking-tight">{projectId}</h1>
				{#if status?.latest_operation}
					<StatusBadge value={status.latest_operation.state} />
				{/if}
			</div>
		</div>
		<button
			type="button"
			onclick={() => void load()}
			class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-200 dark:hover:bg-zinc-800"
		>
			<RefreshCw class="size-3.5" /> Refresh
		</button>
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
	{:else if loading && !status}
		<p class="text-sm text-slate-500 dark:text-zinc-400">Loading project…</p>
	{:else if status}
		<div class="grid gap-6 lg:grid-cols-2">
			<section class="rounded-2xl border border-slate-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900">
				<div class="mb-3 flex items-center justify-between">
					<h2 class="text-sm font-semibold">Desired State</h2>
					<span class="font-mono text-xs text-slate-500 dark:text-zinc-400">rev {status.desired_revision}</span>
				</div>
				<pre class="overflow-x-auto rounded-lg bg-slate-50 p-3.5 font-mono text-xs text-slate-800 dark:bg-zinc-950 dark:text-zinc-200">{JSON.stringify(status.desired, null, 2)}</pre>
			</section>

			<section class="rounded-2xl border border-slate-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900">
				<div class="mb-3 flex items-center justify-between">
					<h2 class="text-sm font-semibold">Observed Resources ({status.observed.length})</h2>
					<span class="font-mono text-xs text-slate-500 dark:text-zinc-400">reported by providers</span>
				</div>
				{#if status.observed.length === 0}
					<p class="rounded-lg border border-dashed border-slate-200 p-4 text-xs text-slate-500 dark:border-zinc-800 dark:text-zinc-400">
						No resources reported by providers yet. Waiting for worker reconciliation.
					</p>
				{:else}
					<ul class="divide-y divide-slate-200 dark:divide-zinc-800">
						{#each status.observed as res (`${res.kind}:${res.provider_name}`)}
							<li class="py-2.5 text-xs">
								<div class="flex items-center justify-between gap-2">
									<span class="font-mono font-semibold">{res.provider_name}</span>
									<StatusBadge value={res.kind} />
								</div>
								<div class="mt-1 flex flex-wrap items-center justify-between gap-2 font-mono text-[11px] text-slate-500 dark:text-zinc-400">
									<span>id: {res.resource_id}</span>
									<span>{formatTimestamp(res.observed_at)}</span>
								</div>
							</li>
						{/each}
					</ul>
				{/if}
			</section>
		</div>

		<section class="rounded-2xl border border-slate-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900">
			<h2 class="mb-4 text-sm font-semibold">Update Desired State</h2>
			<DesiredEditor
				lockedProject={status.project}
				initialSpec={status.desired}
				submitLabel="Submit new revision"
				onSubmit={handleUpdate}
			/>
		</section>

		<section class="overflow-hidden rounded-2xl border border-slate-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
			<div class="border-b border-slate-200 px-5 py-3.5 dark:border-zinc-800">
				<h2 class="text-sm font-semibold">Operations ({ops.length})</h2>
			</div>
			<div class="overflow-x-auto">
				<table class="w-full text-left text-sm">
					<thead class="border-b border-slate-200 bg-slate-50/70 text-xs text-slate-500 dark:border-zinc-800 dark:bg-zinc-950/40 dark:text-zinc-400">
						<tr>
							<th class="px-5 py-3 font-medium">Operation ID</th>
							<th class="px-5 py-3 font-medium">State</th>
							<th class="px-5 py-3 font-medium">Revision</th>
							<th class="px-5 py-3 font-medium">Steps Done</th>
							<th class="px-5 py-3 font-medium">Round</th>
							<th class="px-5 py-3 font-medium">Updated</th>
						</tr>
					</thead>
					<tbody class="divide-y divide-slate-200 dark:divide-zinc-800">
						{#each ops as op (op.id)}
							<tr class="hover:bg-slate-50/80 dark:hover:bg-zinc-800/40">
								<td class="px-5 py-3 font-mono text-xs">
									<a href={`${base}/operations/${op.id}`} class="font-medium hover:underline">{op.id}</a>
								</td>
								<td class="px-5 py-3"><StatusBadge value={op.state} /></td>
								<td class="px-5 py-3 font-mono text-xs">rev {op.revision}</td>
								<td class="px-5 py-3 font-mono text-xs">{op.done_count} / {op.step_count}</td>
								<td class="px-5 py-3 font-mono text-xs">{op.round}</td>
								<td class="px-5 py-3 text-xs text-slate-500 dark:text-zinc-400">{formatTimestamp(op.updated_at)}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</section>
	{/if}
</div>
