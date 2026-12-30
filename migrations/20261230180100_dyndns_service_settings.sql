CREATE TABLE dyndns_service_settings (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    public_url text NOT NULL CHECK (length(public_url) <= 2048)
);
