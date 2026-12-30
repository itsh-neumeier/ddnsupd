CREATE TABLE api_clients (
    id uuid PRIMARY KEY,
    name text NOT NULL CHECK (length(name) BETWEEN 1 AND 120),
    created_by uuid NOT NULL REFERENCES users(id),
    provider_id uuid NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
    zone_remote_id text NOT NULL,
    zone_name text NOT NULL,
    record_name text NOT NULL,
    purpose text NOT NULL CHECK (purpose = 'dyndns'),
    secret_hash text NOT NULL,
    enabled boolean NOT NULL DEFAULT true,
    expires_at timestamptz NOT NULL,
    last_used timestamptz,
    last_ip text NOT NULL DEFAULT '',
    last_outcome text NOT NULL DEFAULT 'pending',
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX api_clients_provider ON api_clients(provider_id);
