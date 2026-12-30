//! External compatibility API. Dedicated, revocable credentials grant one
//! exact name and purpose; provider secrets never leave the private engine.
use super::{ApiError, Result, auth, bad, forbidden, internal, log};
use crate::State;
use axum::{
    Json, Router,
    extract::{ConnectInfo, Path, Query, Request, State as AppState},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ddnsupd_core::{decrypt, digest, public_ip, token, valid_name};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(super) fn management() -> Router<Arc<State>> {
    Router::new()
        .route("/dyndns-settings", get(settings).put(save_settings))
        .route("/api-clients", get(list).post(create))
        .route(
            "/api-clients/{id}",
            axum::routing::patch(edit).delete(remove),
        )
        .route("/api-clients/{id}/revoke", axum::routing::post(revoke))
        .route("/api-clients/{id}/rotate", axum::routing::post(rotate))
}
pub(crate) fn external() -> Router<Arc<State>> {
    Router::new()
        .route("/nic/update", get(handle))
        .layer(axum::middleware::from_fn(super::backup::while_available))
}

async fn administrator(s: &State, h: &HeaderMap, mutate: bool) -> Result<super::User> {
    let user = auth(s, h, "tokens.manage", mutate).await?;
    if !user.admin {
        return Err(forbidden());
    }
    Ok(user)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ServiceSettings {
    public_url: String,
}
fn normalize_public_url(value: &str) -> Result<String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(String::new());
    }
    let invalid = || ApiError(StatusCode::BAD_REQUEST, "invalid_service_url");
    if value.len() > 2048
        || value.starts_with('/')
        || value.contains(['\\', '@'])
        || value.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(invalid());
    }
    let candidate = if value.contains("://") {
        value.to_string()
    } else {
        format!("https://{value}")
    };
    let url = reqwest::Url::parse(&candidate).map_err(|_| invalid())?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(invalid());
    }
    Ok(url.as_str().trim_end_matches('/').to_string())
}
fn settings_response(public_url: String, s: &State) -> Json<Value> {
    let effective = if public_url.is_empty() {
        s.origin.clone()
    } else {
        public_url.clone()
    };
    Json(json!({"public_url":public_url,"effective_url":effective}))
}
async fn settings(AppState(s): AppState<Arc<State>>, h: HeaderMap) -> Result<Json<Value>> {
    administrator(&s, &h, false).await?;
    let value: Option<String> =
        sqlx::query_scalar("SELECT public_url FROM dyndns_service_settings WHERE singleton")
            .fetch_optional(&s.pool)
            .await?;
    Ok(settings_response(value.unwrap_or_default(), &s))
}
async fn save_settings(
    AppState(s): AppState<Arc<State>>,
    h: HeaderMap,
    Json(input): Json<ServiceSettings>,
) -> Result<Json<Value>> {
    let user = administrator(&s, &h, true).await?;
    let value = normalize_public_url(&input.public_url)?;
    let mut tx = s.pool.begin().await?;
    sqlx::query("INSERT INTO dyndns_service_settings(singleton,public_url) VALUES(true,$1) ON CONFLICT(singleton) DO UPDATE SET public_url=excluded.public_url").bind(&value).execute(&mut *tx).await?;
    log(&mut tx, user.id, "dyndns.service_url_changed", None).await?;
    tx.commit().await?;
    Ok(settings_response(value, &s))
}
async fn list(AppState(s): AppState<Arc<State>>, h: HeaderMap) -> Result<Json<Value>> {
    administrator(&s, &h, false).await?;
    let rows=sqlx::query("SELECT to_jsonb(c)-'secret_hash' AS item FROM api_clients c ORDER BY created_at DESC LIMIT 200").fetch_all(&s.pool).await?;
    Ok(Json(
        json!({"items":rows.iter().map(|r|r.get::<Value,_>("item")).collect::<Vec<_>>()}),
    ))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewClient {
    name: String,
    provider_id: Uuid,
    zone_remote_id: String,
    zone_name: String,
    record_name: String,
    expires_days: i32,
}
async fn create(
    AppState(s): AppState<Arc<State>>,
    h: HeaderMap,
    Json(mut input): Json<NewClient>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = administrator(&s, &h, true).await?;
    validate_scope(&mut input)?;
    let mut tx = s.pool.begin().await?;
    supported_provider(&mut tx, input.provider_id).await?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM api_clients")
        .fetch_one(&mut *tx)
        .await?;
    if count >= 200 {
        return Err(ApiError(StatusCode::CONFLICT, "client_limit"));
    }
    let id = Uuid::new_v4();
    let secret = token();
    sqlx::query("INSERT INTO api_clients(id,name,created_by,provider_id,zone_remote_id,zone_name,record_name,purpose,secret_hash,expires_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,now()+make_interval(days=>$10))").bind(id).bind(input.name.trim()).bind(user.id).bind(input.provider_id).bind(&input.zone_remote_id).bind(&input.zone_name).bind(&input.record_name).bind("dyndns").bind(digest(&secret)).bind(input.expires_days).execute(&mut *tx).await?;
    log(&mut tx, user.id, "api_client.created", Some(id)).await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"id":id,"username":id,"secret":secret})),
    ))
}
fn validate_scope(input: &mut NewClient) -> Result<()> {
    input.zone_name = input.zone_name.trim_end_matches('.').to_ascii_lowercase();
    input.record_name = input.record_name.trim_end_matches('.').to_ascii_lowercase();
    if input.name.trim().is_empty()
        || input.name.len() > 120
        || !valid_name(&input.zone_name, false)
        || !(1..=365).contains(&input.expires_days)
        || input.zone_remote_id.is_empty()
        || input.zone_remote_id.len() > 128
        || !input
            .zone_remote_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        || (input.record_name != "@" && !valid_name(&input.record_name, false))
        || input.zone_name.len() + input.record_name.len() + 1 > 253
    {
        return Err(bad());
    }
    Ok(())
}
async fn supported_provider(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
) -> Result<()> {
    let supported: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM providers WHERE id=$1 AND kind='hetznercloud' AND enabled)",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await?;
    if !supported {
        return Err(bad());
    }
    Ok(())
}
async fn edit(
    AppState(s): AppState<Arc<State>>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(mut input): Json<NewClient>,
) -> Result<Json<Value>> {
    let user = administrator(&s, &h, true).await?;
    validate_scope(&mut input)?;
    let mut tx = s.pool.begin().await?;
    supported_provider(&mut tx, input.provider_id).await?;
    let changed=sqlx::query("UPDATE api_clients SET name=$2,provider_id=$3,zone_remote_id=$4,zone_name=$5,record_name=$6,expires_at=now()+make_interval(days=>$7),last_ip='',last_outcome='pending',last_used=NULL WHERE id=$1").bind(id).bind(input.name.trim()).bind(input.provider_id).bind(input.zone_remote_id).bind(input.zone_name).bind(input.record_name).bind(input.expires_days).execute(&mut *tx).await?;
    if changed.rows_affected() == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "not_found"));
    }
    log(&mut tx, user.id, "api_client.edited", Some(id)).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
