"""UniFi/DynDNS2 compatibility against the network-isolated contract engine."""
import argparse
import base64
import hashlib
import http.cookiejar
import json
from pathlib import Path
import secrets
import subprocess
import urllib.error
import urllib.parse
import urllib.request

parser = argparse.ArgumentParser()
parser.add_argument("--env-file", default=".local/qa.env")
parser.add_argument("--project", default="ddnsupd-qa")
args = parser.parse_args()
fixture = json.loads(Path(args.env_file).with_name("qa-credentials.json").read_text())
origin = fixture["url"]
base = origin.replace("localhost", "127.0.0.1")
compose = ["docker", "compose", "--env-file", args.env_file, "-p", args.project,
           "-f", "docker-compose.yml", "-f", "docker-compose.dev.yml", "-f", "docker-compose.test.yml"]
opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
csrf = ""
checks = 0

def expect(condition, message):
    global checks
    assert condition, message
    checks += 1
    print("PASS", message, flush=True)

def sql(statement):
    return subprocess.check_output(compose + ["exec", "-T", "postgres", "psql", "-X", "-v", "ON_ERROR_STOP=1", "-U", "ddnsupd", "-d", "ddnsupd", "-tAc", statement], text=True).strip()

def request(path, method="GET", data=None, headers=None, session=True):
    hdr = {"Content-Type": "application/json"}
    if session:
        hdr.update({"Origin": origin, "X-CSRF-Token": csrf})
    hdr.update(headers or {})
    req = urllib.request.Request(base + path, method=method, headers=hdr, data=json.dumps(data).encode() if data is not None else None)
    try:
        response = opener.open(req, timeout=50) if session else urllib.request.urlopen(req, timeout=50)
    except urllib.error.HTTPError as error:
        response = error
    raw = response.read().decode()
    try:
        value = json.loads(raw)
    except ValueError:
        value = raw
    return response.status, value

status, login = request("/api/v1/auth/login", "POST", {"username": fixture["username"], "password": fixture["password"]})
assert status == 200
csrf = login["csrf_token"]
status, service_settings = request("/api/v1/dyndns-settings")
expect(status == 200 and service_settings["effective_url"], "public service settings return a configured fallback")
expect(request("/api/v1/dyndns-settings", "PUT", {"public_url": "https://dnsupd.example.org"}, {"X-CSRF-Token": ""})[0] == 403, "public service settings require CSRF")
for invalid_url in ("http://example.org", "https://user:pass@example.org", "https://example.org/nic/update", "https://example.org?token=secret", "https://example.org#fragment"):
    expect(request("/api/v1/dyndns-settings", "PUT", {"public_url": invalid_url})[0] == 400, "invalid service origin rejected")
status, configured = request("/api/v1/dyndns-settings", "PUT", {"public_url": "DNSUPD.EXAMPLE.ORG:8443"})
expect(status == 200 and configured["public_url"] == "https://dnsupd.example.org:8443", "bare public domain and port normalize to HTTPS")
expect(request("/api/v1/dyndns-settings")[1]["effective_url"] == "https://dnsupd.example.org:8443", "service URL persists independently of browser origin")
expect(request("/api/v1/auth/me")[0] == 200, "public service URL does not change session origin")
expect(request("/api/v1/dyndns-settings", "PUT", {"public_url": ""})[1]["effective_url"] == origin, "clearing service URL restores configured application origin")

suffix = secrets.token_hex(4)
status, provider = request("/api/v1/providers", "POST", {"kind": "hetznercloud", "name": "UniFi QA " + suffix, "token": "fixture-dyndns-token"})
assert status == 201
provider = provider["id"]
payload = {"name": "UniFi " + suffix, "provider_id": provider, "zone_remote_id": "testzone", "zone_name": "example.org", "record_name": "router-" + suffix, "expires_days": 90}
expect(request("/api/v1/api-clients", "POST", payload, {"X-CSRF-Token": ""})[0] == 403, "router login creation requires CSRF")
expect(request("/api/v1/api-clients", "POST", {**payload, "record_name": "*.example"})[0] == 400, "wildcard grants are rejected")
expect(request("/api/v1/api-clients", "POST", {**payload, "zone_remote_id": "../zones"})[0] == 400, "provider path injection rejected")
expect(request("/api/v1/api-clients", "POST", {**payload, "expires_days": 366})[0] == 400, "token lifetime is bounded")
status, credentials = request("/api/v1/api-clients", "POST", payload)
expect(status == 201, "administrator provisions a scoped UniFi login")
client = credentials["id"]
secret = credentials["secret"]
basic = "Basic " + base64.b64encode((client + ":" + secret).encode()).decode()
fqdn = payload["record_name"] + ".example.org"

