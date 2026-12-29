<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	const base = '/console';
	import ArrowRight from '@lucide/svelte/icons/arrow-right';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import {
		getProjectStatus,
		listOperations,
		putDesired,
	} from '../../../../lib/api.ts';
	import DesiredEditor from '../../../../lib/components/DesiredEditor.svelte';
	import StatusBadge from '../../../../lib/components/StatusBadge.svelte';
	import {
		formatRelativeTime,
		type DesiredSpec,
		type OperationListItem,
		type ProjectStatus,
	} from '../../../../lib/domain.ts';
	import { consoleSession } from '../../../../lib/session.svelte.ts';

	const projectId = $derived(page.params.id ?? '');

	let status = $state<ProjectStatus | null>(null);
	let ops = $state<OperationListItem[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let editing = $state(false);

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
			error = err instanceof Error ? err.message : String(err);
		} finally {
			loading = false;
		}
	}

	onMount(() => {
		void load();
	});

	async function handleSave(payload: {
		project: string;
		spec: DesiredSpec;
		idempotencyKey: string | null;
	}) {
		const token = consoleSession.token;
		if (!token) return;
		await putDesired(token, projectId, payload.spec, payload.idempotencyKey);
		editing = false;
		await load();
	}
</script>

<div class="space-y-6">
	<div class="flex flex-wrap items-center justify-between gap-4">
		<div>
			<h1 class="text-2xl font-semibold tracking-tight">Infrastructure & Reconciliation</h1>
			<p class="mt-0.5 text-sm text-slate-500 dark:text-zinc-400">
				Desired specification vs observed provider resources and reconciliation operations for <code class="font-mono">{projectId}</code>.
			</p>
		</div>
		<div class="flex items-center gap-2">
			<button
				type="button"
				onclick={() => void load()}
				class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs font-medium hover:bg-slate-50 dark:border-zinc-800 dark:bg-zinc-900"
			>
				<RefreshCw class="size-3.5" /> Refresh
			</button>
			<button
				type="button"
				onclick={() => (editing = !editing)}
				class="rounded-lg bg-slate-900 px-3.5 py-2 text-xs font-medium text-white hover:bg-slate-800 dark:bg-zinc-100 dark:text-zinc-950"
			>
				{editing ? 'Cancel edit' : 'Edit desired state'}
			</button>
		</div>
	</div>

	{#if error}
		<div role="alert" class="rounded-xl border border-rose-300 bg-rose-50 px-4 py-3 text-sm text-rose-800 dark:border-rose-900 dark:bg-rose-950/60 dark:text-rose-200">
			{error}
		</div>
	{/if}

	{#if editing && status}
		<section class="rounded-2xl border border-slate-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900">
			<h2 class="mb-4 text-base font-semibold">Update Desired Infrastructure</h2>
			<DesiredEditor lockedProject={projectId} initialSpec={status.desired} onSubmit={handleSave} submitLabel="Commit revision" />
		</section>
	{/if}

	{#if loading && !status}
		<p class="text-sm text-slate-500">Loading infrastructure status…</p>
	{:else if status}
		<div class="grid gap-6 lg:grid-cols-2">
			<section class="rounded-2xl border border-slate-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900">
				<div class="flex items-center justify-between">
					<h2 class="text-sm font-semibold">Desired Specification</h2>
					<span class="font-mono text-xs text-slate-500">revision #{status.desired_revision}</span>
				</div>
				<pre class="mt-3 overflow-x-auto rounded-xl bg-slate-50 p-3 font-mono text-xs dark:bg-zinc-950">{JSON.stringify(status.desired, null, 2)}</pre>
			</section>

			<section class="rounded-2xl border border-slate-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900">
				<div class="flex items-center justify-between">
					<h2 class="text-sm font-semibold">Observed Resources ({status.observed.length})</h2>
					{#if status.latest_operation}
						<StatusBadge value={status.latest_operation.state} />
					{/if}
				</div>
				{#if status.observed.length === 0}
					<p class="mt-3 text-xs text-slate-500 dark:text-zinc-400">No observed provider resources yet.</p>
				{:else}
					<div class="mt-3 divide-y divide-slate-200 text-xs dark:divide-zinc-800">
						{#each status.observed as res (res.provider_name)}
							<div class="flex items-center justify-between gap-2 py-2">
								<div>
									<p class="font-mono font-medium">{res.provider_name}</p>
									<p class="text-slate-500 dark:text-zinc-400">{res.kind}</p>
								</div>
								<code class="rounded bg-slate-100 px-2 py-0.5 font-mono text-[11px] dark:bg-zinc-800">{res.resource_id}</code>
							</div>
						{/each}
					</div>
				{/if}
			</section>
		</div>

		<section class="overflow-hidden rounded-2xl border border-slate-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
			<div class="border-b border-slate-200 px-5 py-3.5 dark:border-zinc-800">
				<h2 class="text-sm font-semibold">Project Operations ({ops.length})</h2>
			</div>
			<div class="divide-y divide-slate-200 text-xs dark:divide-zinc-800">
				{#each ops as op (op.id)}
					<a href={`${base}/operations/${op.id}`} class="flex items-center justify-between px-5 py-3 hover:bg-slate-50 dark:hover:bg-zinc-800/60">
						<div class="flex items-center gap-3">
							<StatusBadge value={op.state} />
							<span class="font-mono">rev #{op.revision} · round {op.round}</span>
							<span class="text-slate-500">{op.done_count}/{op.step_count} steps</span>
						</div>
						<span class="inline-flex items-center gap-1 text-slate-500">
							{formatRelativeTime(op.updated_at)} <ArrowRight class="size-3.5" />
						</span>
					</a>
				{/each}
			</div>
		</section>
	{/if}
</div>