async fn remove(
    AppState(s): AppState<Arc<State>>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let user = administrator(&s, &h, true).await?;
    let mut tx = s.pool.begin().await?;
    let changed = sqlx::query("DELETE FROM api_clients WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if changed.rows_affected() == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "not_found"));
    }
    log(&mut tx, user.id, "api_client.deleted", Some(id)).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
async fn rotate(
    AppState(s): AppState<Arc<State>>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let user = administrator(&s, &h, true).await?;
    let mut tx = s.pool.begin().await?;
    let secret = token();
    let changed = sqlx::query(
        "UPDATE api_clients SET secret_hash=$2,enabled=true WHERE id=$1 AND expires_at>now()",
    )
    .bind(id)
    .bind(digest(&secret))
    .execute(&mut *tx)
    .await?;
    if changed.rows_affected() == 0 {
        return Err(ApiError(StatusCode::CONFLICT, "client_expired"));
    }
    log(&mut tx, user.id, "api_client.rotated", Some(id)).await?;
    tx.commit().await?;
    Ok(Json(json!({"id":id,"username":id,"secret":secret})))
}
async fn revoke(
    AppState(s): AppState<Arc<State>>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>> {
    let user = administrator(&s, &h, true).await?;
    let mut tx = s.pool.begin().await?;
    let found = sqlx::query("UPDATE api_clients SET enabled=false WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if found.rows_affected() == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "not_found"));
    }
    log(&mut tx, user.id, "api_client.revoked", Some(id)).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}

// Bounded process-local limiter. Forwarded headers are deliberately ignored.
// IPv6 privacy addresses share their /64 bucket. Restart clears these buckets.
static LIMITS: OnceLock<Mutex<HashMap<IpAddr, (Instant, u32)>>> = OnceLock::new();
fn limited(ip: IpAddr) -> bool {
    let key = match ip {
        IpAddr::V6(v) => IpAddr::V6(std::net::Ipv6Addr::from(u128::from(v) & (!0u128 << 64))),
        v => v,
    };
    let Ok(mut map) = LIMITS.get_or_init(|| Mutex::new(HashMap::new())).lock() else {
        return true;
    };
    map.retain(|_, (start, _)| start.elapsed() < Duration::from_secs(60));
    if map.len() >= 4096 && !map.contains_key(&key) {
        return true;
    }
    let bucket = map.entry(key).or_insert((Instant::now(), 0));
    bucket.1 += 1;
    bucket.1 > 120
}
fn credential(h: &HeaderMap) -> Result<(Uuid, String)> {
    let invalid = || ApiError(StatusCode::UNAUTHORIZED, "badauth");
    let value = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Basic "))
        .filter(|v| v.len() <= 512)
        .ok_or_else(invalid)?;
    let decoded =
        String::from_utf8(STANDARD.decode(value).map_err(|_| invalid())?).map_err(|_| invalid())?;
    let (id, secret) = decoded.split_once(':').ok_or_else(invalid)?;
    if secret.len() != 64 {
        return Err(invalid());
    }
    Ok((id.parse().map_err(|_| invalid())?, secret.to_string()))
}
#[derive(Deserialize, Default)]
struct UpdateQuery {
    hostname: Option<String>,
    myip: Option<String>,
}

async fn handle(
    AppState(s): AppState<Arc<State>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
) -> Response {
    let mut response = match execute(&s, peer, request).await {
        Ok((changed, value)) => (
            StatusCode::OK,
            format!("{} {value}", if changed { "good" } else { "nochg" }),
        )
            .into_response(),
        Err(error) => {
            let token = match error.1 {
                "badauth" => "badauth",
                "nohost" => "nohost",
                "invalid_input" => "notfqdn",
                "rate_limit" => "abuse",
                _ => "911",
            };
            let status = if token == "nohost" || token == "notfqdn" {
                StatusCode::OK
            } else {
                error.0
            };
            (status, token).into_response()
        }
    };
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        axum::http::HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"),
    );
    if response.status() == StatusCode::UNAUTHORIZED {
        response.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            axum::http::HeaderValue::from_static("Basic realm=\"DNSupd API\""),
        );
    }
    response
}

