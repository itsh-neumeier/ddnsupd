# DNSupd rename and scoped UniFi DynDNS2 API

## Objective and decisions

The user renamed the product from DDNSupd to DNSupd and requested a service
similar to 0xFelix/hetzner-dnsapi-proxy. They explicitly selected **only DynDNS2
for routers**, then clarified the built-in UniFi DDNS client updating Hetzner.
ACME, DirectAdmin and generic records are outside this increment. No reference
source was copied; its README was consulted for protocol behavior.

Human-facing names, current documentation and the release display title now
use DNSupd. Preserve DDNSUPD_* variables, crates, service/image/repository names,
cookies, preferences and backup envelope/file signatures for compatibility.
No remote repository rename, push, tag or image publication was performed.
Published 0.1.2 does not contain this feature; docs distinguish source builds.

## Implementation

- External GET /nic/update on the existing web port, HTTP Basic with a dedicated
  UUID username and random 64-character password. Require explicit public myip;
  never infer a home WAN address from the hosted server or reverse proxy.
- Administrator-only /api/v1/api-clients GET/POST/DELETE with session, exact
  Origin and CSRF on mutations. Grants bind one Hetzner account, zone ID/name
  and exact relative name, with 1–365 day expiry. Only the password digest is
  stored; creation returns the secret once. Revocation and provider disabling
  serialize with in-flight writes. Audit never contains credentials or URLs.
- Existing provider cooldown/suspension, backup maintenance and zone advisory
  locks apply. Active local bindings and queued/running jobs block a competing
  router writer. A bounded peer-IP limiter groups IPv6 by /64 and ignores
  forwarded headers. Browser Origin / Fetch Metadata calls are rejected.
- Private Go POST /v1/proxy reuses Hetzner reconciliation, primary-zone checking,
  explicit missing-record creation, sibling ambiguity protection and read-back
  verification. IPv4 targets A, IPv6 AAAA. Uncertain writes return no success.
- Migration 20261230120100_api_clients.sql adds router grants and latest result.
  Encrypted backup includes grants; restore disables all logins. Previous
  released schema 20261103000003 snapshots get an empty clients table upgrade.
- Svelte administration component creates/revokes logins, shows expiry/latest
  check and UniFi configuration help. Revocation uses a styled dialog.
- ADR 0009, DE/EN UniFi guides, data model, feature matrix and OpenAPI updated.
  Public UniFi gateway/firmware acceptance remains untested. No live DNS test
  was performed; QA engine has no provider egress.

## Dependency maintenance and evidence

Current dependency audits exposed issues in the old lockfiles. Updated Vite to
8.4.6, serde_json to 1.0.157 and url to 2.5.9 (form_urlencoded 1.2.3). No audit
suppression was added. npm audit is clean; RustSec reports zero active findings.
The optional inactive SQLx MySQL rsa and SQLite packages remain reported by the
existing graph-aware checker. No cryptographic analysis was undertaken.

Passed: Rust format/Clippy/workspace tests (10 tests); Go race tests/vet and
runtime image build; frontend type check/Prettier/static build; 58 isolated
integration checks; 33 new DynDNS2 checks; 30 management checks; scheduled IPv6
smoke; cross-key fresh-instance restore and confirmed replacement with client
disabling; documentation consistency and generated-runtime-secret checks.
Browser suite passed, including one-time login creation, a router-style update,
styled revocation/cancel, secret clearing, DNSupd title, 30 responsive theme
views, keyboard behavior and no runtime/CSP/native-popup errors. Initial browser
harness issues (checking title before hydration and selecting an account with
a deliberate fixture cooldown) were corrected without weakening those checks.

Local ddnsupd-dev was updated using the tested app and real Go engine images.
A private pre-migration PostgreSQL dump was saved under .local (not committed).
All three services are healthy, /readyz returns 200, unauthenticated /nic/update
returns 401, migration 20261230120100 succeeded and no production router login
was created. Existing settings and deployment identifiers were retained.
The QA stacks were stopped without deleting volumes. The local portal at
http://localhost:18081 needs a reload to show Administration → DynDNS2 / UniFi.

Next: configure a reachable HTTPS endpoint, provision an exact-host router
login, pause any competing local checks, then let the user test their UniFi
gateway. Publication of a new feature release has not been performed. The
previous-release backup upgrade is implemented but has no separate archived
v0.1.2 integration fixture; new-schema round-trip recovery was tested.

## Local QA

Fresh source project ddnsupd-qa-unifi uses .local/qa-unifi.env, port 18085.
Restore project ddnsupd-qa-unifi-restore uses its matching private env, port
18086. Intermediate project ddnsupd-qa-dyndns was stopped; its disposable volume
was retained. Never use its unpublished intermediate migration as production
history. Real ddnsupd-dev data, configuration and secrets must be preserved.


