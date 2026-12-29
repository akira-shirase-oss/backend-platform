<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { page } from '$app/state';
	import Plus from '@lucide/svelte/icons/plus';
	import Radio from '@lucide/svelte/icons/radio';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import Send from '@lucide/svelte/icons/send';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import {
		createWebhook,
		deleteWebhook,
		listWebhookDeliveries,
		listWebhooks,
		subscribeAdminRealtime,
		toggleWebhook,
		triggerTestWebhook,
		type RealtimeEvent,
		type Webhook,
		type WebhookDelivery,
	} from '../../../../lib/baas.ts';
	import { formatRelativeTime } from '../../../../lib/domain.ts';
	import { consoleSession } from '../../../../lib/session.svelte.ts';

	const projectId = $derived(page.params.id ?? '');

	let connected = $state(false);
	let topicFilter = $state('*');
	let events = $state<RealtimeEvent[]>([]);
	let streamError = $state<string | null>(null);
	let unsubscribe: (() => void) | null = null;

	let webhooks = $state<Webhook[]>([]);
	let deliveries = $state<WebhookDelivery[]>([]);
	let error = $state<string | null>(null);

	let hookName = $state('');
	let hookUrl = $state('');
	let hookEvents = $state('*');
	let createdSecret = $state<string | null>(null);

	function connectStream() {
		unsubscribe?.();
		connected = false;
		streamError = null;
		const token = consoleSession.token;
		if (!token || !projectId) return;
		unsubscribe = subscribeAdminRealtime(token, projectId, topicFilter, {
			onConnected: () => {
				connected = true;
			},
			onEvent: (ev) => {
				events = [ev, ...events].slice(0, 50);
			},
			onError: (msg) => {
				connected = false;
				streamError = msg;
			},
		});
	}

	async function loadWebhooks() {
		const token = consoleSession.token;
		if (!token || !projectId) return;
		error = null;
		try {
			const [w, d] = await Promise.all([
				listWebhooks(token, projectId),
				listWebhookDeliveries(token, projectId),
			]);
			webhooks = w;
			deliveries = d;
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		}
	}

	onMount(() => {
		connectStream();
		void loadWebhooks();
	});

	onDestroy(() => {
		unsubscribe?.();
	});

	async function handleCreateWebhook(event: SubmitEvent) {
		event.preventDefault();
		const token = consoleSession.token;
		if (!token) return;
		error = null;
		try {
			const evList = hookEvents
				.split(',')
				.map((s) => s.trim())
				.filter(Boolean);
			const res = await createWebhook(token, projectId, {
				name: hookName.trim(),
				url: hookUrl.trim(),
				events: evList.length > 0 ? evList : ['*'],
			});
			createdSecret = res.signing_secret;
			hookName = '';
			hookUrl = '';
			await loadWebhooks();
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		}
	}

	async function handleSendTest() {
		const token = consoleSession.token;
		if (!token) return;
		await triggerTestWebhook(token, projectId);
		setTimeout(() => void loadWebhooks(), 600);
	}

	async function handleToggle(w: Webhook) {
		const token = consoleSession.token;
		if (!token) return;
		await toggleWebhook(token, projectId, w.id, !w.enabled);
		await loadWebhooks();
	}

	async function handleDelete(w: Webhook) {
		const token = consoleSession.token;
		if (!token) return;
		await deleteWebhook(token, projectId, w.id);
		await loadWebhooks();
	}
</script>

