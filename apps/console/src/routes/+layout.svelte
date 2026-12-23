<script lang="ts">
	import type { Snippet } from 'svelte';
	import { onDestroy, onMount } from 'svelte';
	import { page } from '$app/state';
	const base = '/console';
	import Activity from '@lucide/svelte/icons/activity';
	import Layers from '@lucide/svelte/icons/layers';
	import LogOut from '@lucide/svelte/icons/log-out';
	import Moon from '@lucide/svelte/icons/moon';
	import ScrollText from '@lucide/svelte/icons/scroll-text';
	import ShieldCheck from '@lucide/svelte/icons/shield-check';
	import Sun from '@lucide/svelte/icons/sun';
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
	const navItems = [
		{ label: 'Overview', href: `${base}/`, match: (p: string) => p === '/' || p.startsWith('/projects'), icon: Layers },
		{ label: 'Operations', href: `${base}/operations`, match: (p: string) => p.startsWith('/operations'), icon: Activity },
		{ label: 'Audit Log', href: `${base}/audit`, match: (p: string) => p.startsWith('/audit'), icon: ScrollText },
	];
</script>

{#if !consoleSession.token}
	<div class="flex min-h-screen flex-col items-center justify-center px-4 py-12">
		<div class="w-full max-w-md space-y-6">
			<div class="flex items-center justify-between">
				<div class="flex items-center gap-2.5">
					<span class="grid size-9 place-items-center rounded-lg bg-slate-900 text-white dark:bg-zinc-100 dark:text-zinc-950">
						<ShieldCheck class="size-5" />
					</span>
					<div>
						<p class="text-sm font-semibold tracking-tight">Backend Platform</p>
						<p class="text-xs text-slate-500 dark:text-zinc-400">Control-Plane Console</p>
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
				<h1 class="text-lg font-semibold tracking-tight">Sign in to the control plane</h1>
				<p class="mt-1 text-sm text-slate-500 dark:text-zinc-400">
					Enter your <code class="rounded bg-slate-100 px-1 py-0.5 text-xs dark:bg-zinc-800">BP_ADMIN_TOKEN</code>. Stored in this tab's session storage only.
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
							class="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 font-mono text-sm text-slate-900 outline-none focus:border-slate-900 dark:border-zinc-700 dark:bg-zinc-950 dark:text-zinc-100 dark:focus:border-zinc-400"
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
						class="w-full rounded-lg bg-slate-900 px-4 py-2.5 text-sm font-medium text-white hover:bg-slate-800 disabled:opacity-50 dark:bg-zinc-100 dark:text-zinc-950 dark:hover:bg-zinc-200"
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
	<div class="flex min-h-screen flex-col md:flex-row">
		<aside class="flex w-full shrink-0 flex-col border-b border-slate-200 bg-white md:w-60 md:border-r md:border-b-0 dark:border-zinc-800 dark:bg-zinc-900/70">
			<div class="flex h-16 items-center justify-between border-b border-slate-200 px-4 dark:border-zinc-800">
				<a href={`${base}/`} class="flex items-center gap-2.5">
					<span class="grid size-8 place-items-center rounded-lg bg-slate-900 text-white dark:bg-zinc-100 dark:text-zinc-950">
						<ShieldCheck class="size-4" />
					</span>
					<div class="leading-tight">
						<p class="text-sm font-semibold tracking-tight">Backend Platform</p>
						<p class="font-mono text-[11px] text-slate-500 dark:text-zinc-400">control plane</p>
					</div>
				</a>
			</div>

			<nav aria-label="Console" class="flex-1 space-y-1 p-3">
				{#each navItems as item (item.label)}
					{@const active = item.match(currentPath)}
					{@const Icon = item.icon}
					<a
						href={item.href}
						aria-current={active ? 'page' : undefined}
						class="flex items-center gap-2.5 rounded-lg px-3 py-2 text-sm font-medium transition-colors {active
							? 'bg-slate-900 text-white dark:bg-zinc-100 dark:text-zinc-950'
							: 'text-slate-600 hover:bg-slate-100 hover:text-slate-900 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100'}"
					>
						<Icon class="size-4" />
						{item.label}
					</a>
				{/each}
			</nav>

			<div class="space-y-3 border-t border-slate-200 p-3 dark:border-zinc-800">
				<div class="flex items-center justify-between rounded-lg bg-slate-50 px-3 py-2 text-xs dark:bg-zinc-950">
					<span class="text-slate-500 dark:text-zinc-400">Control DB</span>
					<StatusBadge value={consoleSession.ready} />
				</div>
				<div class="flex items-center gap-2">
					<button
						type="button"
						onclick={() => consoleSession.toggleTheme()}
						aria-label="Toggle theme"
						class="flex flex-1 items-center justify-center gap-1.5 rounded-lg border border-slate-200 px-2.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-800"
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
						class="flex flex-1 items-center justify-center gap-1.5 rounded-lg border border-slate-200 px-2.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-rose-50 hover:text-rose-700 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-rose-950/60 dark:hover:text-rose-300"
					>
						<LogOut class="size-3.5" /> Sign out
					</button>
				</div>
			</div>
		</aside>

		<main class="flex-1 overflow-x-hidden px-5 py-6 sm:px-8">
			<div class="mx-auto max-w-6xl">
				<ControlPlaneBanner
					state={consoleSession.ready}
					reason={consoleSession.degradedReason}
					lastObservedAt={consoleSession.lastObservedAt}
					onRetry={() => void consoleSession.refreshHealth()}
				/>
				{@render children()}
			</div>
		</main>
	</div>
{/if}
