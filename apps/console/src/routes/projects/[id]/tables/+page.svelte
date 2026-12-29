<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import Plus from '@lucide/svelte/icons/plus';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import Search from '@lucide/svelte/icons/search';
	import Shield from '@lucide/svelte/icons/shield';
	import Table2 from '@lucide/svelte/icons/table-2';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import {
		coerceColumnValue,
		createTable,
		deleteRow,
		deleteTable,
		insertRow,
		listRows,
		listTables,
		updateTable,
		type Collection,
		type CollectionRules,
		type ColumnDef,
		type ColumnType,
		type RecordRow,
		type RuleLevel,
	} from '../../../../lib/baas.ts';
	import { formatRelativeTime } from '../../../../lib/domain.ts';
	import { consoleSession } from '../../../../lib/session.svelte.ts';

	const projectId = $derived(page.params.id ?? '');

	let tables = $state<Collection[]>([]);
	let selectedName = $state<string | null>(null);
	let rows = $state<RecordRow[]>([]);
	let search = $state('');
	let loadingTables = $state(true);
	let loadingRows = $state(false);
	let error = $state<string | null>(null);

	// New Table modal/panel state
	let showNewTable = $state(false);
	let newTableName = $state('');
	let newColumns = $state<ColumnDef[]>([
		{ name: 'title', type: 'text', required: true, unique: false },
		{ name: 'done', type: 'boolean', required: false, unique: false },
	]);
	let newRules = $state<CollectionRules>({
		list: 'public',
		view: 'public',
		create: 'authenticated',
		update: 'owner',
		delete: 'owner',
	});

	// Insert Row form state
	let showInsertRow = $state(false);
	let rowDraft = $state<Record<string, string>>({});

	// Edit RLS Rules panel
	let showRules = $state(false);
	let editRules = $state<CollectionRules>({
		list: 'authenticated',
		view: 'authenticated',
		create: 'authenticated',
		update: 'owner',
		delete: 'owner',
	});

	const selectedTable = $derived(tables.find((t) => t.name === selectedName) ?? null);
	const colTypes: ColumnType[] = ['text', 'number', 'boolean', 'json', 'timestamp'];
	const ruleLevels: RuleLevel[] = ['public', 'authenticated', 'owner', 'service_role'];

	async function loadTables(selectAfter?: string) {
		const token = consoleSession.token;
		if (!token || !projectId) return;
		loadingTables = true;
		error = null;
		try {
			tables = await listTables(token, projectId);
			const next = selectAfter ?? (selectedName && tables.some((t) => t.name === selectedName) ? selectedName : tables[0]?.name ?? null);
			selectedName = next;
			if (next) {
				const found = tables.find((t) => t.name === next);
				if (found) editRules = { ...found.rules };
				await loadRows(next);
			} else {
				rows = [];
			}
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		} finally {
			loadingTables = false;
		}
	}

	async function loadRows(tableName: string) {
		const token = consoleSession.token;
		if (!token || !projectId) return;
		loadingRows = true;
		error = null;
		try {
			rows = await listRows(token, projectId, tableName, search);
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		} finally {
			loadingRows = false;
		}
	}

	onMount(() => {
		void loadTables();
	});

	function selectTable(t: Collection) {
		selectedName = t.name;
		editRules = { ...t.rules };
		showInsertRow = false;
		showRules = false;
		rowDraft = {};
		void loadRows(t.name);
	}

	function addColumnDraft() {
		newColumns = [...newColumns, { name: '', type: 'text', required: false, unique: false }];
	}

	function removeColumnDraft(idx: number) {
		newColumns = newColumns.filter((_, i) => i !== idx);
	}

	async function handleCreateTable(event: SubmitEvent) {
		event.preventDefault();
		const token = consoleSession.token;
		if (!token) return;
		error = null;
		try {
			const cleanedCols = newColumns
				.map((c) => ({ ...c, name: c.name.trim() }))
				.filter((c) => c.name.length > 0);
			const created = await createTable(token, projectId, {
				name: newTableName.trim(),
				columns: cleanedCols,
				rules: newRules,
			});
			newTableName = '';
			showNewTable = false;
			await loadTables(created.name);
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		}
	}

	async function handleInsertRow(event: SubmitEvent) {
		event.preventDefault();
		const token = consoleSession.token;
		if (!token || !selectedTable) return;
		error = null;
		const payload: Record<string, unknown> = {};
		for (const col of selectedTable.columns) {
			const raw = rowDraft[col.name] ?? '';
			const { value, error: cErr } = coerceColumnValue(col.type, raw);
			if (cErr) {
				error = `${col.name}: ${cErr}`;
				return;
			}
			if (value !== undefined) {
				payload[col.name] = value;
			}
		}
		try {
			await insertRow(token, projectId, selectedTable.name, payload);
			rowDraft = {};
			showInsertRow = false;
			await loadTables(selectedTable.name);
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		}
	}

	async function handleDeleteRow(id: string) {
		const token = consoleSession.token;
		if (!token || !selectedTable) return;
		try {
			await deleteRow(token, projectId, selectedTable.name, id);
			await loadTables(selectedTable.name);
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		}
	}

	async function handleSaveRules(event: SubmitEvent) {
		event.preventDefault();
		const token = consoleSession.token;
		if (!token || !selectedTable) return;
		try {
			await updateTable(token, projectId, selectedTable.name, {
				columns: selectedTable.columns,
				rules: editRules,
			});
			showRules = false;
			await loadTables(selectedTable.name);
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		}
	}

	async function handleDropTable(name: string) {
		const token = consoleSession.token;
		if (!token) return;
		try {
			await deleteTable(token, projectId, name);
			await loadTables();
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		}
	}

	function formatCell(val: unknown): string {
		if (val === null || val === undefined) return '—';
		if (typeof val === 'object') return JSON.stringify(val);
		return String(val);
	}
