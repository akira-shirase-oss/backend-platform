<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	const base = '/console';
	import Check from '@lucide/svelte/icons/check';
	import Copy from '@lucide/svelte/icons/copy';
	import KeyRound from '@lucide/svelte/icons/key-round';
	import Plus from '@lucide/svelte/icons/plus';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import {
		buildSdkQuickstart,
		createApiKey,
		formatBytes,
		getProjectOverview,
		listApiKeys,
		revokeApiKey,
		type ApiKeyRole,
		type ApiKeyView,
		type CreatedApiKey,
		type ProjectOverview,
	} from '../../../lib/baas.ts';
	import { formatRelativeTime } from '../../../lib/domain.ts';
	import { consoleSession } from '../../../lib/session.svelte.ts';

	const projectId = $derived(page.params.id ?? '');

	let overview = $state<ProjectOverview | null>(null);
	let keys = $state<ApiKeyView[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);

	let newKeyName = $state('');
	let newKeyRole = $state<ApiKeyRole>('anon');
	let creatingKey = $state(false);
	let revealedKey = $state<CreatedApiKey | null>(null);
	let copiedTag = $state<string | null>(null);

	const origin = $derived(typeof window !== 'undefined' ? window.location.origin : 'http://127.0.0.1:61400');
	const apiBase = $derived(`${origin}/api/v1/${projectId}`);
	const sdkSnippet = $derived(buildSdkQuickstart(origin, projectId, 'todos'));

	async function load() {
		const token = consoleSession.token;
		if (!token || !projectId) return;
		loading = true;
		error = null;
		try {
			const [ov, keyList] = await Promise.all([
				getProjectOverview(token, projectId),
				listApiKeys(token, projectId),
			]);
			overview = ov;
			keys = keyList;
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		} finally {
			loading = false;
		}
	}

	onMount(() => {
		void load();
	});

	async function handleCreateKey(event: SubmitEvent) {
		event.preventDefault();
		const token = consoleSession.token;
		if (!token || !newKeyName.trim()) return;
		creatingKey = true;
		error = null;
		try {
			revealedKey = await createApiKey(token, projectId, {
				name: newKeyName.trim(),
				role: newKeyRole,
			});
			newKeyName = '';
			await load();
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		} finally {
			creatingKey = false;
		}
	}

	async function handleRevoke(keyId: string) {
		const token = consoleSession.token;
		if (!token) return;
		try {
			await revokeApiKey(token, projectId, keyId);
			await load();
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		}
	}

	async function copyText(tag: string, text: string) {
		try {
			await navigator.clipboard.writeText(text);
			copiedTag = tag;
			setTimeout(() => {
				if (copiedTag === tag) copiedTag = null;
			}, 1800);
		} catch {
			// clipboard unavailable in non-secure contexts
		}
	}
</script>

