<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import Play from '@lucide/svelte/icons/play';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import { listRequestLogs, type RequestLog } from '../../../../lib/baas.ts';
	import { formatRelativeTime } from '../../../../lib/domain.ts';
	import { consoleSession } from '../../../../lib/session.svelte.ts';

	const projectId = $derived(page.params.id ?? '');

	let logs = $state<RequestLog[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);

	// Interactive API Playground state
	let method = $state('GET');
	let path = $state('/tables');
	let apiKey = $state('');
	let userJwt = $state('');
	let bodyText = $state('');
	let sending = $state(false);
	let respStatus = $state<number | null>(null);
	let respMs = $state<number | null>(null);
	let respBody = $state<string | null>(null);

	async function loadLogs() {
		const token = consoleSession.token;
		if (!token || !projectId) return;
		loading = true;
		error = null;
		try {
			logs = await listRequestLogs(token, projectId, 100);
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		} finally {
			loading = false;
		}
	}

	onMount(() => {
		void loadLogs();
	});

	async function sendTestRequest(event: SubmitEvent) {
		event.preventDefault();
		if (!apiKey.trim()) {
			error = 'Paste a project anon or service_role API key (generate one on Overview & Keys).';
			return;
		}
		error = null;
		sending = true;
		const started = performance.now();
		try {
			const cleanPath = path.startsWith('/') ? path : `/${path}`;
			const headers: Record<string, string> = { 'X-API-Key': apiKey.trim() };
			if (userJwt.trim()) headers.Authorization = `Bearer ${userJwt.trim()}`;
			const init: RequestInit = { method, headers };
			if (method !== 'GET' && method !== 'DELETE' && bodyText.trim()) {
				headers['Content-Type'] = 'application/json';
				init.body = bodyText;
			}
			const resp = await fetch(`/api/v1/${encodeURIComponent(projectId)}${cleanPath}`, init);
			respStatus = resp.status;
			respMs = Math.round(performance.now() - started);
			const raw = await resp.text();
			try {
				respBody = raw ? JSON.stringify(JSON.parse(raw), null, 2) : '(empty 204 response)';
			} catch {
				respBody = raw;
			}
			await loadLogs();
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		} finally {
			sending = false;
		}
	}
</script>

