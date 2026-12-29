<script lang="ts">
	import { onMount } from 'svelte';
	const base = '/console';
	import ArrowRight from '@lucide/svelte/icons/arrow-right';
	import Code from '@lucide/svelte/icons/code';
	import HardDrive from '@lucide/svelte/icons/hard-drive';
	import Plus from '@lucide/svelte/icons/plus';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import Table2 from '@lucide/svelte/icons/table-2';
	import Users from '@lucide/svelte/icons/users';
	import { ApiError, getOperationCounts, listProjects, putDesired } from '../lib/api.ts';
	import { getProjectOverview, type ProjectOverview } from '../lib/baas.ts';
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
	let overviews = $state<Record<string, ProjectOverview>>({});
	let counts = $state<OperationCounts>({ pending: 0, running: 0, succeeded: 0, partial: 0 });
	let loading = $state(true);
	let loadError = $state<string | null>(null);
	let showCreate = $state(false);
	let lastAdmitted = $state<{ project: string; admitted: AdmittedResponse } | null>(null);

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
			const entries = await Promise.all(
				projList.map(async (p) => {
					try {
						return [p.project, await getProjectOverview(token, p.project)] as const;
					} catch {
						return null;
					}
				}),
			);
			const nextMap: Record<string, ProjectOverview> = {};
			for (const entry of entries) {
				if (entry) nextMap[entry[0]] = entry[1];
			}
			overviews = nextMap;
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
		lastAdmitted = { project: payload.project, admitted };
		showCreate = false;
		await load();
	}
</script>