viewer_password = secrets.token_urlsafe(24)
status, _ = request("/api/v1/users", "POST", {"username": "router-viewer-" + suffix, "password": viewer_password, "role_id": "00000000-0000-0000-0000-000000000004"})
assert status == 201
admin_opener, admin_csrf = opener, csrf
opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
status, viewer = request("/api/v1/auth/login", "POST", {"username": "router-viewer-" + suffix, "password": viewer_password})
assert status == 200
csrf = viewer["csrf_token"]
expect(request("/api/v1/dyndns-settings")[0] == 403, "viewer cannot read service settings")
expect(request("/api/v1/dyndns-settings", "PUT", {"public_url": "https://attacker.example.org"})[0] == 403, "viewer cannot change public service URL")
expect(request("/api/v1/api-clients")[0] == 403, "viewer cannot enumerate router logins")
expect(request("/api/v1/api-clients", "POST", payload)[0] == 403, "viewer cannot provision router logins")
expect(request("/api/v1/api-clients/" + client + "/revoke", "POST")[0] == 403, "viewer cannot revoke another login")
expect(request("/api/v1/api-clients/" + client, "PATCH", payload)[0] == 403, "viewer cannot edit another login")
expect(request("/api/v1/api-clients/" + client + "/rotate", "POST")[0] == 403, "viewer cannot rotate another token")
expect(request("/api/v1/api-clients/" + client, "DELETE")[0] == 403, "viewer cannot delete another login")
opener, csrf = admin_opener, admin_csrf

def update(ip="8.8.8.8", host=fqdn, auth=basic, **kwargs):
    query = urllib.parse.urlencode({"hostname": host, "myip": ip})
    return request("/nic/update?" + query, headers={"Authorization": auth, **kwargs}, session=False)

expect(secret not in json.dumps(request("/api/v1/api-clients")[1]), "saved passwords are never returned")
expect(sql("SELECT secret_hash FROM api_clients WHERE id='" + client + "'") == hashlib.sha256(secret.encode()).hexdigest(), "only the login digest is stored")
expect(update(auth="")[0] == 401, "anonymous DynDNS update rejected")
expect(update(auth="Basic !!!")[1] == "badauth", "malformed Basic credentials return badauth")
expect(update(auth="Basic " + base64.b64encode((client + ":" + "0" * 64).encode()).decode()) == (401, "badauth"), "incorrect router password rejected")
expect(update(host="other.example.org") == (200, "nohost"), "login cannot update another hostname")
expect(update(host="child." + fqdn) == (200, "nohost"), "exact-name grant does not include subdomains")
expect(update(ip="192.168.10.1")[1] == "notfqdn", "private address cannot reach provider")
expect(update(ip="fe80::1")[1] == "notfqdn", "link-local IPv6 cannot reach provider")
expect(update(**{"Origin": "https://attacker.invalid"})[0] == 403, "browser-origin requests cannot use machine credentials")
expect(update(**{"Sec-Fetch-Mode": "navigate"})[0] == 403, "browser navigation cannot mutate DNS")
expect(update() == (200, "good 8.8.8.8"), "UniFi-style request updates or creates an A record")
expect(update() == (200, "nochg 8.8.8.8"), "verified unchanged record returns nochg")
expect(update(host=fqdn.upper() + ".") == (200, "nochg 8.8.8.8"), "DNS names compare without case or trailing-dot differences")
expect(update(ip="2606:4700:4700::1111") == (200, "good 2606:4700:4700::1111"), "IPv6 updates the separate AAAA record")
expect(update(ip="2606:4700:4700:0:0:0:0:1111")[1].startswith("nochg"), "equivalent IPv6 addresses do not cause writes")
expect(sql("SELECT count(*) FROM audit_logs WHERE object_id='" + client + "' AND action='api_client.dns_verified'") == "5", "successful checks are audited")
expect(request("/api/v1/api-clients")[1]["items"][0]["last_outcome"] == "verified", "portal reports the latest verified result")

