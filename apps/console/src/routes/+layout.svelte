<script lang="ts">
	import type { Snippet } from 'svelte';
	import { onDestroy, onMount } from 'svelte';
	import { page } from '$app/state';
	const base = '/console';
	import Activity from '@lucide/svelte/icons/activity';
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import Code from '@lucide/svelte/icons/code';
	import Database from '@lucide/svelte/icons/database';
	import HardDrive from '@lucide/svelte/icons/hard-drive';
	import Layers from '@lucide/svelte/icons/layers';
	import LayoutGrid from '@lucide/svelte/icons/layout-grid';
	import LogOut from '@lucide/svelte/icons/log-out';
	import Moon from '@lucide/svelte/icons/moon';
	import Radio from '@lucide/svelte/icons/radio';
	import ScrollText from '@lucide/svelte/icons/scroll-text';
	import Server from '@lucide/svelte/icons/server';
	import ShieldCheck from '@lucide/svelte/icons/shield-check';
	import Sun from '@lucide/svelte/icons/sun';
	import Table2 from '@lucide/svelte/icons/table-2';
	import Terminal from '@lucide/svelte/icons/terminal';
	import Users from '@lucide/svelte/icons/users';
	import '../app.css';
	import ControlPlaneBanner from '../lib/components/ControlPlaneBanner.svelte';
	import StatusBadge from '../lib/components/StatusBadge.svelte';
	import { consoleSession } from '../lib/session.svelte.ts';

	let { children }: { children: Snippet } = $props();

	let tokenInput = $state('');
	let loginError = $state<string | null>(null);
	let signingIn = $state(false);

	onMount(() => {
		consoleSession.init();
	});
	onDestroy(() => {
		consoleSession.stop();
	});

	async function submitToken(event: SubmitEvent) {
		event.preventDefault();
		loginError = null;
		signingIn = true;
		try {
			await consoleSession.signIn(tokenInput);
			tokenInput = '';
		} catch (err) {
			loginError = err instanceof Error ? err.message : String(err);
		} finally {
			signingIn = false;
		}
	}

	const currentPath = $derived(page.url.pathname.replace(base, '') || '/');
	const activeProject = $derived.by(() => {
		const m = currentPath.match(/^\/projects\/([^/]+)/);
		return m ? decodeURIComponent(m[1]) : null;
	});

	const orgNav = [
		{ label: 'Projects', href: `${base}/`, match: (p: string) => p === '/', icon: Layers },
		{ label: 'Operations', href: `${base}/operations`, match: (p: string) => p.startsWith('/operations'), icon: Activity },
		{ label: 'Audit Log', href: `${base}/audit`, match: (p: string) => p.startsWith('/audit'), icon: ScrollText },
	];

	const projectNav = $derived.by(() => {
		if (!activeProject) return [];
		const root = `${base}/projects/${encodeURIComponent(activeProject)}`;
		const sub = `/projects/${encodeURIComponent(activeProject)}`;
		return [
			{ label: 'Overview & Keys', href: root, match: (p: string) => p === sub || p === `${sub}/`, icon: LayoutGrid },
			{ label: 'Table Editor', href: `${root}/tables`, match: (p: string) => p.startsWith(`${sub}/tables`), icon: Table2 },
			{ label: 'SQL Editor', href: `${root}/sql`, match: (p: string) => p.startsWith(`${sub}/sql`), icon: Code },
			{ label: 'Authentication', href: `${root}/auth`, match: (p: string) => p.startsWith(`${sub}/auth`), icon: Users },
			{ label: 'Storage', href: `${root}/storage`, match: (p: string) => p.startsWith(`${sub}/storage`), icon: HardDrive },
			{ label: 'Realtime & Webhooks', href: `${root}/realtime`, match: (p: string) => p.startsWith(`${sub}/realtime`), icon: Radio },
			{ label: 'API Explorer & Logs', href: `${root}/logs`, match: (p: string) => p.startsWith(`${sub}/logs`), icon: Terminal },
			{ label: 'Infrastructure', href: `${root}/infra`, match: (p: string) => p.startsWith(`${sub}/infra`), icon: Server },
		];
	});
</script>

