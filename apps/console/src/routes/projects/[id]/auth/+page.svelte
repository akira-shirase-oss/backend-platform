<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import Ban from '@lucide/svelte/icons/ban';
	import CheckCircle2 from '@lucide/svelte/icons/check-circle-2';
	import KeyRound from '@lucide/svelte/icons/key-round';
	import Plus from '@lucide/svelte/icons/plus';
	import RefreshCw from '@lucide/svelte/icons/refresh-cw';
	import Search from '@lucide/svelte/icons/search';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import {
		createUser,
		deleteUser,
		getProjectOverview,
		listUsers,
		revokeUserSessions,
		updateProjectSettings,
		updateUser,
		type EndUser,
	} from '../../../../lib/baas.ts';
	import { formatRelativeTime } from '../../../../lib/domain.ts';
	import { consoleSession } from '../../../../lib/session.svelte.ts';

	const projectId = $derived(page.params.id ?? '');

	let users = $state<EndUser[]>([]);
	let search = $state('');
	let loading = $state(true);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	let allowSignup = $state(true);
	let siteUrl = $state('');

	let showCreate = $state(false);
	let email = $state('');
	let password = $state('');
	let name = $state('');
	let verified = $state(true);

	async function load() {
		const token = consoleSession.token;
		if (!token || !projectId) return;
		loading = true;
		error = null;
		try {
			const [userList, ov] = await Promise.all([
				listUsers(token, projectId, search),
				getProjectOverview(token, projectId),
			]);
			users = userList;
			allowSignup = ov.settings.allow_signup;
			siteUrl = ov.settings.site_url;
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		} finally {
			loading = false;
		}
	}

	onMount(() => {
		void load();
	});

	async function handleCreateUser(event: SubmitEvent) {
		event.preventDefault();
		const token = consoleSession.token;
		if (!token) return;
		error = null;
		try {
			await createUser(token, projectId, {
				email: email.trim(),
				password,
				name: name.trim(),
				email_verified: verified,
			});
			email = '';
			password = '';
			name = '';
			showCreate = false;
			notice = 'User created.';
			await load();
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		}
	}

	async function handleSaveSettings(event: SubmitEvent) {
		event.preventDefault();
		const token = consoleSession.token;
		if (!token) return;
		error = null;
		try {
			await updateProjectSettings(token, projectId, { allow_signup: allowSignup, site_url: siteUrl });
			notice = 'Auth settings saved.';
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		}
	}

	async function toggleBan(u: EndUser) {
		const token = consoleSession.token;
		if (!token) return;
		await updateUser(token, projectId, u.id, { disabled: !u.disabled });
		await load();
	}

	async function verifyUser(u: EndUser) {
		const token = consoleSession.token;
		if (!token) return;
		await updateUser(token, projectId, u.id, { email_verified: true });
		await load();
	}

	async function revokeSessions(u: EndUser) {
		const token = consoleSession.token;
		if (!token) return;
		const res = await revokeUserSessions(token, projectId, u.id);
		notice = `Revoked ${res.revoked_sessions} active session(s) for ${u.email}.`;
	}

	async function removeUser(u: EndUser) {
		const token = consoleSession.token;
		if (!token) return;
		await deleteUser(token, projectId, u.id);
		await load();
	}
</script>

