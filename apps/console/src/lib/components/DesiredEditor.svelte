<script lang="ts">
	import {
		buildDesiredPayload,
		validateIdempotencyKey,
		validateProjectId,
		type DesiredSpec,
	} from '../domain.ts';

	interface Props {
		lockedProject?: string;
		initialSpec?: DesiredSpec;
		submitLabel?: string;
		onSubmit: (payload: {
			project: string;
			spec: DesiredSpec;
			idempotencyKey: string | null;
		}) => Promise<void>;
	}

	let {
		lockedProject,
		initialSpec,
		submitLabel = 'Submit desired state',
		onSubmit,
	}: Props = $props();

	let projectInput = $state('');
	let databasesRaw = $state('');
	let bucketsRaw = $state('');
	let enableIdentity = $state(false);
	let clientsRaw = $state('');
	let idempotencyKey = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);
	let initialized = $state(false);

	$effect(() => {
		if (initialized) return;
		initialized = true;
		if (lockedProject) projectInput = lockedProject;
		if (initialSpec) {
			databasesRaw = (initialSpec.databases ?? []).join(', ');
			bucketsRaw = (initialSpec.buckets ?? []).join(', ');
			enableIdentity = Boolean(initialSpec.identity);
			clientsRaw = (initialSpec.identity?.clients ?? []).join(', ');
		}
	});

	async function handleSubmit(event: SubmitEvent) {
		event.preventDefault();
		error = null;
		const project = (lockedProject ?? projectInput).trim();
		const projErr = validateProjectId(project);
		if (projErr) {
			error = projErr;
			return;
		}
		const keyErr = validateIdempotencyKey(idempotencyKey);
		if (keyErr) {
			error = keyErr;
			return;
		}
		const { spec, error: specErr } = buildDesiredPayload({
			databasesRaw,
			bucketsRaw,
			enableIdentity,
			clientsRaw,
		});
		if (specErr || !spec) {
			error = specErr ?? 'Invalid desired state.';
			return;
		}
		busy = true;
		try {
			await onSubmit({
				project,
				spec,
				idempotencyKey: idempotencyKey.trim() || null,
			});
			if (!lockedProject) {
				projectInput = '';
				databasesRaw = '';
				bucketsRaw = '';
				enableIdentity = false;
				clientsRaw = '';
			}
			idempotencyKey = '';
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		} finally {
			busy = false;
		}
	}
</script>

<form onsubmit={handleSubmit} class="space-y-4" novalidate>
	{#if !lockedProject}
		<div>
			<label for="bp-project-id" class="mb-1 block text-xs font-medium text-slate-700 dark:text-zinc-300">
				Project ID
			</label>
			<input
				id="bp-project-id"
				type="text"
				bind:value={projectInput}
				placeholder="shop"
				autocomplete="off"
				class="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 font-mono text-sm text-slate-900 outline-none focus:border-slate-900 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-100 dark:focus:border-zinc-400"
			/>
			<p class="mt-1 text-xs text-slate-500 dark:text-zinc-400">
				3–20 lowercase letters/digits, starting with a letter.
			</p>
		</div>
	{/if}

	<div class="grid gap-4 sm:grid-cols-2">
		<div>
			<label for="bp-databases" class="mb-1 block text-xs font-medium text-slate-700 dark:text-zinc-300">
				Databases (comma-separated)
			</label>
			<input
				id="bp-databases"
				type="text"
				bind:value={databasesRaw}
				placeholder="main, analytics"
				class="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 font-mono text-sm text-slate-900 outline-none focus:border-slate-900 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-100 dark:focus:border-zinc-400"
			/>
		</div>
		<div>
			<label for="bp-buckets" class="mb-1 block text-xs font-medium text-slate-700 dark:text-zinc-300">
				Buckets (comma-separated)
			</label>
			<input
				id="bp-buckets"
				type="text"
				bind:value={bucketsRaw}
				placeholder="uploads, exports"
				class="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 font-mono text-sm text-slate-900 outline-none focus:border-slate-900 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-100 dark:focus:border-zinc-400"
			/>
		</div>
	</div>

	<div class="rounded-lg border border-slate-200 bg-slate-50/70 p-3 dark:border-zinc-800 dark:bg-zinc-900/50">
		<label class="flex items-center gap-2 text-sm font-medium text-slate-800 dark:text-zinc-200">
			<input type="checkbox" bind:checked={enableIdentity} class="size-4 rounded" />
			Provision OIDC identity realm for this project
		</label>
		{#if enableIdentity}
			<div class="mt-3">
				<label for="bp-clients" class="mb-1 block text-xs font-medium text-slate-700 dark:text-zinc-300">
					OIDC Clients (comma-separated, optional)
				</label>
				<input
					id="bp-clients"
					type="text"
					bind:value={clientsRaw}
					placeholder="web, cli"
					class="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 font-mono text-sm text-slate-900 outline-none focus:border-slate-900 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-100 dark:focus:border-zinc-400"
				/>
			</div>
		{/if}
	</div>

	<div>
		<label for="bp-idem" class="mb-1 block text-xs font-medium text-slate-700 dark:text-zinc-300">
			Idempotency-Key (optional)
		</label>
		<input
			id="bp-idem"
			type="text"
			bind:value={idempotencyKey}
			placeholder="deploy-rev-1"
			class="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 font-mono text-sm text-slate-900 outline-none focus:border-slate-900 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-100 dark:focus:border-zinc-400"
		/>
	</div>

	{#if error}
		<p role="alert" class="rounded-lg border border-rose-300 bg-rose-50 px-3 py-2 text-xs text-rose-800 dark:border-rose-900 dark:bg-rose-950/60 dark:text-rose-200">
			{error}
		</p>
	{/if}

	<div class="flex items-center justify-end gap-2">
		<button
			type="submit"
			disabled={busy}
			class="inline-flex items-center rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-zinc-100 dark:text-zinc-950 dark:hover:bg-zinc-200"
		>
			{busy ? 'Submitting…' : submitLabel}
		</button>
	</div>
</form>