<div class="space-y-6">
	<div class="flex flex-wrap items-center justify-between gap-3">
		<div>
			<h1 class="text-2xl font-semibold tracking-tight">Realtime & Webhooks</h1>
			<p class="mt-0.5 text-sm text-slate-500 dark:text-zinc-400">
				Live Server-Sent Events stream across tables, auth, and storage — plus HMAC-signed outbound webhooks delivered by <code class="font-mono">platform-worker</code>.
			</p>
		</div>
		<button
			type="button"
			onclick={() => void handleSendTest()}
			class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-emerald-500"
		>
			<Send class="size-3.5" /> Emit Test Event
		</button>
	</div>

	{#if error}
		<div role="alert" class="rounded-xl border border-rose-300 bg-rose-50 px-4 py-3 text-sm text-rose-800 dark:border-rose-900 dark:bg-rose-950/60 dark:text-rose-200">
			{error}
		</div>
	{/if}

	<section class="overflow-hidden rounded-2xl border border-slate-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
		<div class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200 px-4 py-3 dark:border-zinc-800">
			<div class="flex items-center gap-2">
				<Radio class="size-4 {connected ? 'text-emerald-500' : 'text-slate-400'}" />
				<h2 class="text-sm font-semibold">Live SSE Stream</h2>
				<span class="rounded-full px-2 py-0.5 font-mono text-[11px] {connected ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300' : 'bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300'}">
					{connected ? 'connected' : 'connecting…'}
				</span>
			</div>
			<div class="flex items-center gap-2">
				<select
					bind:value={topicFilter}
					onchange={connectStream}
					class="rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950"
				>
					<option value="*">All topics (*)</option>
					<option value="db.*">Database (db.*)</option>
					<option value="auth.*">Auth (auth.*)</option>
					<option value="storage.*">Storage (storage.*)</option>
				</select>
				<button type="button" onclick={() => (events = [])} class="text-xs text-slate-500 hover:underline">Clear</button>
			</div>
		</div>

		{#if streamError}
			<p class="p-4 text-xs text-rose-600">{streamError}</p>
		{/if}

		{#if events.length === 0}
			<p class="p-6 text-center text-xs text-slate-500 dark:text-zinc-400">
				Listening on <code class="font-mono">/v1/projects/{projectId}/realtime?topic={topicFilter}</code>. Click <strong>Emit Test Event</strong> or mutate any row/user/file to see events appear here live.
			</p>
		{:else}
			<div class="max-h-72 divide-y divide-slate-200 overflow-y-auto font-mono text-xs dark:divide-zinc-800">
				{#each events as ev (ev.id)}
					<div class="space-y-1 px-4 py-2.5">
						<div class="flex items-center justify-between">
							<span class="font-semibold text-emerald-700 dark:text-emerald-400">{ev.topic}.{ev.action}</span>
							<span class="text-[11px] text-slate-400">{formatRelativeTime(ev.at)}</span>
						</div>
						<pre class="overflow-x-auto rounded bg-slate-50 p-2 text-[11px] dark:bg-zinc-950">{JSON.stringify(ev.payload)}</pre>
					</div>
				{/each}
			</div>
		{/if}
	</section>

	<section class="space-y-4 rounded-2xl border border-slate-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900">
		<div class="flex items-center justify-between">
			<h2 class="text-base font-semibold">Outbound Webhooks ({webhooks.length})</h2>
			<button type="button" onclick={() => void loadWebhooks()} class="inline-flex items-center gap-1 text-xs text-slate-500 hover:text-slate-900 dark:hover:text-zinc-100">
				<RefreshCw class="size-3.5" /> Refresh
			</button>
		</div>

		{#if createdSecret}
			<div class="rounded-xl border border-emerald-300 bg-emerald-50 p-3 text-xs dark:border-emerald-800 dark:bg-emerald-950/50">
				<p class="font-semibold">Webhook HMAC Signing Secret (copy now — verify <code class="font-mono">X-BP-Signature</code>):</p>
				<code class="mt-1 block font-mono">{createdSecret}</code>
			</div>
		{/if}

		<form onsubmit={handleCreateWebhook} class="grid gap-3 sm:grid-cols-4">
			<input type="text" required bind:value={hookName} placeholder="Name (e.g. billing-sync)" class="rounded-lg border border-slate-300 bg-white px-3 py-2 text-xs dark:border-zinc-700 dark:bg-zinc-950" />
			<input type="url" required bind:value={hookUrl} placeholder="https://example.com/webhooks" class="rounded-lg border border-slate-300 bg-white px-3 py-2 font-mono text-xs sm:col-span-2 dark:border-zinc-700 dark:bg-zinc-950" />
			<div class="flex gap-2">
				<input type="text" bind:value={hookEvents} placeholder="db.*, auth.*" class="w-full rounded-lg border border-slate-300 bg-white px-2.5 py-2 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950" />
				<button type="submit" class="inline-flex shrink-0 items-center gap-1 rounded-lg bg-slate-900 px-3 py-2 text-xs font-medium text-white dark:bg-zinc-100 dark:text-zinc-950">
					<Plus class="size-3.5" /> Add
				</button>
			</div>
		</form>

		{#if webhooks.length > 0}
			<div class="divide-y divide-slate-200 text-xs dark:divide-zinc-800">
				{#each webhooks as w (w.id)}
					<div class="flex flex-wrap items-center justify-between gap-2 py-2.5">
						<div>
							<p class="font-medium">{w.name} <span class="ml-1 font-mono text-[11px] text-slate-400">({w.events.join(', ')})</span></p>
							<p class="font-mono text-[11px] text-slate-500">{w.url}</p>
						</div>
						<div class="flex items-center gap-2">
							<button type="button" onclick={() => void handleToggle(w)} class="rounded-md border border-slate-200 px-2 py-1 text-[11px] dark:border-zinc-700">
								{w.enabled ? 'Enabled' : 'Paused'}
							</button>
							<button type="button" onclick={() => void handleDelete(w)} class="rounded p-1 text-rose-500 hover:bg-rose-50 dark:hover:bg-rose-950/50">
								<Trash2 class="size-3.5" />
							</button>
						</div>
					</div>
				{/each}
			</div>
		{/if}
	</section>

	<section class="overflow-hidden rounded-2xl border border-slate-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
		<div class="border-b border-slate-200 px-4 py-3 dark:border-zinc-800">
			<h2 class="text-sm font-semibold">Recent Deliveries ({deliveries.length})</h2>
		</div>
		{#if deliveries.length === 0}
			<p class="p-6 text-center text-xs text-slate-500">No webhook deliveries queued yet.</p>
		{:else}
			<div class="overflow-x-auto">
				<table class="w-full text-left text-xs">
					<thead class="border-b border-slate-200 bg-slate-50 text-slate-500 uppercase dark:border-zinc-800 dark:bg-zinc-950/60 dark:text-zinc-400">
						<tr>
							<th class="px-4 py-2">Event</th>
							<th class="px-4 py-2">Status</th>
							<th class="px-4 py-2">HTTP</th>
							<th class="px-4 py-2">Attempts</th>
							<th class="px-4 py-2">Error</th>
							<th class="px-4 py-2">Time</th>
						</tr>
					</thead>
					<tbody class="divide-y divide-slate-200 font-mono dark:divide-zinc-800">
						{#each deliveries as d (d.id)}
							<tr>
								<td class="px-4 py-2">{d.event_type}</td>
								<td class="px-4 py-2">
									<span class="rounded px-1.5 py-0.5 text-[11px] {d.status === 'delivered' ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300' : d.status === 'failed' ? 'bg-rose-100 text-rose-800 dark:bg-rose-950 dark:text-rose-300' : 'bg-amber-100 text-amber-800 dark:bg-amber-950 dark:text-amber-300'}">
										{d.status}
									</span>
								</td>
								<td class="px-4 py-2">{d.response_status ?? '—'}</td>
								<td class="px-4 py-2">{d.attempts}</td>
								<td class="max-w-xs truncate px-4 py-2 text-rose-500">{d.last_error ?? '—'}</td>
								<td class="px-4 py-2 text-slate-500">{formatRelativeTime(d.created_at)}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</section>
</div>
