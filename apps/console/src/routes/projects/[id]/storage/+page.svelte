<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { page } from '$app/state';
	import Check from '@lucide/svelte/icons/check';
	import Download from '@lucide/svelte/icons/download';
	import Eye from '@lucide/svelte/icons/eye';
	import Globe from '@lucide/svelte/icons/globe';
	import HardDrive from '@lucide/svelte/icons/hard-drive';
	import Link2 from '@lucide/svelte/icons/link-2';
	import Lock from '@lucide/svelte/icons/lock';
	import Plus from '@lucide/svelte/icons/plus';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import Upload from '@lucide/svelte/icons/upload';
	import {
		createBucket,
		createSignedFileUrl,
		deleteBucket,
		deleteBucketFile,
		downloadBucketFileBlob,
		formatBytes,
		listBucketFiles,
		listBuckets,
		updateBucket,
		uploadBucketFile,
		type Bucket,
		type FileObject,
	} from '../../../../lib/baas.ts';
	import { formatRelativeTime } from '../../../../lib/domain.ts';
	import { consoleSession } from '../../../../lib/session.svelte.ts';

	const projectId = $derived(page.params.id ?? '');

	let buckets = $state<Bucket[]>([]);
	let selectedName = $state<string | null>(null);
	let files = $state<FileObject[]>([]);
	let loading = $state(true);
	let uploading = $state(false);
	let error = $state<string | null>(null);

	let showNewBucket = $state(false);
	let newBucketName = $state('');
	let newBucketPublic = $state(false);

	let uploadPrefix = $state('');
	let signedNotice = $state<string | null>(null);
	let copiedSigned = $state(false);

	let previewTitle = $state<string | null>(null);
	let previewUrl = $state<string | null>(null);

	const selectedBucket = $derived(buckets.find((b) => b.name === selectedName) ?? null);

	onDestroy(() => {
		if (previewUrl) URL.revokeObjectURL(previewUrl);
	});

	async function loadBuckets(selectAfter?: string) {
		const token = consoleSession.token;
		if (!token || !projectId) return;
		loading = true;
		error = null;
		try {
			buckets = await listBuckets(token, projectId);
			const next =
				selectAfter ??
				(selectedName && buckets.some((b) => b.name === selectedName)
					? selectedName
					: buckets[0]?.name ?? null);
			selectedName = next;
			if (next) {
				files = await listBucketFiles(token, projectId, next);
			} else {
				files = [];
			}
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		} finally {
			loading = false;
		}
	}

	onMount(() => {
		void loadBuckets();
	});

	async function selectBucket(b: Bucket) {
		selectedName = b.name;
		signedNotice = null;
		const token = consoleSession.token;
		if (!token) return;
		try {
			files = await listBucketFiles(token, projectId, b.name);
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		}
	}

	async function handleCreateBucket(event: SubmitEvent) {
		event.preventDefault();
		const token = consoleSession.token;
		if (!token) return;
		error = null;
		try {
			const created = await createBucket(token, projectId, {
				name: newBucketName.trim(),
				public: newBucketPublic,
			});
			newBucketName = '';
			newBucketPublic = false;
			showNewBucket = false;
			await loadBuckets(created.name);
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		}
	}

	async function handleFileSelect(event: Event) {
		const input = event.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		const token = consoleSession.token;
		if (!file || !token || !selectedBucket) return;
		uploading = true;
		error = null;
		try {
			const prefix = uploadPrefix.trim().replace(/^\/+|\/+$/g, '');
			const objectPath = prefix ? `${prefix}/${file.name}` : file.name;
			await uploadBucketFile(
				token,
				projectId,
				selectedBucket.name,
				objectPath,
				file,
				file.type || 'application/octet-stream',
			);
			input.value = '';
			await loadBuckets(selectedBucket.name);
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		} finally {
			uploading = false;
		}
	}

	async function toggleVisibility() {
		const token = consoleSession.token;
		if (!token || !selectedBucket) return;
		await updateBucket(token, projectId, selectedBucket.name, { public: !selectedBucket.public });
		await loadBuckets(selectedBucket.name);
	}

	async function handleRemoveBucket() {
		const token = consoleSession.token;
		if (!token || !selectedBucket) return;
		await deleteBucket(token, projectId, selectedBucket.name);
		await loadBuckets();
	}

	async function handleSign(f: FileObject) {
		const token = consoleSession.token;
		if (!token || !selectedBucket) return;
		const res = await createSignedFileUrl(token, projectId, selectedBucket.name, f.object_path, 3600);
		const full = `${window.location.origin}${res.url}`;
		signedNotice = full;
		try {
			await navigator.clipboard.writeText(full);
			copiedSigned = true;
			setTimeout(() => (copiedSigned = false), 2000);
		} catch {
			// ignore clipboard denial
		}
	}

	async function handleDownload(f: FileObject) {
		const token = consoleSession.token;
		if (!token || !selectedBucket) return;
		const blob = await downloadBucketFileBlob(token, projectId, selectedBucket.name, f.object_path);
		const url = URL.createObjectURL(blob);
		const a = document.createElement('a');
		a.href = url;
		a.download = f.object_path.split('/').pop() ?? 'file';
		a.click();
		setTimeout(() => URL.revokeObjectURL(url), 1000);
	}

	async function handlePreview(f: FileObject) {
		const token = consoleSession.token;
		if (!token || !selectedBucket) return;
		if (previewUrl) URL.revokeObjectURL(previewUrl);
		const blob = await downloadBucketFileBlob(token, projectId, selectedBucket.name, f.object_path);
		previewUrl = URL.createObjectURL(blob);
		previewTitle = f.object_path;
	}

	async function handleDeleteFile(f: FileObject) {
		const token = consoleSession.token;
		if (!token || !selectedBucket) return;
		await deleteBucketFile(token, projectId, selectedBucket.name, f.object_path);
		await loadBuckets(selectedBucket.name);
	}
