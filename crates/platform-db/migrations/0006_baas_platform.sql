-- BaaS data plane tables: per-project API keys & settings, typed collections & records,
-- per-project end-user authentication & sessions, object storage buckets & file metadata,
-- outbound webhooks & delivery log, and append-only API request logs.
--
-- Owned by `platform_owner`; runtime role `platform_app` receives least-privilege grants
-- (and append-only SELECT/INSERT on `baas_request_logs`).

CREATE TABLE baas_project_settings (
    project      text PRIMARY KEY REFERENCES desired_states (project) ON DELETE CASCADE,
    jwt_secret   text NOT NULL CHECK (length(jwt_secret) >= 32),
    allow_signup boolean NOT NULL DEFAULT true,
    site_url     text NOT NULL DEFAULT '',
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE baas_api_keys (
    id           uuid PRIMARY KEY,
    project      text NOT NULL REFERENCES desired_states (project) ON DELETE CASCADE,
    name         text NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
    role         text NOT NULL CHECK (role IN ('anon', 'service_role')),
    key_prefix   text NOT NULL CHECK (length(key_prefix) BETWEEN 8 AND 32),
    key_hash     text NOT NULL UNIQUE,
    created_at   timestamptz NOT NULL DEFAULT now(),
    revoked_at   timestamptz,
    last_used_at timestamptz
);
CREATE INDEX baas_api_keys_by_project ON baas_api_keys (project, created_at DESC);

CREATE TABLE baas_collections (
    id         uuid PRIMARY KEY,
    project    text NOT NULL REFERENCES desired_states (project) ON DELETE CASCADE,
    name       text NOT NULL CHECK (name ~ '^[a-z][a-z0-9_]{0,62}$'),
    columns    jsonb NOT NULL DEFAULT '[]'::jsonb,
    rules      jsonb NOT NULL DEFAULT '{"list":"authenticated","view":"authenticated","create":"authenticated","update":"owner","delete":"owner"}'::jsonb,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (project, name)
);
CREATE INDEX baas_collections_by_project ON baas_collections (project, name);

CREATE TABLE baas_records (
    id            uuid PRIMARY KEY,
    project       text NOT NULL REFERENCES desired_states (project) ON DELETE CASCADE,
    collection_id uuid NOT NULL REFERENCES baas_collections (id) ON DELETE CASCADE,
    owner_id      uuid,
    data          jsonb NOT NULL DEFAULT '{}'::jsonb,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX baas_records_by_collection ON baas_records (project, collection_id, created_at DESC);
CREATE INDEX baas_records_by_owner ON baas_records (collection_id, owner_id);
CREATE INDEX baas_records_data_gin ON baas_records USING gin (data);

CREATE TABLE baas_users (
    id             uuid PRIMARY KEY,
    project        text NOT NULL REFERENCES desired_states (project) ON DELETE CASCADE,
    email          text NOT NULL CHECK (length(email) BETWEEN 3 AND 254),
    password_hash  text NOT NULL,
    name           text NOT NULL DEFAULT '',
    role           text NOT NULL DEFAULT 'authenticated'
                   CHECK (role IN ('authenticated', 'admin')),
    metadata       jsonb NOT NULL DEFAULT '{}'::jsonb,
    disabled       boolean NOT NULL DEFAULT false,
    email_verified boolean NOT NULL DEFAULT false,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    last_sign_in_at timestamptz,
    UNIQUE (project, email)
);
CREATE INDEX baas_users_by_project ON baas_users (project, created_at DESC);

CREATE TABLE baas_sessions (
    id                 uuid PRIMARY KEY,
    project            text NOT NULL REFERENCES desired_states (project) ON DELETE CASCADE,
    user_id            uuid NOT NULL REFERENCES baas_users (id) ON DELETE CASCADE,
    refresh_token_hash text NOT NULL UNIQUE,
    user_agent         text NOT NULL DEFAULT '',
    created_at         timestamptz NOT NULL DEFAULT now(),
    expires_at         timestamptz NOT NULL,
    revoked_at         timestamptz
);
CREATE INDEX baas_sessions_by_user ON baas_sessions (project, user_id, created_at DESC);

CREATE TABLE baas_buckets (
    id                 uuid PRIMARY KEY,
    project            text NOT NULL REFERENCES desired_states (project) ON DELETE CASCADE,
    name               text NOT NULL CHECK (name ~ '^[a-z0-9][a-z0-9-]{1,61}[a-z0-9]$'),
    public             boolean NOT NULL DEFAULT false,
    max_file_bytes     bigint NOT NULL DEFAULT 10485760
                       CHECK (max_file_bytes BETWEEN 1024 AND 52428800),
    allowed_mime_types jsonb NOT NULL DEFAULT '[]'::jsonb,
    created_at         timestamptz NOT NULL DEFAULT now(),
    UNIQUE (project, name)
);
CREATE INDEX baas_buckets_by_project ON baas_buckets (project, name);

CREATE TABLE baas_files (
    id           uuid PRIMARY KEY,
    project      text NOT NULL REFERENCES desired_states (project) ON DELETE CASCADE,
    bucket_id    uuid NOT NULL REFERENCES baas_buckets (id) ON DELETE CASCADE,
    object_path  text NOT NULL CHECK (length(object_path) BETWEEN 1 AND 512),
    content_type text NOT NULL,
    size_bytes   bigint NOT NULL CHECK (size_bytes >= 0),
    sha256       text NOT NULL,
    storage_key  text NOT NULL UNIQUE,
    owner_id     uuid,
    created_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (bucket_id, object_path)
);
CREATE INDEX baas_files_by_bucket ON baas_files (project, bucket_id, created_at DESC);

CREATE TABLE baas_webhooks (
    id         uuid PRIMARY KEY,
    project    text NOT NULL REFERENCES desired_states (project) ON DELETE CASCADE,
    name       text NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
    url        text NOT NULL CHECK (length(url) BETWEEN 8 AND 1024),
    events     jsonb NOT NULL DEFAULT '["*"]'::jsonb,
    secret     text NOT NULL CHECK (length(secret) >= 16),
    enabled    boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX baas_webhooks_by_project ON baas_webhooks (project, created_at DESC);

CREATE TABLE baas_webhook_deliveries (
    id              uuid PRIMARY KEY,
    webhook_id      uuid NOT NULL REFERENCES baas_webhooks (id) ON DELETE CASCADE,
    project         text NOT NULL REFERENCES desired_states (project) ON DELETE CASCADE,
    event_type      text NOT NULL,
    payload         jsonb NOT NULL,
    status          text NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending', 'delivered', 'failed')),
    attempts        smallint NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    response_status integer,
    last_error      text,
    created_at      timestamptz NOT NULL DEFAULT now(),
    delivered_at    timestamptz
);
CREATE INDEX baas_webhook_deliveries_pending ON baas_webhook_deliveries (created_at)
    WHERE status = 'pending';
CREATE INDEX baas_webhook_deliveries_by_project ON baas_webhook_deliveries (project, created_at DESC);

-- Append-only API request log for the Studio Logs & Explorer tab.
CREATE TABLE baas_request_logs (
    id         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    project    text NOT NULL REFERENCES desired_states (project) ON DELETE CASCADE,
    method     text NOT NULL,
    path       text NOT NULL,
    status     smallint NOT NULL,
    latency_ms integer NOT NULL CHECK (latency_ms >= 0),
    auth_role  text NOT NULL,
    user_id    uuid,
    at         timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX baas_request_logs_by_project ON baas_request_logs (project, id DESC);

CREATE FUNCTION refuse_baas_request_log_change() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog
AS $$
BEGIN
    RAISE EXCEPTION 'baas_request_logs is append-only (% refused)', TG_OP
        USING ERRCODE = 'insufficient_privilege';
END;
$$;
CREATE TRIGGER baas_request_logs_append_only
    BEFORE UPDATE OR DELETE ON baas_request_logs
    FOR EACH ROW EXECUTE FUNCTION refuse_baas_request_log_change();
CREATE TRIGGER baas_request_logs_no_truncate
    BEFORE TRUNCATE ON baas_request_logs
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_baas_request_log_change();

GRANT SELECT, INSERT, UPDATE, DELETE ON
    baas_project_settings,
    baas_api_keys,
    baas_collections,
    baas_records,
    baas_users,
    baas_sessions,
    baas_buckets,
    baas_files,
    baas_webhooks,
    baas_webhook_deliveries
    TO platform_app;

GRANT SELECT, INSERT ON baas_request_logs TO platform_app;

ALTER TABLE baas_request_logs ENABLE ALWAYS TRIGGER baas_request_logs_append_only;
ALTER TABLE baas_request_logs ENABLE ALWAYS TRIGGER baas_request_logs_no_truncate;