## Follow-up: dedicated page and gateway token lifecycle

The user asked for a separate sidebar entry instead of Administration and
clarified that multiple UniFi gateways support HTTPS but cannot call Hetzner's
JSON API directly. Implemented the DynDNS2 API page at ?view=dyndns, restricted
to administrators with tokens.manage. It includes a built-in dyndns Server
field (host only) and separate Custom-profile URL guidance.

Added full metadata/scope/validity editing, token replacement, explicit POST
revocation and permanent DELETE removal. Rotation changes the digest, returns
the replacement once and reactivates an unexpired login; old secrets fail.
Editing renews validity from save, preserves the password and revoked state,
and clears last-result context. External calls now lock the grant before
reading scope to serialize concurrent edits, revocations and replacements.
No migration or new runtime environment variable is needed.

The overview shows gateway name/ID, provider, DNS name, expiry and latest
check. Every mutation is administrator/Origin/CSRF checked and audited;
replacement, revocation and deletion use styled confirmation dialogs.
Frontend type check, formatting and build passed; Rust format/Clippy/tests
passed; all 51 expanded API tests passed, including independent gateways,
permission denial, scope changes, old-token rejection and permanent deletion.
The browser suite now navigates through the new sidebar entry, checks that
Administration no longer contains the router component, exercises edit/rotate/
delete, and checks 36 responsive theme views. Final browser/deploy results
follow below.

Each gateway uses the common reachable HTTPS service hostname, its own UUID
username and API token as the DynDNS2 password, and its own exact DNS hostname.
For trmnl.neumeier.cloud, zone=neumeier.cloud and relative name=trmnl. The actual
public DNSupd service hostname has not been supplied; do not invent one or
publish a DNS record to provide it. Existing source publication constraints
remain unchanged.


Final follow-up result: the expanded browser suite passed all gateway lifecycle
steps and 36 responsive theme views with no browser/CSP/native-popup errors.
The final app image includes all 39 documented OpenAPI operations. Updated
only the real local API container with --no-deps, retaining the existing engine,
DB, credentials and records. Readiness is 200; the served immutable page bundle
contains the dedicated DynDNS2 API page and explicit rotate/revoke routes.
The QA source stack was stopped with its volumes retained. Existing browser
tabs require a full reload; direct page is http://localhost:18081/?view=dyndns.
No live provider update, gateway login creation in the real instance, remote
publication or extra release was performed in this follow-up.


## Follow-up: public reverse-proxy service origin

Added the public service address form at the top of DynDNS2 API. Administrators
can persist a bare domain or HTTPS origin with optional port. It is normalized
and used for both generated UniFi server values independently of the browser
address. Empty falls back to the configured application origin. The setting
never fetches a URL, changes the portal/CSRF origin, creates DNS or configures a
proxy. Credentials, paths, query strings, fragments, non-HTTPS explicit schemes
and malformed input are rejected. Saves are administrator/Origin/CSRF checked
and audited through GET/PUT /api/v1/dyndns-settings.

Migration 20261230180100_dyndns_service_settings.sql adds the singleton table.
Encrypted snapshots include it. Snapshots at either previously accepted schema
upgrade with the missing empty table(s). Existing published migrations remain
unchanged. API docs now contain 41 operations; DE/EN guides and ADR 0009 explain
service-origin configuration separately from the portal origin.

Verification passed: Rust format/Clippy and 11 workspace tests; frontend type
check/Prettier/static build; 58 fresh integration checks; 64 expanded DynDNS2
checks including URL normalization, denial, persistence, clearing and unchanged
session origin; browser save/reload/derived server checks plus gateway lifecycle
and 36 responsive theme views; encrypted fresh-instance and replacement restore
including the saved public origin; documentation and runtime-secret checks.
Fresh restore PostgreSQL needed extra initialization time before its health
check became ready; retry succeeded without resetting data or changing config.

QA used ddnsupd-qa-public-url (.local/qa-public-url.env, port 18085) and
 ddnsupd-qa-public-restore (.local/qa-public-restore.env, port 18087); test volumes
are retained. The local developer API was updated with --no-deps after a private
pre-change PostgreSQL dump under .local. Readiness is 200, the served bundle
contains the new settings control, and the migration succeeded. No real public
service URL was set (table empty, configured origin fallback). Users must enter
their actual reachable HTTPS service hostname and reload existing browser tabs.
No external provider writes, proxy changes, repository pushes or release
publication were performed for this follow-up.