record = {"provider_id": provider, "zone_remote_id": "testzone", "zone_name": "example.org", "name": payload["record_name"], "record_type": "A", "manual_ip": "8.8.8.8", "active": False, "interval_seconds": 300}
status, bound = request("/api/v1/records", "POST", record)
assert status == 201, (status, bound)
sql("UPDATE dns_records SET active=true,next_check=now()+interval '1 day' WHERE id='" + bound["id"] + "'")
expect(update()[0] == 409, "router cannot overwrite an automatically managed record")
sql("UPDATE dns_records SET active=false WHERE id='" + bound["id"] + "'")
sql("UPDATE providers SET blocked_until=now()+interval '1 day' WHERE id='" + provider + "'")
expect(update() == (429, "abuse"), "router respects persisted provider cooldown")
sql("UPDATE providers SET blocked_until=NULL WHERE id='" + provider + "'")
sql("UPDATE api_clients SET expires_at=now()-interval '1 second' WHERE id='" + client + "'")
expect(update() == (401, "badauth"), "expired router login rejected")
sql("UPDATE api_clients SET expires_at=now()+interval '1 day' WHERE id='" + client + "'")
expect(request("/api/v1/api-clients/" + client + "/revoke", "POST", headers={"X-CSRF-Token": ""})[0] == 403, "revocation requires CSRF")
expect(request("/api/v1/api-clients/" + client + "/revoke", "POST")[0] == 200, "router login can be revoked")
expect(update() == (401, "badauth"), "revoked router login is unusable immediately")
expect(secret not in sql("SELECT string_agg(action,' ') FROM audit_logs"), "password does not enter audit messages")
expect(request("/api/v1/api-clients/" + client + "/rotate", "POST", headers={"X-CSRF-Token": ""})[0] == 403, "token replacement requires CSRF")
status, rotated = request("/api/v1/api-clients/" + client + "/rotate", "POST")
expect(status == 200 and rotated["secret"] != secret, "replacement returns a fresh token once")
new_basic = "Basic " + base64.b64encode((client + ":" + rotated["secret"]).encode()).decode()
expect(update() == (401, "badauth"), "replaced token remains invalid after reactivation")
expect(update(auth=new_basic)[0] == 200, "replacement token permits a new router report")
changed = {**payload, "name": "Edited gateway " + suffix, "record_name": "moved-" + suffix}
expect(request("/api/v1/api-clients/" + client, "PATCH", changed, {"X-CSRF-Token": ""})[0] == 403, "editing requires CSRF")
expect(request("/api/v1/api-clients/" + client, "PATCH", {**changed, "record_name": "*.example"})[0] == 400, "editing cannot introduce wildcard scope")
expect(request("/api/v1/api-clients/" + client, "PATCH", changed)[0] == 200, "gateway name, DNS scope and validity can be edited")
expect(update(auth=new_basic) == (200, "nohost"), "old DNS scope stops working immediately after editing")
expect(update(auth=new_basic, host=changed["record_name"] + ".example.org")[0] == 200, "edited login can update its new DNS scope")
second_payload = {**payload, "name": "Second gateway " + suffix, "record_name": "second-" + suffix}
status, second = request("/api/v1/api-clients", "POST", second_payload)
assert status == 201
second_basic = "Basic " + base64.b64encode((second["id"] + ":" + second["secret"]).encode()).decode()
expect(update(auth=second_basic, host=second_payload["record_name"] + ".example.org")[0] == 200, "a second gateway has independent credentials")
expect(update(auth=second_basic, host=changed["record_name"] + ".example.org") == (200, "nohost"), "gateway two cannot modify gateway one's hostname")
expect(request("/api/v1/api-clients/" + client, "DELETE", headers={"X-CSRF-Token": ""})[0] == 403, "permanent deletion requires CSRF")
expect(request("/api/v1/api-clients/" + client, "DELETE")[0] == 200, "gateway login can be deleted permanently")
expect(not any(row["id"] == client for row in request("/api/v1/api-clients")[1]["items"]), "deleted gateway disappears from the overview")
expect(update(auth=new_basic, host=changed["record_name"] + ".example.org") == (401, "badauth"), "deleted token cannot update DNS")

# Keep one enabled client in the backup fixture; restore must disable it.
assert request("/api/v1/api-clients", "POST", {**payload, "name": "Backup router login"})[0] == 201
print(f"PASS {checks} DynDNS2 integration checks")