async fn execute(s: &State, peer: SocketAddr, request: Request) -> Result<(bool, String)> {
    if limited(peer.ip()) {
        return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "rate_limit"));
    }
    // Machine endpoints never authenticate a browser session or accept browser
    // fetch/navigation requests with ambient Basic authentication.
    let h = request.headers();
    if h.contains_key(header::ORIGIN) || h.contains_key("sec-fetch-mode") {
        return Err(forbidden());
    }
    let (id, secret) = credential(h)?;
    let Query(query) = Query::<UpdateQuery>::try_from_uri(request.uri()).map_err(|_| bad())?;
    let requested = query.hostname.ok_or_else(bad)?;
    let value = query.myip.ok_or_else(bad)?;
    let typ = if value.contains(':') { "AAAA" } else { "A" };
    if !public_ip(&value, typ) {
        return Err(bad());
    }
    let mut tx = s.pool.begin().await?;
    sqlx::query("SET LOCAL lock_timeout='2s'")
        .execute(&mut *tx)
        .await?;
    let available: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock_shared(784312)")
        .fetch_one(&mut *tx)
        .await?;
    if !available {
        return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE, "backup_busy"));
    }
    let client=sqlx::query("SELECT c.*,p.enabled AS provider_enabled,p.suspended,coalesce(p.blocked_until>now(),false) AS blocked,p.kind,u.active AS owner_active,u.role_id,c.expires_at>now() AS valid FROM api_clients c JOIN providers p ON p.id=c.provider_id JOIN users u ON u.id=c.created_by WHERE c.id=$1 FOR UPDATE OF c").bind(id).fetch_optional(&mut *tx).await?.ok_or(ApiError(StatusCode::UNAUTHORIZED,"badauth"))?;
    if client.get::<String, _>("secret_hash") != digest(&secret)
        || !client.get::<bool, _>("enabled")
        || !client.get::<bool, _>("valid")
        || !client.get::<bool, _>("owner_active")
        || client.get::<Uuid, _>("role_id").to_string() != super::ADMIN
    {
        return Err(ApiError(StatusCode::UNAUTHORIZED, "badauth"));
    }
    let zone: String = client.get("zone_name");
    let relative: String = client.get("record_name");
    let fqdn = if relative == "@" {
        zone.clone()
    } else {
        format!("{relative}.{zone}")
    };
    if requested.trim_end_matches('.').to_ascii_lowercase() != fqdn {
        return Err(ApiError(StatusCode::FORBIDDEN, "nohost"));
    }
    let provider: Uuid = client.get("provider_id");
    let locked: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("hetznercloud:{zone}"))
            .fetch_one(&mut *tx)
            .await?;
    if !locked {
        return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE, "busy"));
    }
    // Serialize revocation/provider disabling against an in-flight write.
    let enabled: bool = sqlx::query_scalar(
        "SELECT enabled AND expires_at>now() FROM api_clients WHERE id=$1 FOR UPDATE",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if !enabled {
        return Err(ApiError(StatusCode::UNAUTHORIZED, "badauth"));
    }
    let provider_row=sqlx::query("SELECT p.enabled,p.suspended,coalesce(p.blocked_until>now(),false) AS blocked,c.ciphertext,p.kind FROM providers p JOIN provider_credentials c ON c.provider_id=p.id WHERE p.id=$1 FOR UPDATE OF p").bind(provider).fetch_one(&mut *tx).await?;
    if !provider_row.get::<bool, _>("enabled")
        || provider_row.get::<bool, _>("suspended")
        || provider_row.get::<String, _>("kind") != "hetznercloud"
    {
        return Err(ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "provider_unavailable",
        ));
    }
    if provider_row.get::<bool, _>("blocked") {
        return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "rate_limit"));
    }
    {
        let scheduled:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM dns_records r JOIN dns_zones z ON z.id=r.zone_id WHERE z.provider_id=$1 AND z.name=$2 AND r.name=$3 AND r.record_type=$4 AND (r.active OR EXISTS(SELECT 1 FROM update_jobs j WHERE j.record_id=r.id AND j.state IN ('queued','running'))))").bind(provider).bind(&zone).bind(&relative).bind(typ).fetch_one(&mut *tx).await?;
        if scheduled {
            return Err(ApiError(StatusCode::CONFLICT, "record_managed"));
        }
    }
    let plaintext = decrypt(
        &s.key,
        provider,
        &provider_row.get::<Vec<u8>, _>("ciphertext"),
    )
    .map_err(|_| internal())?;
    let payload = json!({"token":plaintext,"zone_id":client.get::<String,_>("zone_remote_id"),"zone_name":zone,"name":relative,"record_type":typ,"value":value});
    let send = async {
        let response = s
            .client
            .post(format!("{}/v1/proxy", s.engine_url))
            .bearer_auth(&s.engine_token)
            .json(&payload)
            .send()
            .await?;
        let success = response.status().is_success();
        let outcome: Value = response.json().await?;
        Ok::<_, reqwest::Error>((success, outcome))
    };
    tokio::pin!(send);
    let response = loop {
        tokio::select! { response=&mut send=>break response, _=tokio::time::sleep(Duration::from_secs(2))=> {sqlx::query("SELECT 1").execute(&mut *tx).await?;} }
    };
    let (success, outcome) = response.unwrap_or((false, json!({"code":"uncertain"})));
    let verified = success && outcome["verified"] == true;
    let actor: Uuid = client.get("created_by");
    log(
        &mut tx,
        actor,
        if verified {
            "api_client.dns_verified"
        } else {
            "api_client.dns_failed"
        },
        Some(id),
    )
    .await?;
    sqlx::query("UPDATE api_clients SET last_used=now(),last_ip=$2,last_outcome=$3 WHERE id=$1")
        .bind(id)
        .bind(if verified { value.as_str() } else { "" })
        .bind(if verified { "verified" } else { "failed" })
        .execute(&mut *tx)
        .await?;
    let code = outcome["code"].as_str().unwrap_or("uncertain");
    if matches!(code, "auth" | "permission") {
        sqlx::query("UPDATE providers SET suspended=true WHERE id=$1")
            .bind(provider)
            .execute(&mut *tx)
            .await?;
    }
    if code == "rate_limit" {
        let seconds = outcome["retry_after"]
            .as_i64()
            .unwrap_or(300)
            .clamp(1, 86400);
        sqlx::query("UPDATE providers SET blocked_until=now()+make_interval(secs=>$2) WHERE id=$1")
            .bind(provider)
            .bind(seconds as f64)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    if !verified {
        return Err(ApiError(StatusCode::BAD_GATEWAY, "provider_error"));
    }
    Ok((outcome["changed"] == true, value))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_service_origins() {
        assert_eq!(
            normalize_public_url(" DNSUPD.example.org ").unwrap(),
            "https://dnsupd.example.org"
        );
        assert_eq!(
            normalize_public_url("https://dnsupd.example.org:8443/").unwrap(),
            "https://dnsupd.example.org:8443"
        );
        assert_eq!(normalize_public_url("").unwrap(), "");
        for value in [
            "http://example.org",
            "https://user:pass@example.org",
            "https://example.org/nic/update",
            "https://example.org?token=secret",
            "https://example.org#fragment",
            "//example.org",
            "https://exa mple.org",
        ] {
            assert!(normalize_public_url(value).is_err(), "{value}");
        }
    }
    #[test]
    fn exact_names() {
        assert!(valid_name("home.router", false));
        for v in ["", "a..b", "-home", "*.home", "home/path", "home?x"] {
            assert!(!valid_name(v, false));
        }
    }
    #[test]
    fn basic_credentials() {
        let id = Uuid::new_v4();
        let secret = token();
        let mut h = HeaderMap::new();
        h.insert(
            header::AUTHORIZATION,
            format!("Basic {}", STANDARD.encode(format!("{id}:{secret}")))
                .parse()
                .unwrap(),
        );
        assert_eq!(credential(&h).unwrap(), (id, secret));
    }
}
