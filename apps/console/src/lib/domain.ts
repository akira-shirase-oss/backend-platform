// Pure domain helpers and API wire shapes for the Backend Platform console.
// Holds no authority and touches no database; mirrors platform-domain validation rules.

export type OperationState = 'pending' | 'running' | 'succeeded' | 'partial';

export type DerivedProjectStatus = 'converged' | 'reconciling' | 'partial' | 'pending' | 'drifted';

export interface DesiredSpec {
	databases?: string[];
	buckets?: string[];
	identity?: {
		clients: string[];
	} | null;
}

export interface ProjectListItem {
	project: string;
	desired_revision: number;
	desired_count: number;
	observed_count: number;
	latest_operation_id: string | null;
	latest_operation_state: OperationState | null;
	updated_at: string;
}

export interface ObservedResource {
	kind: string;
	provider_name: string;
	resource_id: string;
	operation_id: string;
	observed_at: string;
}

export interface StepView {
	position: number;
	kind: string;
	name: string;
	provider_name: string;
	status: string;
	attempts: number;
	resource_id: string | null;
	adopted: boolean | null;
	last_error: string | null;
}

export interface OperationSummary {
	id: string;
	project: string;
	revision: number;
	round: number;
	state: OperationState;
	status: string;
	created_at: string;
	updated_at: string;
	steps: StepView[];
}

export interface ProjectStatus {
	project: string;
	desired_revision: number;
	desired: DesiredSpec;
	observed: ObservedResource[];
	latest_operation: OperationSummary | null;
}

export interface OperationListItem {
	id: string;
	project: string;
	revision: number;
	round: number;
	state: OperationState;
	step_count: number;
	done_count: number;
	created_at: string;
	updated_at: string;
}

export interface OperationEvent {
	id: number;
	position: number | null;
	event: string;
	attempts: number | null;
	detail: string | null;
	lease_token: number | null;
	at: string;
}

export interface OperationCounts {
	pending: number;
	running: number;
	succeeded: number;
	partial: number;
}

export interface AuditEvent {
	id: number;
	principal: string;
	action: string;
	project: string | null;
	target_id: string | null;
	outcome: 'accepted' | 'replayed' | 'refused' | string;
	detail: string | null;
	at: string;
}

export interface AdmittedResponse {
	operation_id: string;
	revision: number;
	replayed: boolean;
	steps: number;
}

const PROJECT_ID_RE = /^[a-z][a-z0-9]{2,19}$/;
const LOGICAL_NAME_RE = /^[a-z][a-z0-9-]{0,31}$/;
const IDEMPOTENCY_KEY_RE = /^[\x21-\x7e]{1,128}$/;

export function validateProjectId(raw: string): string | null {
	const value = raw.trim();
	if (!value) return 'Project ID is required.';
	if (!PROJECT_ID_RE.test(value)) {
		return 'Project ID must start with a lowercase letter and be 3–20 lowercase letters or digits (e.g. shop, billing2).';
	}
	return null;
}

export function validateLogicalName(raw: string): string | null {
	const value = raw.trim();
	if (!LOGICAL_NAME_RE.test(value) || value.endsWith('-') || value.includes('--')) {
		return `Invalid resource name "${value}": use 1–32 lowercase letters, digits, or single hyphens.`;
	}
	return null;
}

export function validateIdempotencyKey(raw: string): string | null {
	const value = raw.trim();
	if (!value) return null;
	if (!IDEMPOTENCY_KEY_RE.test(value)) {
		return 'Idempotency-Key must be 1–128 printable ASCII characters with no spaces.';
	}
	return null;
}

export function parseCommaList(raw: string): string[] {
	return raw
		.split(',')
		.map((part) => part.trim())
		.filter((part) => part.length > 0);
}

export interface DesiredFormInput {
	databasesRaw: string;
	bucketsRaw: string;
	enableIdentity: boolean;
	clientsRaw: string;
}

export function buildDesiredPayload(input: DesiredFormInput): {
	spec: DesiredSpec | null;
	error: string | null;
} {
	const databases = parseCommaList(input.databasesRaw);
	const buckets = parseCommaList(input.bucketsRaw);
	const clients = input.enableIdentity ? parseCommaList(input.clientsRaw) : [];

	for (const list of [databases, buckets, clients]) {
		const seen = new Set<string>();
		for (const item of list) {
			const err = validateLogicalName(item);
			if (err) return { spec: null, error: err };
			if (seen.has(item)) {
				return { spec: null, error: `Duplicate resource name "${item}".` };
			}
			seen.add(item);
		}
	}

	const totalResources = databases.length * 2 + buckets.length + (input.enableIdentity ? 1 + clients.length : 0);
	if (totalResources === 0) {
		return {
			spec: null,
			error: 'Desired state must declare at least one database, bucket, or identity realm.',
		};
	}
	if (totalResources > 16) {
		return {
			spec: null,
			error: `Planned resource count (${totalResources}) exceeds the 16-resource per-project limit (each database creates a role + database).`,
		};
	}

	const spec: DesiredSpec = {
		databases,
		buckets,
		...(input.enableIdentity ? { identity: { clients } } : {}),
	};
	return { spec, error: null };
}

/** Derives honest fleet status from desired vs observed counts and the latest operation state. */
export function deriveProjectStatus(item: Pick<
	ProjectListItem,
	'desired_count' | 'observed_count' | 'latest_operation_state'
>): DerivedProjectStatus {
	if (item.latest_operation_state === 'partial') return 'partial';
	if (item.latest_operation_state === 'running') return 'reconciling';
	if (item.latest_operation_state === 'pending') return 'pending';
	if (item.latest_operation_state === 'succeeded') {
		return item.observed_count >= item.desired_count ? 'converged' : 'drifted';
	}
	return 'pending';
}

export function formatTimestamp(iso: string | null | undefined): string {
	if (!iso) return '—';
	const d = new Date(iso);
	if (Number.isNaN(d.getTime())) return iso;
	return d.toLocaleString(undefined, {
		month: 'short',
		day: 'numeric',
		hour: '2-digit',
		minute: '2-digit',
		second: '2-digit',
	});
}

export function formatRelativeTime(iso: string | null | undefined, nowMs = Date.now()): string {
	if (!iso) return 'never';
	const t = Date.parse(iso);
	if (Number.isNaN(t)) return iso;
	const diffSec = Math.max(0, Math.floor((nowMs - t) / 1000));
	if (diffSec < 5) return 'just now';
	if (diffSec < 60) return `${diffSec}s ago`;
	const diffMin = Math.floor(diffSec / 60);
	if (diffMin < 60) return `${diffMin}m ago`;
	const diffHr = Math.floor(diffMin / 60);
	if (diffHr < 24) return `${diffHr}h ago`;
	const diffDay = Math.floor(diffHr / 24);
	return `${diffDay}d ago`;
}