<div class="space-y-6">
	<div class="flex flex-wrap items-center justify-between gap-4">
		<div>
			<h1 class="font-mono text-2xl font-semibold tracking-tight">{projectId}</h1>
			<p class="mt-0.5 text-sm text-slate-500 dark:text-zinc-400">
				Project overview, API keys, and connection quickstart.
			</p>
		</div>
		<button
			type="button"
			onclick={() => void load()}
			class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs font-medium hover:bg-slate-50 dark:border-zinc-800 dark:bg-zinc-900 dark:hover:bg-zinc-800"
		>
			<RefreshCw class="size-3.5" /> Refresh
		</button>
	</div>

	{#if error}
		<div role="alert" class="rounded-xl border border-rose-300 bg-rose-50 px-4 py-3 text-sm text-rose-800 dark:border-rose-900 dark:bg-rose-950/60 dark:text-rose-200">
			{error}
		</div>
	{/if}

	{#if loading && !overview}
		<p class="text-sm text-slate-500">Loading project overview…</p>
	{:else if overview}
		<div class="grid grid-cols-2 gap-3 lg:grid-cols-4">
			<a href={`${base}/projects/${encodeURIComponent(projectId)}/tables`} class="rounded-xl border border-slate-200 bg-white p-4 hover:border-emerald-500/60 dark:border-zinc-800 dark:bg-zinc-900">
				<p class="text-xs font-medium text-slate-500 dark:text-zinc-400">Database Tables</p>
				<p class="mt-1 font-mono text-2xl font-semibold">{overview.tables_count}</p>
				<p class="mt-1 text-xs text-slate-500 dark:text-zinc-400">{overview.records_count} total rows</p>
			</a>
			<a href={`${base}/projects/${encodeURIComponent(projectId)}/auth`} class="rounded-xl border border-slate-200 bg-white p-4 hover:border-emerald-500/60 dark:border-zinc-800 dark:bg-zinc-900">
				<p class="text-xs font-medium text-slate-500 dark:text-zinc-400">Auth Users</p>
				<p class="mt-1 font-mono text-2xl font-semibold">{overview.users_count}</p>
				<p class="mt-1 text-xs text-slate-500 dark:text-zinc-400">
					Signups {overview.settings.allow_signup ? 'enabled' : 'disabled'}
				</p>
			</a>
			<a href={`${base}/projects/${encodeURIComponent(projectId)}/storage`} class="rounded-xl border border-slate-200 bg-white p-4 hover:border-emerald-500/60 dark:border-zinc-800 dark:bg-zinc-900">
				<p class="text-xs font-medium text-slate-500 dark:text-zinc-400">Storage</p>
				<p class="mt-1 font-mono text-2xl font-semibold">{overview.files_count} files</p>
				<p class="mt-1 text-xs text-slate-500 dark:text-zinc-400">
					{overview.buckets_count} buckets · {formatBytes(overview.storage_bytes)}
				</p>
			</a>
			<a href={`${base}/projects/${encodeURIComponent(projectId)}/logs`} class="rounded-xl border border-slate-200 bg-white p-4 hover:border-emerald-500/60 dark:border-zinc-800 dark:bg-zinc-900">
				<p class="text-xs font-medium text-slate-500 dark:text-zinc-400">API Traffic (24h)</p>
				<p class="mt-1 font-mono text-2xl font-semibold">{overview.requests_24h}</p>
				<p class="mt-1 text-xs text-slate-500 dark:text-zinc-400">{overview.webhooks_count} webhooks active</p>
			</a>
		</div>
	{/if}

	<section class="rounded-2xl border border-slate-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900">
		<div class="flex flex-wrap items-center justify-between gap-2">
			<div>
				<h2 class="flex items-center gap-2 text-base font-semibold">
					<KeyRound class="size-4 text-emerald-600 dark:text-emerald-400" />
					Project API Keys & Endpoint
				</h2>
				<p class="mt-0.5 text-xs text-slate-500 dark:text-zinc-400">
					Use <code class="font-mono">anon</code> keys in browser apps (enforces table RLS rules) and <code class="font-mono">service_role</code> keys only on trusted backends.
				</p>
			</div>
		</div>

		<div class="mt-4 flex flex-wrap items-center gap-2 rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 dark:border-zinc-800 dark:bg-zinc-950">
			<span class="text-xs font-medium text-slate-500 dark:text-zinc-400">API Base URL</span>
			<code class="flex-1 truncate font-mono text-xs text-slate-900 dark:text-zinc-100">{apiBase}</code>
			<button
				type="button"
				onclick={() => void copyText('url', apiBase)}
				class="inline-flex items-center gap-1 rounded-md border border-slate-200 bg-white px-2 py-1 text-xs font-medium hover:bg-slate-100 dark:border-zinc-700 dark:bg-zinc-900"
			>
				{#if copiedTag === 'url'}<Check class="size-3.5 text-emerald-600" /> Copied{:else}<Copy class="size-3.5" /> Copy{/if}
			</button>
		</div>

		{#if revealedKey}
			<div class="mt-4 rounded-xl border border-emerald-300 bg-emerald-50 p-4 dark:border-emerald-800 dark:bg-emerald-950/50">
				<p class="text-xs font-semibold text-emerald-900 dark:text-emerald-200">
					New {revealedKey.key.role} key created — copy it now (shown only once):
				</p>
				<div class="mt-2 flex items-center gap-2">
					<code class="flex-1 overflow-x-auto rounded bg-white px-2.5 py-1.5 font-mono text-xs text-slate-900 dark:bg-zinc-950 dark:text-emerald-300">
						{revealedKey.secret_key}
					</code>
					<button
						type="button"
						onclick={() => void copyText('newkey', revealedKey?.secret_key ?? '')}
						class="inline-flex items-center gap-1 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-emerald-500"
					>
						{#if copiedTag === 'newkey'}<Check class="size-3.5" /> Copied{:else}<Copy class="size-3.5" /> Copy{/if}
					</button>
				</div>
			</div>
		{/if}

		<form onsubmit={handleCreateKey} class="mt-4 flex flex-wrap items-end gap-3">
			<div class="min-w-48 flex-1">
				<label for="key-name" class="mb-1 block text-xs font-medium text-slate-600 dark:text-zinc-400">
					Key label
				</label>
				<input
					id="key-name"
					type="text"
					bind:value={newKeyName}
					placeholder="frontend-web or ci-backend"
					class="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm dark:border-zinc-700 dark:bg-zinc-950"
				/>
			</div>
			<div>
				<label for="key-role" class="mb-1 block text-xs font-medium text-slate-600 dark:text-zinc-400">
					Role
				</label>
				<select
					id="key-role"
					bind:value={newKeyRole}
					class="rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm dark:border-zinc-700 dark:bg-zinc-950"
				>
					<option value="anon">anon (publishable · RLS enforced)</option>
					<option value="service_role">service_role (secret · bypasses RLS)</option>
				</select>
			</div>
			<button
				type="submit"
				disabled={creatingKey || !newKeyName.trim()}
				class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3.5 py-2 text-sm font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-zinc-100 dark:text-zinc-950"
			>
				<Plus class="size-4" /> Generate Key
			</button>
		</form>

		<div class="mt-4 overflow-x-auto">
			<table class="w-full text-left text-xs">
				<thead class="border-y border-slate-200 bg-slate-50 text-slate-500 uppercase dark:border-zinc-800 dark:bg-zinc-950/60 dark:text-zinc-400">
					<tr>
						<th class="px-3 py-2">Name</th>
						<th class="px-3 py-2">Role</th>
						<th class="px-3 py-2">Prefix</th>
						<th class="px-3 py-2">Last Used</th>
						<th class="px-3 py-2">Status</th>
						<th class="px-3 py-2 text-right">Action</th>
					</tr>
				</thead>
				<tbody class="divide-y divide-slate-200 dark:divide-zinc-800">
					{#each keys as key (key.id)}
						<tr>
							<td class="px-3 py-2.5 font-medium">{key.name}</td>
							<td class="px-3 py-2.5">
								<span class="rounded-md px-2 py-0.5 font-mono text-[11px] {key.role === 'service_role' ? 'bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300' : 'bg-sky-100 text-sky-800 dark:bg-sky-950 dark:text-sky-300'}">
									{key.role}
								</span>
							</td>
							<td class="px-3 py-2.5 font-mono text-slate-600 dark:text-zinc-400">{key.key_prefix}…</td>
							<td class="px-3 py-2.5 text-slate-500 dark:text-zinc-400">
								{key.last_used_at ? formatRelativeTime(key.last_used_at) : 'never'}
							</td>
							<td class="px-3 py-2.5">
								{#if key.revoked_at}
									<span class="text-rose-600 dark:text-rose-400">revoked</span>
								{:else}
									<span class="text-emerald-600 dark:text-emerald-400">active</span>
								{/if}
							</td>
							<td class="px-3 py-2.5 text-right">
								{#if !key.revoked_at}
									<button
										type="button"
										onclick={() => void handleRevoke(key.id)}
										class="inline-flex items-center gap-1 rounded px-2 py-1 text-rose-600 hover:bg-rose-50 dark:text-rose-400 dark:hover:bg-rose-950/50"
									>
										<Trash2 class="size-3.5" /> Revoke
									</button>
								{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	</section>

	<section class="rounded-2xl border border-slate-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900">
		<div class="flex items-center justify-between gap-2">
			<h2 class="text-base font-semibold">TypeScript SDK Quickstart</h2>
			<button
				type="button"
				onclick={() => void copyText('sdk', sdkSnippet)}
				class="inline-flex items-center gap-1 rounded-md border border-slate-200 px-2.5 py-1 text-xs font-medium hover:bg-slate-50 dark:border-zinc-700 dark:hover:bg-zinc-800"
			>
				{#if copiedTag === 'sdk'}<Check class="size-3.5 text-emerald-600" /> Copied{:else}<Copy class="size-3.5" /> Copy snippet{/if}
			</button>
		</div>
		<pre class="mt-3 overflow-x-auto rounded-xl bg-slate-950 p-4 font-mono text-xs leading-relaxed text-emerald-300">{sdkSnippet}</pre>
	</section>
</div>