</script>

<div class="space-y-5">
	<div class="flex flex-wrap items-center justify-between gap-3">
		<div>
			<h1 class="text-2xl font-semibold tracking-tight">Object Storage</h1>
			<p class="mt-0.5 text-sm text-slate-500 dark:text-zinc-400">
				Real binary file buckets with SHA-256 checksums, public/private policies, and HMAC expiring signed URLs.
			</p>
		</div>
		<button
			type="button"
			onclick={() => (showNewBucket = !showNewBucket)}
			class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-emerald-500"
		>
			<Plus class="size-3.5" /> {showNewBucket ? 'Close' : 'New Bucket'}
		</button>
	</div>

	{#if error}
		<div role="alert" class="rounded-xl border border-rose-300 bg-rose-50 px-4 py-3 text-sm text-rose-800 dark:border-rose-900 dark:bg-rose-950/60 dark:text-rose-200">
			{error}
		</div>
	{/if}

	{#if showNewBucket}
		<form onsubmit={handleCreateBucket} class="flex flex-wrap items-end gap-4 rounded-2xl border border-slate-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900">
			<div class="min-w-56 flex-1">
				<label for="bkt-name" class="mb-1 block text-xs font-medium">Bucket Name</label>
				<input id="bkt-name" type="text" required bind:value={newBucketName} placeholder="avatars" class="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 font-mono text-sm dark:border-zinc-700 dark:bg-zinc-950" />
			</div>
			<label class="inline-flex items-center gap-2 pb-2 text-sm">
				<input type="checkbox" bind:checked={newBucketPublic} class="size-4" /> Public bucket
			</label>
			<button type="submit" class="rounded-lg bg-emerald-600 px-4 py-2 text-xs font-medium text-white hover:bg-emerald-500">
				Create Bucket
			</button>
		</form>
	{/if}

	<div class="grid gap-5 lg:grid-cols-4">
		<aside class="rounded-2xl border border-slate-200 bg-white p-3 dark:border-zinc-800 dark:bg-zinc-900">
			<p class="px-2 pb-2 text-xs font-semibold uppercase text-slate-500 dark:text-zinc-400">
				Buckets ({buckets.length})
			</p>
			{#if loading && buckets.length === 0}
				<p class="px-2 py-4 text-xs text-slate-500">Loading…</p>
			{:else if buckets.length === 0}
				<p class="px-2 py-4 text-xs text-slate-500">No buckets yet.</p>
			{:else}
				<div class="space-y-1">
					{#each buckets as b (b.id)}
						<button
							type="button"
							onclick={() => void selectBucket(b)}
							class="flex w-full items-center justify-between rounded-lg px-2.5 py-2 text-left text-xs font-medium {selectedName === b.name
								? 'bg-emerald-600 text-white'
								: 'text-slate-700 hover:bg-slate-100 dark:text-zinc-300 dark:hover:bg-zinc-800'}"
						>
							<span class="flex items-center gap-1.5 truncate font-mono">
								<HardDrive class="size-3.5 shrink-0" /> {b.name}
							</span>
							<span class="font-mono text-[10px] opacity-80">{b.file_count}</span>
						</button>
					{/each}
				</div>
			{/if}
		</aside>

		<div class="space-y-4 lg:col-span-3">
			{#if !selectedBucket}
				<div class="rounded-2xl border border-dashed border-slate-300 bg-white p-10 text-center text-sm text-slate-500 dark:border-zinc-700 dark:bg-zinc-900">
					Select or create a bucket to upload and manage files.
				</div>
			{:else}
				<div class="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-slate-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
					<div>
						<div class="flex items-center gap-2">
							<h2 class="font-mono text-base font-semibold">{selectedBucket.name}</h2>
							<span class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium {selectedBucket.public ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300' : 'bg-slate-100 text-slate-700 dark:bg-zinc-800 dark:text-zinc-300'}">
								{#if selectedBucket.public}<Globe class="size-3" /> Public{:else}<Lock class="size-3" /> Private{/if}
							</span>
						</div>
						<p class="mt-0.5 text-xs text-slate-500 dark:text-zinc-400">
							{selectedBucket.file_count} files · {formatBytes(selectedBucket.total_bytes)} used · max {formatBytes(selectedBucket.max_file_bytes)}/file
						</p>
					</div>
					<div class="flex flex-wrap items-center gap-2">
						<input
							type="text"
							bind:value={uploadPrefix}
							placeholder="optional/folder"
							class="w-36 rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950"
						/>
						<label class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-emerald-500">
							<Upload class="size-3.5" /> {uploading ? 'Uploading…' : 'Upload File'}
							<input type="file" onchange={handleFileSelect} class="hidden" disabled={uploading} />
						</label>
						<button type="button" onclick={() => void toggleVisibility()} class="rounded-lg border border-slate-200 px-2.5 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-zinc-700 dark:hover:bg-zinc-800">
							Make {selectedBucket.public ? 'Private' : 'Public'}
						</button>
						<button type="button" onclick={() => void handleRemoveBucket()} title="Delete bucket" class="rounded-lg border border-rose-200 p-1.5 text-rose-600 hover:bg-rose-50 dark:border-rose-900 dark:hover:bg-rose-950/50">
							<Trash2 class="size-3.5" />
						</button>
					</div>
				</div>

				{#if signedNotice}
					<div class="rounded-xl border border-emerald-300 bg-emerald-50 p-3 text-xs dark:border-emerald-800 dark:bg-emerald-950/50">
						<p class="font-semibold text-emerald-900 dark:text-emerald-200">
							{#if copiedSigned}<Check class="mr-1 inline size-3.5" /> Expiring Signed URL copied (valid 1 hour):{:else}Expiring Signed URL (valid 1 hour):{/if}
						</p>
						<code class="mt-1 block overflow-x-auto font-mono text-[11px] text-slate-800 dark:text-emerald-300">{signedNotice}</code>
					</div>
				{/if}

				{#if previewUrl}
					<div class="rounded-2xl border border-slate-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
						<div class="mb-2 flex items-center justify-between">
							<p class="font-mono text-xs font-semibold">{previewTitle}</p>
							<button type="button" onclick={() => { if (previewUrl) URL.revokeObjectURL(previewUrl); previewUrl = null; }} class="text-xs text-slate-500 hover:underline">Close preview</button>
						</div>
						<img src={previewUrl} alt={previewTitle ?? 'Preview'} class="max-h-72 rounded-lg border border-slate-200 object-contain dark:border-zinc-800" />
					</div>
				{/if}

				<div class="overflow-hidden rounded-2xl border border-slate-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
					{#if files.length === 0}
						<p class="p-8 text-center text-xs text-slate-500">
							Bucket <code class="font-mono">{selectedBucket.name}</code> is empty. Upload a file above to test real disk persistence and signed URLs.
						</p>
					{:else}
						<table class="w-full text-left text-xs">
							<thead class="border-b border-slate-200 bg-slate-50 text-slate-500 uppercase dark:border-zinc-800 dark:bg-zinc-950/60 dark:text-zinc-400">
								<tr>
									<th class="px-4 py-2.5">Path</th>
									<th class="px-4 py-2.5">Type</th>
									<th class="px-4 py-2.5">Size</th>
									<th class="px-4 py-2.5">Uploaded</th>
									<th class="px-4 py-2.5 text-right">Actions</th>
								</tr>
							</thead>
							<tbody class="divide-y divide-slate-200 dark:divide-zinc-800">
								{#each files as f (f.id)}
									<tr>
										<td class="px-4 py-2.5 font-mono font-medium">{f.object_path}</td>
										<td class="px-4 py-2.5 font-mono text-slate-500">{f.content_type}</td>
										<td class="px-4 py-2.5 font-mono">{formatBytes(f.size_bytes)}</td>
										<td class="px-4 py-2.5 text-slate-500">{formatRelativeTime(f.created_at)}</td>
										<td class="px-4 py-2.5 text-right">
											<div class="inline-flex items-center gap-1">
												{#if f.content_type.startsWith('image/')}
													<button type="button" onclick={() => void handlePreview(f)} title="Preview image" class="rounded p-1.5 text-slate-500 hover:bg-slate-100 dark:hover:bg-zinc-800">
														<Eye class="size-3.5" />
													</button>
												{/if}
												<button type="button" onclick={() => void handleSign(f)} title="Create signed URL" class="rounded p-1.5 text-emerald-600 hover:bg-emerald-50 dark:hover:bg-emerald-950/50">
													<Link2 class="size-3.5" />
												</button>
												<button type="button" onclick={() => void handleDownload(f)} title="Download" class="rounded p-1.5 text-slate-500 hover:bg-slate-100 dark:hover:bg-zinc-800">
													<Download class="size-3.5" />
												</button>
												<button type="button" onclick={() => void handleDeleteFile(f)} title="Delete" class="rounded p-1.5 text-rose-600 hover:bg-rose-50 dark:hover:bg-rose-950/50">
													<Trash2 class="size-3.5" />
												</button>
											</div>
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