</script>

<div class="space-y-5">
	<div class="flex flex-wrap items-center justify-between gap-3">
		<div>
			<h1 class="text-2xl font-semibold tracking-tight">Table Editor</h1>
			<p class="mt-0.5 text-sm text-slate-500 dark:text-zinc-400">
				Typed Postgres tables with automatic REST endpoints, Row-Level Security policies, and live realtime events.
			</p>
		</div>
		<button
			type="button"
			onclick={() => (showNewTable = !showNewTable)}
			class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-emerald-500"
		>
			<Plus class="size-3.5" /> {showNewTable ? 'Close' : 'New Table'}
		</button>
	</div>

	{#if error}
		<div role="alert" class="rounded-xl border border-rose-300 bg-rose-50 px-4 py-3 text-sm text-rose-800 dark:border-rose-900 dark:bg-rose-950/60 dark:text-rose-200">
			{error}
		</div>
	{/if}

	{#if showNewTable}
		<form onsubmit={handleCreateTable} class="space-y-4 rounded-2xl border border-slate-200 bg-white p-5 shadow-xs dark:border-zinc-800 dark:bg-zinc-900">
			<h2 class="text-base font-semibold">Create Table</h2>
			<div class="max-w-sm">
				<label for="new-table-name" class="mb-1 block text-xs font-medium text-slate-600 dark:text-zinc-400">
					Table Name
				</label>
				<input
					id="new-table-name"
					type="text"
					bind:value={newTableName}
					placeholder="todos"
					class="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 font-mono text-sm dark:border-zinc-700 dark:bg-zinc-950"
				/>
			</div>

			<div class="space-y-2">
				<div class="flex items-center justify-between">
					<span class="text-xs font-semibold uppercase text-slate-500 dark:text-zinc-400">Columns</span>
					<button type="button" onclick={addColumnDraft} class="text-xs font-medium text-emerald-600 hover:underline dark:text-emerald-400">
						+ Add column
					</button>
				</div>
				{#each newColumns as col, i (i)}
					<div class="flex flex-wrap items-center gap-2">
						<input
							type="text"
							bind:value={col.name}
							placeholder="column_name"
							class="w-40 rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950"
						/>
						<select
							bind:value={col.type}
							class="rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs dark:border-zinc-700 dark:bg-zinc-950"
						>
							{#each colTypes as t (t)}
								<option value={t}>{t}</option>
							{/each}
						</select>
						<label class="inline-flex items-center gap-1 text-xs">
							<input type="checkbox" bind:checked={col.required} /> Required
						</label>
						<label class="inline-flex items-center gap-1 text-xs">
							<input type="checkbox" bind:checked={col.unique} /> Unique
						</label>
						{#if newColumns.length > 1}
							<button type="button" onclick={() => removeColumnDraft(i)} class="text-rose-500 hover:text-rose-700">
								<Trash2 class="size-3.5" />
							</button>
						{/if}
					</div>
				{/each}
			</div>

			<div class="grid gap-3 sm:grid-cols-5">
				{#each (['list', 'view', 'create', 'update', 'delete'] as const) as action (action)}
					<div>
						<label for={`rule-${action}`} class="mb-1 block text-xs font-medium capitalize text-slate-600 dark:text-zinc-400">
							RLS {action}
						</label>
						<select
							id={`rule-${action}`}
							bind:value={newRules[action]}
							class="w-full rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-xs dark:border-zinc-700 dark:bg-zinc-950"
						>
							{#each ruleLevels as lvl (lvl)}
								<option value={lvl}>{lvl}</option>
							{/each}
						</select>
					</div>
				{/each}
			</div>

			<div class="flex justify-end gap-2">
				<button type="button" onclick={() => (showNewTable = false)} class="rounded-lg border border-slate-200 px-3 py-1.5 text-xs font-medium dark:border-zinc-700">
					Cancel
				</button>
				<button type="submit" class="rounded-lg bg-emerald-600 px-4 py-1.5 text-xs font-medium text-white hover:bg-emerald-500">
					Create table
				</button>
			</div>
		</form>
	{/if}

	<div class="grid gap-5 lg:grid-cols-4">
		<aside class="rounded-2xl border border-slate-200 bg-white p-3 dark:border-zinc-800 dark:bg-zinc-900">
			<p class="px-2 pb-2 text-xs font-semibold uppercase text-slate-500 dark:text-zinc-400">
				Tables ({tables.length})
			</p>
			{#if loadingTables && tables.length === 0}
				<p class="px-2 py-4 text-xs text-slate-500">Loading…</p>
			{:else if tables.length === 0}
				<p class="px-2 py-4 text-xs text-slate-500 dark:text-zinc-400">No tables yet. Create one to start storing rows.</p>
			{:else}
				<div class="space-y-1">
					{#each tables as t (t.id)}
						<button
							type="button"
							onclick={() => selectTable(t)}
							class="flex w-full items-center justify-between rounded-lg px-2.5 py-2 text-left text-xs font-medium {selectedName === t.name
								? 'bg-emerald-600 text-white'
								: 'text-slate-700 hover:bg-slate-100 dark:text-zinc-300 dark:hover:bg-zinc-800'}"
						>
							<span class="flex items-center gap-1.5 truncate font-mono">
								<Table2 class="size-3.5 shrink-0" /> {t.name}
							</span>
							<span class="rounded bg-black/10 px-1.5 py-0.5 font-mono text-[10px] dark:bg-white/10">
								{t.row_count}
							</span>
						</button>
					{/each}
				</div>
			{/if}
		</aside>

		<div class="space-y-4 lg:col-span-3">
			{#if !selectedTable}
				<div class="rounded-2xl border border-dashed border-slate-300 bg-white p-10 text-center text-sm text-slate-500 dark:border-zinc-700 dark:bg-zinc-900">
					Select or create a table to inspect rows and REST endpoints.
				</div>
			{:else}
				<div class="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-slate-200 bg-white px-4 py-3 dark:border-zinc-800 dark:bg-zinc-900">
					<div>
						<p class="font-mono text-sm font-semibold">{selectedTable.name}</p>
						<p class="font-mono text-[11px] text-slate-500 dark:text-zinc-400">
							REST: /api/v1/{projectId}/tables/{selectedTable.name}/rows
						</p>
					</div>
					<div class="flex flex-wrap items-center gap-2">
						<form onsubmit={(e) => { e.preventDefault(); void loadRows(selectedTable.name); }} class="relative">
							<Search class="pointer-events-none absolute top-2 left-2.5 size-3.5 text-slate-400" />
							<input
								type="text"
								bind:value={search}
								placeholder="Search rows…"
								class="w-40 rounded-lg border border-slate-200 bg-slate-50 py-1.5 pr-2 pl-8 text-xs dark:border-zinc-700 dark:bg-zinc-950"
							/>
						</form>
						<button
							type="button"
							onclick={() => (showRules = !showRules)}
							class="inline-flex items-center gap-1 rounded-lg border border-slate-200 px-2.5 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-zinc-700 dark:hover:bg-zinc-800"
						>
							<Shield class="size-3.5" /> RLS Policies
						</button>
						<button
							type="button"
							onclick={() => (showInsertRow = !showInsertRow)}
							class="inline-flex items-center gap-1 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-emerald-500"
						>
							<Plus class="size-3.5" /> Insert Row
						</button>
						<button
							type="button"
							onclick={() => void loadRows(selectedTable.name)}
							aria-label="Refresh rows"
							class="rounded-lg border border-slate-200 p-1.5 hover:bg-slate-50 dark:border-zinc-700 dark:hover:bg-zinc-800"
						>
							<RefreshCw class="size-3.5" />
						</button>
						<button
							type="button"
							onclick={() => void handleDropTable(selectedTable.name)}
							title="Delete table"
							class="rounded-lg border border-rose-200 p-1.5 text-rose-600 hover:bg-rose-50 dark:border-rose-900 dark:hover:bg-rose-950/50"
						>
							<Trash2 class="size-3.5" />
						</button>
					</div>
				</div>

				{#if showRules}
					<form onsubmit={handleSaveRules} class="space-y-3 rounded-2xl border border-slate-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
						<p class="text-xs font-semibold">Row-Level Security Rules for <code class="font-mono">{selectedTable.name}</code></p>
						<div class="grid gap-3 sm:grid-cols-5">
							{#each (['list', 'view', 'create', 'update', 'delete'] as const) as action (action)}
								<div>
									<label for={`edit-rule-${action}`} class="mb-1 block text-xs capitalize text-slate-500">{action}</label>
									<select
										id={`edit-rule-${action}`}
										bind:value={editRules[action]}
										class="w-full rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-xs dark:border-zinc-700 dark:bg-zinc-950"
									>
										{#each ruleLevels as lvl (lvl)}
											<option value={lvl}>{lvl}</option>
										{/each}
									</select>
								</div>
							{/each}
						</div>
						<div class="flex justify-end gap-2">
							<button type="submit" class="rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white">Save RLS rules</button>
						</div>
					</form>
				{/if}

				{#if showInsertRow}
					<form onsubmit={handleInsertRow} class="space-y-3 rounded-2xl border border-emerald-300 bg-white p-4 dark:border-emerald-900 dark:bg-zinc-900">
						<p class="text-xs font-semibold">Insert row into <code class="font-mono">{selectedTable.name}</code></p>
						<div class="grid gap-3 sm:grid-cols-2">
							{#each selectedTable.columns as col (col.name)}
								<div>
									<label for={`ins-${col.name}`} class="mb-1 block text-xs font-medium">
										<span class="font-mono">{col.name}</span>
										<span class="ml-1 text-slate-400">({col.type}{col.required ? ' · required' : ''})</span>
									</label>
									<input
										id={`ins-${col.name}`}
										type="text"
										bind:value={rowDraft[col.name]}
										placeholder={col.type === 'boolean' ? 'true or false' : col.type === 'number' ? '42' : col.type === 'json' ? '{"key":"val"}' : 'value'}
										class="w-full rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950"
									/>
								</div>
							{/each}
						</div>
						<div class="flex justify-end gap-2">
							<button type="button" onclick={() => (showInsertRow = false)} class="rounded-lg border border-slate-200 px-3 py-1.5 text-xs dark:border-zinc-700">Cancel</button>
							<button type="submit" class="rounded-lg bg-emerald-600 px-4 py-1.5 text-xs font-medium text-white hover:bg-emerald-500">Save Row</button>
						</div>
					</form>
				{/if}

				<div class="overflow-x-auto rounded-2xl border border-slate-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
					{#if loadingRows}
						<p class="p-6 text-xs text-slate-500">Loading rows…</p>
					{:else if rows.length === 0}
						<p class="p-8 text-center text-xs text-slate-500 dark:text-zinc-400">
							No rows in <code class="font-mono">{selectedTable.name}</code> yet. Click <strong>Insert Row</strong> above or POST to the REST endpoint.
						</p>
					{:else}
						<table class="w-full text-left text-xs">
							<thead class="border-b border-slate-200 bg-slate-50 font-mono text-[11px] text-slate-500 dark:border-zinc-800 dark:bg-zinc-950/70 dark:text-zinc-400">
								<tr>
									<th class="px-3 py-2.5">id</th>
									{#each selectedTable.columns as col (col.name)}
										<th class="px-3 py-2.5">{col.name} <span class="font-normal text-slate-400">:{col.type}</span></th>
									{/each}
									<th class="px-3 py-2.5">created</th>
									<th class="px-3 py-2.5 text-right">action</th>
								</tr>
							</thead>
							<tbody class="divide-y divide-slate-200 dark:divide-zinc-800">
								{#each rows as row (row.id)}
									<tr class="hover:bg-slate-50/70 dark:hover:bg-zinc-800/40">
										<td class="px-3 py-2 font-mono text-[11px] text-slate-500">{row.id.slice(0, 8)}…</td>
										{#each selectedTable.columns as col (col.name)}
											<td class="max-w-xs truncate px-3 py-2 font-mono">{formatCell(row.data[col.name])}</td>
										{/each}
										<td class="px-3 py-2 text-slate-500">{formatRelativeTime(row.created_at)}</td>
										<td class="px-3 py-2 text-right">
											<button
												type="button"
												onclick={() => void handleDeleteRow(row.id)}
												aria-label={`Delete row ${row.id}`}
												class="rounded p-1 text-rose-500 hover:bg-rose-50 dark:hover:bg-rose-950/50"
											>
												<Trash2 class="size-3.5" />
											</button>
										</td>
									</tr>
								{/each}
							</tbody>
						</table>
					{/if}
				</div>
			{/if}
		</div>
	</div>
</div>