{#if !consoleSession.token}
	<div class="flex min-h-screen flex-col items-center justify-center bg-slate-50 px-4 py-12 dark:bg-zinc-950">
		<div class="w-full max-w-md space-y-6">
			<div class="flex items-center justify-between">
				<div class="flex items-center gap-3">
					<span class="grid size-10 place-items-center rounded-xl bg-emerald-600 text-white shadow-sm">
						<Database class="size-5" />
					</span>
					<div>
						<p class="text-base font-semibold tracking-tight">Backend Platform</p>
						<p class="text-xs text-slate-500 dark:text-zinc-400">Self-Hosted BaaS Studio</p>
					</div>
				</div>
				<button
					type="button"
					onclick={() => consoleSession.toggleTheme()}
					aria-label="Toggle theme"
					class="rounded-lg border border-slate-200 p-2 text-slate-600 hover:bg-slate-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-900"
				>
					{#if consoleSession.dark}
						<Sun class="size-4" />
					{:else}
						<Moon class="size-4" />
					{/if}
				</button>
			</div>

			<ControlPlaneBanner
				state={consoleSession.ready}
				reason={consoleSession.degradedReason}
				lastObservedAt={consoleSession.lastObservedAt}
				onRetry={() => void consoleSession.refreshHealth()}
			/>

			<div class="rounded-2xl border border-slate-200 bg-white p-6 shadow-sm dark:border-zinc-800 dark:bg-zinc-900">
				<h1 class="text-lg font-semibold tracking-tight">Sign in to Studio</h1>
				<p class="mt-1 text-sm text-slate-500 dark:text-zinc-400">
					Enter your <code class="rounded bg-slate-100 px-1 py-0.5 text-xs dark:bg-zinc-800">BP_ADMIN_TOKEN</code> to manage databases, auth, storage, realtime, and infrastructure.
				</p>

				<form onsubmit={submitToken} class="mt-5 space-y-4">
					<div>
						<label for="bp-admin-token" class="mb-1.5 block text-xs font-medium text-slate-700 dark:text-zinc-300">
							Admin Bearer Token
						</label>
						<input
							id="bp-admin-token"
							type="password"
							bind:value={tokenInput}
							autocomplete="current-password"
							placeholder="At least 32 characters"
							class="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 font-mono text-sm text-slate-900 outline-none focus:border-emerald-600 dark:border-zinc-700 dark:bg-zinc-950 dark:text-zinc-100 dark:focus:border-emerald-500"
						/>
					</div>

					{#if loginError}
						<p role="alert" class="rounded-lg border border-rose-300 bg-rose-50 px-3 py-2 text-xs text-rose-800 dark:border-rose-900 dark:bg-rose-950/60 dark:text-rose-200">
							{loginError}
						</p>
					{/if}

					<button
						type="submit"
						disabled={signingIn}
						class="w-full rounded-lg bg-emerald-600 px-4 py-2.5 text-sm font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
					>
						{signingIn ? 'Verifying token…' : 'Sign in'}
					</button>
				</form>
			</div>

			<div class="flex items-center justify-between text-xs text-slate-500 dark:text-zinc-400">
				<span>Control plane status</span>
				<StatusBadge value={consoleSession.ready} />
			</div>
		</div>
	</div>
{:else}
	<div class="flex min-h-screen flex-col bg-slate-50 md:flex-row dark:bg-zinc-950">
		<aside class="flex w-full shrink-0 flex-col border-b border-slate-200 bg-white md:w-64 md:border-r md:border-b-0 dark:border-zinc-800 dark:bg-zinc-900/90">
			<div class="flex h-16 items-center justify-between border-b border-slate-200 px-4 dark:border-zinc-800">
				<a href={`${base}/`} class="flex items-center gap-2.5">
					<span class="grid size-8 place-items-center rounded-lg bg-emerald-600 text-white">
						<Database class="size-4" />
					</span>
					<div class="leading-tight">
						<p class="text-sm font-semibold tracking-tight">Backend Platform</p>
						<p class="font-mono text-[11px] text-slate-500 dark:text-zinc-400">studio · self-hosted</p>
					</div>
				</a>
			</div>

			<nav aria-label="Console" class="flex-1 space-y-1 overflow-y-auto p-3">
				{#if activeProject}
					<div class="mb-3 space-y-2">
						<a
							href={`${base}/`}
							class="inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-xs font-medium text-slate-500 hover:bg-slate-100 hover:text-slate-900 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100"
						>
							<ArrowLeft class="size-3.5" />
							All projects
						</a>
						<div class="rounded-lg border border-emerald-200 bg-emerald-50/70 px-3 py-2 dark:border-emerald-900/60 dark:bg-emerald-950/30">
							<p class="text-[10px] font-semibold tracking-wider text-emerald-700 uppercase dark:text-emerald-400">
								Active project
							</p>
							<p class="mt-0.5 truncate font-mono text-sm font-semibold text-slate-900 dark:text-zinc-100">
								{activeProject}
							</p>
						</div>
					</div>

					{#each projectNav as item (item.label)}
						{@const active = item.match(currentPath)}
						{@const Icon = item.icon}
						<a
							href={item.href}
							aria-current={active ? 'page' : undefined}
							class="flex items-center gap-2.5 rounded-lg px-3 py-2 text-sm font-medium transition-colors {active
								? 'bg-emerald-600 text-white shadow-xs'
								: 'text-slate-600 hover:bg-slate-100 hover:text-slate-900 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100'}"
						>
							<Icon class="size-4 shrink-0" />
							<span class="truncate">{item.label}</span>
						</a>
					{/each}

					<div class="mt-4 border-t border-slate-200 pt-3 dark:border-zinc-800">
						<p class="px-3 pb-1.5 text-[10px] font-semibold tracking-wider text-slate-400 uppercase dark:text-zinc-500">
							Control Plane
						</p>
						<a
							href={`${base}/operations`}
							class="flex items-center gap-2.5 rounded-lg px-3 py-1.5 text-xs font-medium text-slate-500 hover:bg-slate-100 hover:text-slate-900 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100"
						>
							<Activity class="size-3.5" />
							Global Operations
						</a>
						<a
							href={`${base}/audit`}
							class="flex items-center gap-2.5 rounded-lg px-3 py-1.5 text-xs font-medium text-slate-500 hover:bg-slate-100 hover:text-slate-900 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100"
						>
							<ScrollText class="size-3.5" />
							Audit Log
						</a>
					</div>
				{:else}
					{#each orgNav as item (item.label)}
						{@const active = item.match(currentPath)}
						{@const Icon = item.icon}
						<a
							href={item.href}
							aria-current={active ? 'page' : undefined}
							class="flex items-center gap-2.5 rounded-lg px-3 py-2 text-sm font-medium transition-colors {active
								? 'bg-emerald-600 text-white shadow-xs'
								: 'text-slate-600 hover:bg-slate-100 hover:text-slate-900 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100'}"
						>
							<Icon class="size-4 shrink-0" />
							{item.label}
						</a>
					{/each}
				{/if}
			</nav>

			<div class="space-y-2 border-t border-slate-200 p-3 dark:border-zinc-800">
				<div class="flex items-center justify-between rounded-lg bg-slate-50 px-3 py-2 text-xs dark:bg-zinc-950">
					<span class="flex items-center gap-1.5 text-slate-500 dark:text-zinc-400">
						<ShieldCheck class="size-3.5 text-emerald-600 dark:text-emerald-400" />
						Control DB
					</span>
					<StatusBadge value={consoleSession.ready} />
				</div>
				<div class="flex items-center gap-2">
					<button
						type="button"
						onclick={() => consoleSession.toggleTheme()}
						aria-label="Toggle theme"
						class="flex flex-1 items-center justify-center gap-1.5 rounded-lg border border-slate-200 px-2.5 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-800"
					>
						{#if consoleSession.dark}
							<Sun class="size-3.5" /> Light
						{:else}
							<Moon class="size-3.5" /> Dark
						{/if}
					</button>
					<button
						type="button"
						onclick={() => consoleSession.signOut()}
						class="flex flex-1 items-center justify-center gap-1.5 rounded-lg border border-slate-200 px-2.5 py-1.5 text-xs font-medium text-slate-600 hover:bg-rose-50 hover:text-rose-700 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-rose-950/50 dark:hover:text-rose-300"
					>
						<LogOut class="size-3.5" /> Sign out
					</button>
				</div>
			</div>
		</aside>

		<div class="flex min-w-0 flex-1 flex-col">
			<main class="mx-auto w-full max-w-7xl flex-1 space-y-6 px-4 py-6 sm:px-6 lg:px-8">
				<ControlPlaneBanner
					state={consoleSession.ready}
					reason={consoleSession.degradedReason}
					lastObservedAt={consoleSession.lastObservedAt}
					onRetry={() => void consoleSession.refreshHealth()}
				/>
				{@render children()}
			</main>
		</div>
	</div>
{/if}
