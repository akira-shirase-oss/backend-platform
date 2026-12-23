import { ApiError, checkReady, getOperationCounts } from './api.ts';
import type { OperationCounts } from './domain.ts';

const TOKEN_KEY = 'bp-console-token';
const THEME_KEY = 'bp-theme';

export type HealthState = 'checking' | 'ready' | 'degraded';

class ConsoleSession {
	token = $state<string | null>(null);
	ready = $state<HealthState>('checking');
	degradedReason = $state<string | null>(null);
	lastObservedAt = $state<string | null>(null);
	counts = $state<OperationCounts | null>(null);
	dark = $state<boolean>(false);
	private pollHandle: ReturnType<typeof setInterval> | null = null;

	init(): void {
		if (typeof window === 'undefined') return;
		try {
			this.token = sessionStorage.getItem(TOKEN_KEY);
			this.dark = document.documentElement.classList.contains('dark');
		} catch {
			this.token = null;
		}
		void this.refreshHealth();
		if (this.pollHandle) clearInterval(this.pollHandle);
		this.pollHandle = setInterval(() => {
			void this.refreshHealth();
		}, 10_000);
	}

	stop(): void {
		if (this.pollHandle) {
			clearInterval(this.pollHandle);
			this.pollHandle = null;
		}
	}

	toggleTheme(): void {
		if (typeof window === 'undefined') return;
		this.dark = !this.dark;
		document.documentElement.classList.toggle('dark', this.dark);
		try {
			localStorage.setItem(THEME_KEY, this.dark ? 'dark' : 'light');
		} catch {
			// storage may be disabled
		}
	}

	async signIn(rawToken: string): Promise<void> {
		const trimmed = rawToken.trim();
		if (trimmed.length < 32) {
			throw new Error('Admin token must be at least 32 characters.');
		}
		const counts = await getOperationCounts(trimmed);
		this.token = trimmed;
		this.counts = counts;
		this.ready = 'ready';
		this.degradedReason = null;
		this.lastObservedAt = new Date().toISOString();
		try {
			sessionStorage.setItem(TOKEN_KEY, trimmed);
		} catch {
			// in-memory fallback
		}
	}

	signOut(): void {
		this.token = null;
		this.counts = null;
		try {
			sessionStorage.removeItem(TOKEN_KEY);
		} catch {
			// ignore
		}
	}

	async refreshHealth(): Promise<void> {
		const probe = await checkReady();
		if (!probe.ready) {
			this.ready = 'degraded';
			this.degradedReason = probe.error?.message ?? 'Control database unavailable';
			return;
		}
		this.ready = 'ready';
		this.degradedReason = null;
		this.lastObservedAt = new Date().toISOString();
		if (this.token) {
			try {
				this.counts = await getOperationCounts(this.token);
			} catch (err) {
				if (err instanceof ApiError && err.status === 401) {
					this.signOut();
				} else if (err instanceof ApiError && err.isUnavailable) {
					this.ready = 'degraded';
					this.degradedReason = err.message;
				}
			}
		}
	}
}

export const consoleSession = new ConsoleSession();
