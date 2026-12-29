<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import Play from '@lucide/svelte/icons/play';
	import { listTables, runProjectSql, type Collection, type SqlResult } from '../../../../lib/baas.ts';
	import { consoleSession } from '../../../../lib/session.svelte.ts';

	const projectId = $derived(page.params.id ?? '');

	let tables = $state<Collection[]>([]);
	let sql = $state('SELECT id, email, name, created_at FROM auth_users ORDER BY created_at DESC LIMIT 25');
	let result = $state<SqlResult | null>(null);
	let running = $state(false);
	let error = $state<string | null>(null);

	onMount(async () => {
		const token = consoleSession.token;
		if (!token || !projectId) return;
		try {
			tables = await listTables(token, projectId);
			if (tables.length > 0) {
				sql = `SELECT * FROM ${tables[0].name} ORDER BY created_at DESC LIMIT 50`;
			}
		} catch {
			// keep default query
		}
	});

	async function execute() {
		const token = consoleSession.token;
		if (!token || !sql.trim()) return;
		running = true;
		error = null;
		try {
			result = await runProjectSql(token, projectId, sql);
		} catch (err) {
			result = null;
			error = err instanceof Error ? err.message : String(err);
		} finally {
			running = false;
		}
	}

	function handleKeydown(e: KeyboardEvent) {
		if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
			e.preventDefault();
			void execute();
		}
	}
</script>

<div class="space-y-5">
	<div>
		<h1 class="text-2xl font-semibold tracking-tight">SQL Editor</h1>
		<p class="mt-0.5 text-sm text-slate-500 dark:text-zinc-400">
			Execute real read-only PostgreSQL <code class="font-mono">SELECT</code> queries against <code class="font-mono">{projectId}</code>'s tables and <code class="font-mono">auth_users</code> (3s timeout, 200-row cap, strict tenant isolation).
		</p>
	</div>

	<div class="flex flex-wrap items-center gap-2">
		<span class="text-xs font-medium text-slate-500 dark:text-zinc-400">Quick templates:</span>
		{#each tables as t (t.id)}
			<button
				type="button"
				onclick={() => (sql = `SELECT * FROM ${t.name} ORDER BY created_at DESC LIMIT 50`)}
				class="rounded-md border border-slate-200 bg-white px-2.5 py-1 font-mono text-xs hover:border-emerald-500 dark:border-zinc-700 dark:bg-zinc-900"
			>
				SELECT * FROM {t.name}
			</button>
			<button
				type="button"
				onclick={() => (sql = `SELECT COUNT(*) AS total FROM ${t.name}`)}
				class="rounded-md border border-slate-200 bg-white px-2.5 py-1 font-mono text-xs hover:border-emerald-500 dark:border-zinc-700 dark:bg-zinc-900"
			>
				COUNT({t.name})
			</button>
		{/each}
		<button
			type="button"
			onclick={() => (sql = 'SELECT id, email, name, disabled, created_at FROM auth_users ORDER BY created_at DESC LIMIT 25')}
			class="rounded-md border border-slate-200 bg-white px-2.5 py-1 font-mono text-xs hover:border-emerald-500 dark:border-zinc-700 dark:bg-zinc-900"
		>
			auth_users
		</button>
	</div>

	<div class="overflow-hidden rounded-2xl border border-slate-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
		<textarea
			aria-label="SQL query"
			bind:value={sql}
			onkeydown={handleKeydown}
			rows={6}
			spellcheck="false"
			class="w-full resize-y bg-slate-950 p-4 font-mono text-sm text-emerald-300 outline-none"
		></textarea>
		<div class="flex items-center justify-between border-t border-slate-200 px-4 py-2.5 dark:border-zinc-800">
			<span class="text-xs text-slate-500 dark:text-zinc-400">Press ⌘/Ctrl + Enter to run</span>
			<button
				type="button"
				disabled={running}
				onclick={() => void execute()}
				class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-4 py-1.5 text-xs font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
			>
				<Play class="size-3.5" /> {running ? 'Running…' : 'Run Query'}
			</button>
		</div>
	</div>

	{#if error}
		<div role="alert" class="rounded-xl border border-rose-300 bg-rose-50 px-4 py-3 font-mono text-xs text-rose-800 dark:border-rose-900 dark:bg-rose-950/60 dark:text-rose-200">
			{error}
		</div>
	{/if}

	{#if result}
		<div class="overflow-hidden rounded-2xl border border-slate-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
			<div class="flex items-center justify-between border-b border-slate-200 px-4 py-2.5 text-xs dark:border-zinc-800">
				<span class="font-semibold">{result.row_count} {result.row_count === 1 ? 'row' : 'rows'} returned</span>
				<span class="font-mono text-slate-500">{result.duration_ms} ms</span>
			</div>
			{#if result.rows.length === 0}
				<p class="p-6 text-center text-xs text-slate-500">Query succeeded with 0 rows.</p>
			{:else}
				<div class="overflow-x-auto">
					<table class="w-full text-left text-xs">
						<thead class="border-b border-slate-200 bg-slate-50 font-mono text-[11px] text-slate-500 dark:border-zinc-800 dark:bg-zinc-950/70 dark:text-zinc-400">
							<tr>
								{#each result.columns as col (col)}
									<th class="px-3 py-2">{col}</th>
								{/each}
							</tr>
						</thead>
						<tbody class="divide-y divide-slate-200 font-mono dark:divide-zinc-800">
							{#each result.rows as row, idx (idx)}
								<tr>
									{#each result.columns as col (col)}
										<td class="max-w-sm truncate px-3 py-2">
											{row[col] === null || row[col] === undefined
												? 'NULL'
												: typeof row[col] === 'object'
													? JSON.stringify(row[col])
													: String(row[col])}
										</td>
									{/each}
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
			{/if}
		</div>
	{/if}
</div>