<div class="space-y-6">
	<div class="flex flex-wrap items-center justify-between gap-4">
		<div>
			<h1 class="text-2xl font-semibold tracking-tight">Projects</h1>
			<p class="mt-0.5 text-sm text-slate-500 dark:text-zinc-400">
				Each project comes with isolated Postgres tables, Auto-REST CRUD + RLS, SQL Editor, Auth, Storage, Realtime SSE, and Webhooks.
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
				class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-emerald-500"
			>
				<Plus class="size-3.5" />
				{showCreate ? 'Close form' : 'New Project'}
			</button>
		</div>
	</div>

	{#if lastAdmitted}
		<div class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-900 dark:border-emerald-900/70 dark:bg-emerald-950/50 dark:text-emerald-200">
			<span>
				Project <strong class="font-mono">{lastAdmitted.project}</strong> provisioned (revision #{lastAdmitted.admitted.revision}, API keys generated).
			</span>
			<a
				href={`${base}/projects/${encodeURIComponent(lastAdmitted.project)}`}
				class="inline-flex items-center gap-1 font-semibold underline"
			>
				Open project workspace <ArrowRight class="size-3.5" />
			</a>
		</div>
	{/if}

	{#if showCreate}
		<section class="rounded-2xl border border-slate-200 bg-white p-5 shadow-sm dark:border-zinc-800 dark:bg-zinc-900">
			<h2 class="mb-1 text-base font-semibold">Create a new Backend Platform project</h2>
			<p class="mb-4 text-xs text-slate-500 dark:text-zinc-400">
				Declares infrastructure resources, generates default <code class="font-mono">anon</code> and <code class="font-mono">service_role</code> keys, and initializes storage buckets.
			</p>
			<DesiredEditor onSubmit={handleCreate} submitLabel="Create project" />
		</section>
	{/if}

	{#if loadError}
		<div role="alert" class="rounded-xl border border-rose-300 bg-rose-50 px-4 py-3 text-sm text-rose-800 dark:border-rose-900 dark:bg-rose-950/60 dark:text-rose-200">
			{loadError}
		</div>
	{/if}

	{#if loading && projects.length === 0}
		<div class="rounded-2xl border border-slate-200 bg-white p-8 text-center text-sm text-slate-500 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400">
			Loading projects…
		</div>
	{:else if projects.length === 0}
		<div class="rounded-2xl border border-dashed border-slate-300 bg-white p-12 text-center dark:border-zinc-700 dark:bg-zinc-900/60">
			<p class="text-base font-semibold">No projects yet</p>
			<p class="mt-1 text-sm text-slate-500 dark:text-zinc-400">
				Create your first project to start building tables, authenticating users, uploading files, and streaming realtime events.
			</p>
			<button
				type="button"
				onclick={() => (showCreate = true)}
				class="mt-4 inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-4 py-2 text-sm font-medium text-white hover:bg-emerald-500"
			>
				<Plus class="size-4" /> Create first project
			</button>
		</div>
	{:else}
		<div class="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
			{#each projects as proj (proj.project)}
				{@const derived = deriveProjectStatus(proj)}
				{@const ov = overviews[proj.project]}
				{@const root = `${base}/projects/${encodeURIComponent(proj.project)}`}
				<div class="flex flex-col justify-between rounded-2xl border border-slate-200 bg-white p-5 shadow-xs transition-colors hover:border-emerald-500/60 dark:border-zinc-800 dark:bg-zinc-900">
					<div>
						<div class="flex items-start justify-between gap-2">
							<a href={root} class="group">
								<h2 class="font-mono text-lg font-semibold group-hover:text-emerald-600 dark:group-hover:text-emerald-400">
									{proj.project}
								</h2>
								<p class="text-xs text-slate-500 dark:text-zinc-400">
									Rev #{proj.desired_revision} · {formatRelativeTime(proj.updated_at)}
								</p>
							</a>
							<StatusBadge value={derived} />
						</div>

						<div class="mt-4 grid grid-cols-2 gap-2 text-xs">
							<div class="rounded-lg bg-slate-50 px-3 py-2 dark:bg-zinc-950">
								<p class="text-slate-500 dark:text-zinc-400">Tables / Rows</p>
								<p class="mt-0.5 font-mono text-sm font-semibold">
									{ov ? `${ov.tables_count} / ${ov.records_count}` : '—'}
								</p>
							</div>
							<div class="rounded-lg bg-slate-50 px-3 py-2 dark:bg-zinc-950">
								<p class="text-slate-500 dark:text-zinc-400">Auth Users</p>
								<p class="mt-0.5 font-mono text-sm font-semibold">{ov ? ov.users_count : '—'}</p>
							</div>
							<div class="rounded-lg bg-slate-50 px-3 py-2 dark:bg-zinc-950">
								<p class="text-slate-500 dark:text-zinc-400">Buckets / Files</p>
								<p class="mt-0.5 font-mono text-sm font-semibold">
									{ov ? `${ov.buckets_count} / ${ov.files_count}` : '—'}
								</p>
							</div>
							<div class="rounded-lg bg-slate-50 px-3 py-2 dark:bg-zinc-950">
								<p class="text-slate-500 dark:text-zinc-400">API Req (24h)</p>
								<p class="mt-0.5 font-mono text-sm font-semibold">{ov ? ov.requests_24h : '—'}</p>
							</div>
						</div>
					</div>

					<div class="mt-4 flex flex-wrap items-center justify-between gap-2 border-t border-slate-100 pt-3 dark:border-zinc-800">
						<div class="flex items-center gap-1">
							<a href={`${root}/tables`} title="Table Editor" class="rounded-md p-1.5 text-slate-500 hover:bg-slate-100 hover:text-slate-900 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100">
								<Table2 class="size-4" />
							</a>
							<a href={`${root}/sql`} title="SQL Editor" class="rounded-md p-1.5 text-slate-500 hover:bg-slate-100 hover:text-slate-900 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100">
								<Code class="size-4" />
							</a>
							<a href={`${root}/auth`} title="Authentication" class="rounded-md p-1.5 text-slate-500 hover:bg-slate-100 hover:text-slate-900 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100">
								<Users class="size-4" />
							</a>
							<a href={`${root}/storage`} title="Storage" class="rounded-md p-1.5 text-slate-500 hover:bg-slate-100 hover:text-slate-900 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100">
								<HardDrive class="size-4" />
							</a>
						</div>
						<a
							href={root}
							class="inline-flex items-center gap-1 text-xs font-semibold text-emerald-700 hover:underline dark:text-emerald-400"
						>
							Open Studio <ArrowRight class="size-3.5" />
						</a>
					</div>
				</div>
			{/each}
		</div>
	{/if}

	<div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
		<div class="rounded-xl border border-slate-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
			<p class="text-xs font-medium text-slate-500 dark:text-zinc-400">Pending ops</p>
			<p class="mt-1 font-mono text-xl font-semibold">{counts.pending}</p>
		</div>
		<div class="rounded-xl border border-slate-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
			<p class="text-xs font-medium text-slate-500 dark:text-zinc-400">Running ops</p>
			<p class="mt-1 font-mono text-xl font-semibold text-amber-600 dark:text-amber-400">{counts.running}</p>
		</div>
		<div class="rounded-xl border border-slate-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
			<p class="text-xs font-medium text-slate-500 dark:text-zinc-400">Succeeded ops</p>
			<p class="mt-1 font-mono text-xl font-semibold text-emerald-600 dark:text-emerald-400">{counts.succeeded}</p>
		</div>
		<div class="rounded-xl border border-slate-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
			<p class="text-xs font-medium text-slate-500 dark:text-zinc-400">Partial ops</p>
			<p class="mt-1 font-mono text-xl font-semibold {counts.partial > 0 ? 'text-rose-600 dark:text-rose-400' : ''}">
				{counts.partial}
			</p>
		</div>
	</div>
</div>
