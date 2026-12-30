# ADR 0009: Scoped DynDNS2 router service

- Status: Implemented; live UniFi and provider acceptance remain separate
- Decision: The user requested the built-in UniFi DDNS client with Hetzner.

DNSupd exposes `GET /nic/update` on the existing web port. It accepts HTTP
Basic authentication with a dedicated random router login, not a portal
password, session cookie, setup token or Hetzner token. Administrators provision
one exact provider/zone/name grant per login on the DynDNS2 API page. Secrets are returned
only at creation, stored as SHA-256 digests and expire after 1–365 days.
Names are ASCII DNS names; case and a trailing dot are normalized. Wildcard
grants, multiple hostnames and arbitrary provider URLs are not accepted.

Each call requires `hostname` and an explicit public `myip`. IPv4 selects A;
IPv6 selects AAAA. Requiring `myip` avoids accidentally publishing a reverse
proxy's address. Neither forwarding headers nor the server's discovery sources
are used as the router's IP. Machine requests with browser Origin or Fetch
Metadata headers are rejected. The limiter uses the actual socket peer,
groups IPv6 by /64 and has a bounded process-local map (120 requests/minute;
restarts clear it). Behind a proxy this budget is shared by its clients.

Rust owns credential scope, provider state, backup maintenance, audit and the
same zone advisory lock used by scheduled workers. Disabled/suspended accounts
and persisted provider cooldowns block router calls. Enabled local bindings or
queued/running jobs for the same provider/name/type prevent a second writer.
An in-flight call holds the client and provider row locks; revocation completes
after that call. A database heartbeat cancels provider work on connection loss.

The private Go `/v1/proxy` contract reuses the existing Hetzner reconciliation
adapter. It checks the zone, reads before writing and verifies the result.
Missing A/AAAA records are created explicitly as part of this router workflow.
Ambiguous multi-value RRSets are rejected rather than reduced to one address.
Existing TTLs are preserved and new RRSets inherit the provider default.
Uncertain writes are not reported as success; the next call reads again.

Responses use DynDNS2 tokens: `good`, `nochg`, `badauth`, `nohost`,
`notfqdn`, `abuse` and `911`. Provider response bodies never reach clients.
Checks and login creation/revocation are audited without passwords or query
strings. The portal shows the latest attempted check and verified IP.

Backups include the router grants and hashed secrets inside the encrypted
archive. Restoring disables every grant; an administrator must create a new
login before a restored instance can accept updates. Previous v0.1.2 snapshots
are upgraded with an empty clients table; unrelated schema versions still fail.

Protocol inspiration: [hetzner-dnsapi-proxy](https://github.com/0xFelix/hetzner-dnsapi-proxy).
No source from that project was copied. ACME, DirectAdmin, generic records,
IP-only authorization and a legacy Hetzner API emulation are outside this task.

The product name is DNSupd. Existing environment keys, crate/service/image
names, GitHub URL, cookies, browser preferences and archive signatures remain
compatible. Renaming deployment identifiers would require a separate migration.


## Gateway administration follow-up

The user clarified that gateways support HTTPS but need DynDNS2 GET rather
than Hetzner JSON. The service is now a dedicated sidebar page, DynDNS2 API
(`?view=dyndns`), visible to administrators with tokens.manage.

PATCH /api-clients/{id} edits the account/name/exact DNS scope and renews the
1–365 day validity from saving; it preserves revoked state and the password.
POST /api-clients/{id}/revoke disables a login. POST /api-clients/{id}/rotate
replaces the secret and reactivates an unexpired login; the old secret never
works again and the expiry remains unchanged. DELETE /api-clients/{id} now
permanently deletes the login. All operations require administrator, Origin,
CSRF and an audit record. The API was not published before this adjustment.
The external call locks its grant before reading scope, so a concurrent edit,
revocation, replacement or deletion cannot race a write with stale scope.

The overview shows identity, provider, DNS name, expiry and latest check.
Destructive actions and replacement use styled confirmation dialogs. Editing,
revocation and deletion never enqueue an unsolicited provider mutation.
Each gateway should have its own hostname and credentials; the service URL
can be shared by all gateways. No additional proxy or agent is needed.


## Public service origin behind a reverse proxy

The advertised router service origin is an administrator-managed PostgreSQL
singleton, exposed through GET/PUT /dyndns-settings. Mutations require the
existing administrator, Origin and CSRF checks and emit an audit event. Bare
hostnames normalize to HTTPS; credentials, non-root paths, queries, fragments,
whitespace and non-HTTPS explicit schemes are rejected. Saving never fetches
that URL and cannot redirect provider traffic or change the portal's configured
origin, cookie/CSRF policy or reverse-proxy rules. Forwarded Host headers are
not trusted to derive it. Empty uses the fixed configured application origin.

The portal derives both the built-in UniFi server authority and Custom-profile
update template from the effective service origin. Configuration is shared by
all administrators, survives browser reload and is included in encrypted
backups. Migration 20261230180100_dyndns_service_settings.sql adds the singleton;
previously accepted snapshots also upgrade with an empty settings table.
