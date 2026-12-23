-- Append-only admin audit log (T5): records every control-plane mutation with principal,
-- action, target and outcome. Protected by least privilege and ENABLE ALWAYS triggers
-- matching operation_events, with a pinned search_path (F16).

CREATE TABLE audit_events (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    principal   text NOT NULL CHECK (length(principal) BETWEEN 1 AND 128),
    action      text NOT NULL CHECK (length(action) BETWEEN 1 AND 64),
    project     text CHECK (project IS NULL OR project ~ '^[a-z][a-z0-9]{2,19}$'),
    target_id   text CHECK (target_id IS NULL OR length(target_id) BETWEEN 1 AND 128),
    outcome     text NOT NULL CHECK (outcome IN ('accepted', 'replayed', 'refused')),
    detail      text CHECK (detail IS NULL OR length(detail) <= 512),
    at          timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX audit_events_recent ON audit_events (id DESC);
CREATE INDEX audit_events_by_project ON audit_events (project, id DESC)
    WHERE project IS NOT NULL;

CREATE FUNCTION refuse_audit_event_change() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog AS $$
BEGIN
    RAISE EXCEPTION 'audit_events is append-only (% refused)', TG_OP
        USING ERRCODE = 'insufficient_privilege';
END;
$$;
CREATE TRIGGER audit_events_append_only
    BEFORE UPDATE OR DELETE ON audit_events
    FOR EACH ROW EXECUTE FUNCTION refuse_audit_event_change();
CREATE TRIGGER audit_events_no_truncate
    BEFORE TRUNCATE ON audit_events
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_audit_event_change();

ALTER TABLE audit_events ENABLE ALWAYS TRIGGER audit_events_append_only;
ALTER TABLE audit_events ENABLE ALWAYS TRIGGER audit_events_no_truncate;

GRANT SELECT, INSERT ON audit_events TO platform_app;