<div class="space-y-6">
	<div class="flex flex-wrap items-center justify-between gap-3">
		<div>
			<h1 class="text-2xl font-semibold tracking-tight">Authentication</h1>
			<p class="mt-0.5 text-sm text-slate-500 dark:text-zinc-400">
				Per-project end-user accounts with PBKDF2-SHA256 passwords, HS256 JWTs, and rotating refresh tokens.
			</p>
		</div>
		<div class="flex items-center gap-2">
			<button
				type="button"
				onclick={() => void load()}
				class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs font-medium dark:border-zinc-800 dark:bg-zinc-900"
			>
				<RefreshCw class="size-3.5" /> Refresh
			</button>
			<button
				type="button"
				onclick={() => (showCreate = !showCreate)}
				class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-emerald-500"
			>
				<Plus class="size-3.5" /> {showCreate ? 'Close' : 'Add User'}
			</button>
		</div>
	</div>

	{#if error}
		<div role="alert" class="rounded-xl border border-rose-300 bg-rose-50 px-4 py-3 text-sm text-rose-800 dark:border-rose-900 dark:bg-rose-950/60 dark:text-rose-200">
			{error}
		</div>
	{/if}
	{#if notice}
		<div class="rounded-xl border border-emerald-200 bg-emerald-50 px-4 py-2.5 text-xs text-emerald-900 dark:border-emerald-900 dark:bg-emerald-950/40 dark:text-emerald-200">
			{notice}
		</div>
	{/if}

	{#if showCreate}
		<form onsubmit={handleCreateUser} class="grid gap-3 rounded-2xl border border-slate-200 bg-white p-5 sm:grid-cols-3 dark:border-zinc-800 dark:bg-zinc-900">
			<div>
				<label for="u-email" class="mb-1 block text-xs font-medium">Email</label>
				<input id="u-email" type="email" required bind:value={email} placeholder="alice@example.com" class="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm dark:border-zinc-700 dark:bg-zinc-950" />
			</div>
			<div>
				<label for="u-pass" class="mb-1 block text-xs font-medium">Password (8+ chars)</label>
				<input id="u-pass" type="password" required bind:value={password} placeholder="••••••••" class="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm dark:border-zinc-700 dark:bg-zinc-950" />
			</div>
			<div>
				<label for="u-name" class="mb-1 block text-xs font-medium">Display Name</label>
				<input id="u-name" type="text" bind:value={name} placeholder="Alice" class="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm dark:border-zinc-700 dark:bg-zinc-950" />
			</div>
			<div class="flex items-center justify-between sm:col-span-3">
				<label class="inline-flex items-center gap-2 text-xs">
					<input type="checkbox" bind:checked={verified} /> Mark email verified
				</label>
				<button type="submit" class="rounded-lg bg-emerald-600 px-4 py-2 text-xs font-medium text-white hover:bg-emerald-500">
					Create User
				</button>
			</div>
		</form>
	{/if}

	<section class="overflow-hidden rounded-2xl border border-slate-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
		<div class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 px-4 py-3 dark:border-zinc-800">
			<h2 class="text-sm font-semibold">Users ({users.length})</h2>
			<form onsubmit={(e) => { e.preventDefault(); void load(); }} class="relative">
				<Search class="pointer-events-none absolute top-2 left-2.5 size-3.5 text-slate-400" />
				<input
					type="text"
					bind:value={search}
					placeholder="Search email or name…"
					class="w-56 rounded-lg border border-slate-200 bg-slate-50 py-1.5 pr-3 pl-8 text-xs dark:border-zinc-700 dark:bg-zinc-950"
				/>
			</form>
		</div>

		{#if loading && users.length === 0}
			<p class="p-6 text-xs text-slate-500">Loading users…</p>
		{:else if users.length === 0}
			<p class="p-8 text-center text-xs text-slate-500 dark:text-zinc-400">
				No users registered in <code class="font-mono">{projectId}</code> yet.
			</p>
		{:else}
			<div class="overflow-x-auto">
				<table class="w-full text-left text-xs">
					<thead class="border-b border-slate-200 bg-slate-50 text-slate-500 uppercase dark:border-zinc-800 dark:bg-zinc-950/60 dark:text-zinc-400">
						<tr>
							<th class="px-4 py-2.5">Email / Name</th>
							<th class="px-4 py-2.5">Status</th>
							<th class="px-4 py-2.5">Last Sign-In</th>
							<th class="px-4 py-2.5">Created</th>
							<th class="px-4 py-2.5 text-right">Actions</th>
						</tr>
					</thead>
					<tbody class="divide-y divide-slate-200 dark:divide-zinc-800">
						{#each users as u (u.id)}
							<tr>
								<td class="px-4 py-3">
									<p class="font-medium">{u.email}</p>
									<p class="font-mono text-[11px] text-slate-500">{u.name || '—'} · {u.id.slice(0, 8)}</p>
								</td>
								<td class="px-4 py-3">
									<div class="flex flex-wrap gap-1">
										{#if u.disabled}
											<span class="rounded bg-rose-100 px-2 py-0.5 text-[11px] font-medium text-rose-700 dark:bg-rose-950 dark:text-rose-300">banned</span>
										{:else}
											<span class="rounded bg-emerald-100 px-2 py-0.5 text-[11px] font-medium text-emerald-700 dark:bg-emerald-950 dark:text-emerald-300">active</span>
										{/if}
										{#if u.email_verified}
											<span class="rounded bg-sky-100 px-2 py-0.5 text-[11px] text-sky-700 dark:bg-sky-950 dark:text-sky-300">verified</span>
										{/if}
									</div>
								</td>
								<td class="px-4 py-3 text-slate-500">{u.last_sign_in_at ? formatRelativeTime(u.last_sign_in_at) : 'never'}</td>
								<td class="px-4 py-3 text-slate-500">{formatRelativeTime(u.created_at)}</td>
								<td class="px-4 py-3 text-right">
									<div class="inline-flex items-center gap-1">
										{#if !u.email_verified}
											<button type="button" onclick={() => void verifyUser(u)} title="Verify email" class="rounded p-1.5 text-sky-600 hover:bg-sky-50 dark:hover:bg-sky-950/50">
												<CheckCircle2 class="size-3.5" />
											</button>
										{/if}
										<button type="button" onclick={() => void revokeSessions(u)} title="Revoke sessions" class="rounded p-1.5 text-slate-500 hover:bg-slate-100 dark:hover:bg-zinc-800">
											<KeyRound class="size-3.5" />
										</button>
										<button type="button" onclick={() => void toggleBan(u)} title={u.disabled ? 'Unban user' : 'Ban user'} class="rounded p-1.5 text-amber-600 hover:bg-amber-50 dark:hover:bg-amber-950/50">
											<Ban class="size-3.5" />
										</button>
										<button type="button" onclick={() => void removeUser(u)} title="Delete user" class="rounded p-1.5 text-rose-600 hover:bg-rose-50 dark:hover:bg-rose-950/50">
											<Trash2 class="size-3.5" />
										</button>
									</div>
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</section>

	<form onsubmit={handleSaveSettings} class="space-y-4 rounded-2xl border border-slate-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900">
		<h2 class="text-sm font-semibold">Auth Settings</h2>
		<div class="flex flex-wrap items-center gap-6">
			<label class="inline-flex items-center gap-2 text-sm">
				<input type="checkbox" bind:checked={allowSignup} class="size-4" />
				Allow public end-user signups (<code class="font-mono text-xs">POST /api/v1/{projectId}/auth/signup</code>)
			</label>
			<div class="min-w-64 flex-1">
				<label for="site-url" class="mb-1 block text-xs text-slate-500">Site URL</label>
				<input id="site-url" type="url" bind:value={siteUrl} placeholder="https://myapp.example.com" class="w-full rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-sm dark:border-zinc-700 dark:bg-zinc-950" />
			</div>
			<button type="submit" class="rounded-lg bg-slate-900 px-4 py-2 text-xs font-medium text-white dark:bg-zinc-100 dark:text-zinc-950">
				Save Settings
			</button>
		</div>
	</form>
</div>