<div class="space-y-6">
	<div>
		<h1 class="text-2xl font-semibold tracking-tight">API Explorer & Request Logs</h1>
		<p class="mt-0.5 text-sm text-slate-500 dark:text-zinc-400">
			Send live requests to <code class="font-mono">/api/v1/{projectId}/*</code> and inspect the append-only request log.
		</p>
	</div>

	{#if error}
		<div role="alert" class="rounded-xl border border-rose-300 bg-rose-50 px-4 py-3 text-sm text-rose-800 dark:border-rose-900 dark:bg-rose-950/60 dark:text-rose-200">
			{error}
		</div>
	{/if}

	<form onsubmit={sendTestRequest} class="space-y-3 rounded-2xl border border-slate-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900">
		<h2 class="text-sm font-semibold">Live API Playground</h2>
		<div class="flex flex-wrap gap-2">
			<select bind:value={method} class="rounded-lg border border-slate-300 bg-white px-2.5 py-2 font-mono text-xs font-semibold dark:border-zinc-700 dark:bg-zinc-950">
				<option value="GET">GET</option>
				<option value="POST">POST</option>
				<option value="PATCH">PATCH</option>
				<option value="DELETE">DELETE</option>
			</select>
			<div class="flex min-w-64 flex-1 items-center rounded-lg border border-slate-300 bg-white px-2.5 dark:border-zinc-700 dark:bg-zinc-950">
				<span class="font-mono text-xs text-slate-400">/api/v1/{projectId}</span>
				<input type="text" bind:value={path} class="w-full bg-transparent py-2 font-mono text-xs outline-none" />
			</div>
			<button type="submit" disabled={sending} class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-4 py-2 text-xs font-medium text-white hover:bg-emerald-500 disabled:opacity-50">
				<Play class="size-3.5" /> {sending ? 'Sending…' : 'Send'}
			</button>
		</div>

		<div class="grid gap-3 sm:grid-cols-2">
			<input type="password" bind:value={apiKey} placeholder="X-API-Key (bp_anon_… or bp_srv_…)" class="rounded-lg border border-slate-300 bg-white px-3 py-2 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950" />
			<input type="password" bind:value={userJwt} placeholder="Optional End-User JWT (Bearer token)" class="rounded-lg border border-slate-300 bg-white px-3 py-2 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950" />
		</div>

		{#if method === 'POST' || method === 'PATCH'}
			<textarea bind:value={bodyText} rows={4} placeholder={'{"email":"alice@example.com","password":"password123"}'} class="w-full rounded-lg border border-slate-300 bg-slate-950 p-3 font-mono text-xs text-emerald-300 dark:border-zinc-700"></textarea>
		{/if}

		{#if respStatus !== null}
			<div class="space-y-1.5 pt-2">
				<div class="flex items-center gap-3 text-xs">
					<span class="rounded px-2 py-0.5 font-mono font-semibold {respStatus < 400 ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300' : 'bg-rose-100 text-rose-800 dark:bg-rose-950 dark:text-rose-300'}">
						HTTP {respStatus}
					</span>
					<span class="font-mono text-slate-500">{respMs} ms</span>
				</div>
				<pre class="max-h-64 overflow-auto rounded-xl bg-slate-950 p-3 font-mono text-xs text-slate-100">{respBody}</pre>
			</div>
		{/if}
	</form>

	<section class="overflow-hidden rounded-2xl border border-slate-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
		<div class="flex items-center justify-between border-b border-slate-200 px-4 py-3 dark:border-zinc-800">
			<h2 class="text-sm font-semibold">Append-Only Request Logs ({logs.length})</h2>
			<button type="button" onclick={() => void loadLogs()} class="inline-flex items-center gap-1 text-xs text-slate-500 hover:text-slate-900 dark:hover:text-zinc-100">
				<RefreshCw class="size-3.5" /> Refresh
			</button>
		</div>

		{#if loading && logs.length === 0}
			<p class="p-6 text-xs text-slate-500">Loading logs…</p>
		{:else if logs.length === 0}
			<p class="p-8 text-center text-xs text-slate-500">No app API requests logged yet. Send a test request above or connect the SDK.</p>
		{:else}
			<div class="overflow-x-auto">
				<table class="w-full text-left text-xs">
					<thead class="border-b border-slate-200 bg-slate-50 text-slate-500 uppercase dark:border-zinc-800 dark:bg-zinc-950/60 dark:text-zinc-400">
						<tr>
							<th class="px-4 py-2">Method</th>
							<th class="px-4 py-2">Path</th>
							<th class="px-4 py-2">Status</th>
							<th class="px-4 py-2">Role</th>
							<th class="px-4 py-2">Latency</th>
							<th class="px-4 py-2">Time</th>
						</tr>
					</thead>
					<tbody class="divide-y divide-slate-200 font-mono dark:divide-zinc-800">
						{#each logs as log (log.id)}
							<tr>
								<td class="px-4 py-2 font-semibold">{log.method}</td>
								<td class="max-w-md truncate px-4 py-2">{log.path}</td>
								<td class="px-4 py-2">
									<span class="rounded px-1.5 py-0.5 text-[11px] {log.status < 400 ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300' : 'bg-rose-100 text-rose-800 dark:bg-rose-950 dark:text-rose-300'}">
										{log.status}
									</span>
								</td>
								<td class="px-4 py-2 text-slate-500">{log.auth_role}</td>
								<td class="px-4 py-2 text-slate-500">{log.latency_ms} ms</td>
								<td class="px-4 py-2 text-slate-500">{formatRelativeTime(log.at)}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</section>
</div>
