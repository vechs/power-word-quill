//! Local accounts, revocable sessions and invitation-only membership.
pub(crate) mod access;
mod activity;
pub(crate) mod admin;
mod departures;
mod factor;
mod transfers;
pub(super) use factor::factor_key;
pub(crate) mod hints;
mod invitations;
mod native_wizard;
pub(crate) use native_wizard::WizardUser;
mod password;
mod players;
mod provision;
mod recovery;
mod retention;
pub(super) use password::recover;
pub(super) use provision::provision;
pub(crate) use retention::expired;
mod settings;
mod signin;
use super::*;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use axum::{
    extract::{FromRequestParts, Path},
    http::request::Parts,
    routing::{delete, post},
};
use rand::{RngCore, rngs::OsRng};
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub(super) fn routes() -> Result<Router<AppState>, &'static str> {
    let passwords = Router::new()
        .route("/login", post(login))
        .route("/native/password", post(native_login))
        .route(
            "/native/wizard",
            post(native_wizard::issue).delete(native_wizard::close),
        )
        .route("/native/wizard/exchange", post(native_wizard::exchange))
        .route("/register", post(register))
        .route("/recovery", post(recovery::request))
        .route("/recovery/reset", post(recovery::reset))
        .route(
            "/account/email/request",
            post(recovery::request_verification),
        )
        .route("/account/email/verify", post(recovery::verify))
        .route("/account/factor", get(factor::status).post(factor::enrol))
        .route("/account/factor/confirm", post(factor::confirm))
        .route("/account/factor/disable", post(factor::disable))
        .route("/account/password", post(password::change));
    let app = Router::new()
        .merge(crate::security::limit(passwords, 1000, 30)?)
        .merge(signin::routes())
        .route("/registration", get(registration))
        .merge(players::routes())
        .route(
            "/workspaces/{wid}/sessions/{cid}/{sid}/audio/{track}/listen",
            post(listen),
        )
        .route("/devices", get(devices).post(issue))
        .route("/devices/{device}", delete(revoke))
        .route("/logout", post(logout))
        .route("/account", get(account))
        .route(
            "/account/settings",
            get(settings::read).put(settings::update),
        )
        .route(
            "/account/email",
            get(settings::email).post(password::contact),
        )
        .route("/account/activity", get(activity::list))
        .route("/account/logout-others", post(password::logout_others))
        .route("/campaign-transfers", get(transfers::inbox))
        .route("/campaign-transfers/{id}", post(transfers::decide))
        .route("/workspaces", get(workspaces).post(create_workspace))
        .route(
            "/workspaces/{wid}/invitations",
            get(invitations::list)
                .post(invitations::invite)
                .delete(invitations::clear),
        )
        .route(
            "/workspaces/{wid}/guest-invitations",
            post(invitations::guest),
        )
        .route(
            "/workspaces/{wid}/invitation-summary",
            get(invitations::summary),
        )
        .route(
            "/workspaces/{wid}/invitations/{id}",
            delete(invitations::revoke),
        )
        .route("/join", post(join))
        .route("/join/preview", post(invitations::preview))
        .route("/join/decline", post(invitations::decline))
        .route(
            "/workspaces/{wid}/campaigns/{cid}/leave",
            post(departures::leave),
        )
        .route(
            "/workspaces/{wid}/campaigns/{cid}/access",
            get(access::list),
        )
        .route(
            "/workspaces/{wid}/campaigns/{cid}/access/{id}",
            axum::routing::put(access::change),
        )
        .route("/workspaces/{wid}/members", get(members))
        .route(
            "/workspaces/{wid}/members/{id}",
            delete(remove).patch(admin::change),
        )
        .route("/workspaces/{wid}/audit", get(admin::history))
        .route("/workspaces/{wid}/role-hints", get(hints::list));
    Ok(app)
}

pub(super) struct User {
    pub(super) id: Uuid,
    pub(super) device: Uuid,
    login: bool,
    metadata: bool,
}
impl User {
    /// Only interactive bearers may sync metadata. A playback cookie or
    /// purpose-limited wizard principal never inherits the issuing login's grant.
    pub(crate) fn can_sync_metadata(&self) -> bool {
        self.metadata
    }

    fn bearer(id: Uuid, device: Uuid, login: bool, native_sync: bool) -> Self {
        Self {
            id,
            device,
            login,
            metadata: login || native_sync,
        }
    }

    pub(super) fn account(&self) -> ApiResult<()> {
        if self.login { Ok(()) } else { Err(DENIED) }
    }
}
impl FromRequestParts<AppState> for User {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        // Native HTML audio elements cannot attach a Bearer header. A short-lived
        // HttpOnly grant is restricted to exactly one read route on one device.
        if !parts.headers.contains_key(header::AUTHORIZATION)
            && matches!(
                parts.method,
                axum::http::Method::GET | axum::http::Method::HEAD
            )
        {
            let path = parts
                .extensions
                .get::<axum::extract::OriginalUri>()
                .ok_or(UNAUTH)?
                .path()
                .strip_prefix(crate::portal::base())
                .ok_or(UNAUTH)?;
            let cookie = listen_cookie(&parts.headers)?;
            let (id,device)=sqlx::query_as("SELECT d.user_id,d.id FROM streams s JOIN devices d ON d.id=s.device WHERE s.path=$1 AND s.digest=$2 AND least(s.expires,d.expires)>now()")
                .bind(path).bind(digest(cookie)).fetch_optional(&state.pool).await?.ok_or(UNAUTH)?;
            return Ok(User {
                id,
                device,
                login: false,
                metadata: false,
            });
        }
        let key = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            .ok_or(UNAUTH)?;
        authenticate(&state.pool, key).await
    }
}
fn listen_cookie(headers: &axum::http::HeaderMap) -> ApiResult<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|s| s.split(';'))
        .find_map(|p| p.trim().strip_prefix("pwqListen="))
        .ok_or(UNAUTH)
}

// The initial extractor has already bound this request to the exact track path.
// Long transfers must also stop if either grant expires or is revoked.
pub(super) async fn playback_user(
    pool: &PgPool,
    device: Uuid,
    headers: &axum::http::HeaderMap,
) -> ApiResult<User> {
    if let Some(header) = headers.get(header::AUTHORIZATION) {
        let key = header
            .to_str()
            .ok()
            .and_then(|s| s.strip_prefix("Bearer "))
            .ok_or(UNAUTH)?;
        return authenticate(pool, key).await;
    }
    let cookie = listen_cookie(headers)?;
    let id = sqlx::query_scalar(
        "SELECT d.user_id FROM streams s JOIN devices d ON d.id=s.device
        WHERE d.id=$1 AND s.digest=$2 AND least(s.expires,d.expires)>now()",
    )
    .bind(device)
    .bind(digest(cookie))
    .fetch_optional(pool)
    .await?
    .ok_or(UNAUTH)?;
    Ok(User {
        id,
        device,
        login: false,
        metadata: false,
    })
}

async fn listen(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, sid, track)): Path<(Uuid, Uuid, Uuid, String)>,
) -> ApiResult<Response> {
    let (mut tx, policy) = user.session(&state.pool, wid, cid, sid, false).await?;
    policy.track(&track)?;
    if !policy.copy {
        user.account()?;
    }
    if track.len() > 80
        || !track
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
    {
        return Err(INVALID);
    }
    let token = secret();
    let path = format!("/api/v1/workspaces/{wid}/sessions/{cid}/{sid}/audio/{track}");
    sqlx::query("INSERT INTO streams(device,path,digest) VALUES($1,$2,$3) ON CONFLICT (device,path) DO UPDATE SET digest=$3,expires=now()+interval '12 hours'")
    .bind(user.device).bind(&path).bind(digest(&token)).execute(&mut *tx).await?;
    tx.commit().await?;
    let base = crate::portal::base();
    let cookie = format!(
        "pwqListen={token}; HttpOnly; SameSite=Strict; Secure; Path={base}{path}; Max-Age=43200"
    );
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response())
}
pub(super) fn secret() -> String {
    let mut key = [0; 32];
    OsRng.fill_bytes(&mut key);
    key.iter().map(|b| format!("{b:02x}")).collect()
}
pub(super) fn digest(key: &str) -> Vec<u8> {
    Sha256::digest(key.as_bytes()).to_vec()
}
pub(super) async fn authenticate(pool: &PgPool, key: &str) -> ApiResult<User> {
    if key.len() != 64 {
        return Err(UNAUTH);
    }
    let (id, device, login, native_sync) = sqlx::query_as(
        "SELECT user_id,id,is_login,native_sync FROM devices WHERE digest=$1 AND expires>now()",
    )
    .bind(digest(key))
    .fetch_optional(pool)
    .await?
    .ok_or(UNAUTH)?;
    Ok(User::bearer(id, device, login, native_sync))
}

// Only the originally authenticated browser account can authorise a
// temporary Foundry image transfer. The caller locks this device next.
pub(super) async fn artwork_issuer(pool: &PgPool, device: Uuid) -> ApiResult<User> {
    let id = sqlx::query_scalar(
        "SELECT user_id FROM devices WHERE id=$1 AND is_login AND expires>clock_timestamp()",
    )
    .bind(device)
    .fetch_one(pool)
    .await?;
    Ok(User {
        id,
        device,
        login: true,
        metadata: false,
    })
}

pub(super) struct Membership {
    pub(super) role: String,
    pub campaign: Option<Uuid>,
    pub owned: Vec<Uuid>,
    pub roles: std::collections::HashMap<Uuid, String>,
    pub excluded: Vec<Uuid>,
}
impl Membership {
    // Interactive callers first lock the device. Durable event approvals
    // recheck the original issuer's membership directly at dispatch.
    pub(super) async fn lock(tx: &mut Tx, wid: Uuid, id: Uuid) -> ApiResult<Self> {
        // Obtain a fresh statement snapshot after any concurrent departure.
        sqlx::query("SELECT id FROM workspaces WHERE id=$1 FOR SHARE")
            .bind(wid)
            .fetch_one(&mut **tx)
            .await?;
        type Grants = (
            String,
            Option<Uuid>,
            Vec<Uuid>,
            sqlx::types::Json<std::collections::HashMap<Uuid, String>>,
            Vec<Uuid>,
        );
        let (role, campaign, owned, sqlx::types::Json(roles), excluded) =
           sqlx::query_as::<_, Grants>(
            "SELECT role,campaign_id,
                ARRAY(SELECT campaign_id FROM campaign_owners WHERE workspace_id=$1 AND user_id=$2),
                COALESCE((SELECT jsonb_object_agg(campaign_id,rejoined_as) FROM campaign_departures
                          WHERE workspace_id=$1 AND user_id=$2 AND rejoined_as IS NOT NULL),'{}'::jsonb),
                ARRAY(SELECT campaign_id FROM campaign_departures WHERE workspace_id=$1 AND user_id=$2 AND rejoined_as IS NULL
                      UNION ALL SELECT campaign_id FROM deleted_campaigns WHERE workspace_id=$1
                      )
             FROM memberships
            WHERE workspace_id=$1 AND user_id=$2 AND (guest_until IS NULL OR guest_until>clock_timestamp()) FOR SHARE",
        )
        .bind(wid)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(MISSING)?;
        Ok(Membership {
            role,
            campaign,
            owned,
            roles,
            excluded,
        })
    }

    // A null scope grants the workspace default. Nil means workspace membership
    // alone. A non-nil legacy scope can coexist with explicit campaign grants.
    pub fn visible_campaigns(&self) -> Option<Vec<Uuid>> {
        self.campaign.map(|primary| {
            std::iter::once(primary)
                .chain(self.roles.keys().copied())
                .filter(|id| !id.is_nil() && !self.excluded.contains(id))
                .collect()
        })
    }

    pub fn owns(&self, cid: Uuid) -> bool {
        self.owned.contains(&cid) || (self.role == "owner" && !self.roles.contains_key(&cid))
    }
    pub fn check(&self, cid: Uuid, write: bool) -> ApiResult<&str> {
        if cid.is_nil()
            || (self.campaign.is_some_and(|c| c != cid) && !self.roles.contains_key(&cid))
            || self.excluded.contains(&cid)
        {
            return Err(MISSING);
        }
        let effective = if self.owns(cid) {
            "owner"
        } else {
            self.roles.get(&cid).unwrap_or(&self.role).as_str()
        };
        if write && !matches!(effective, "owner" | "editor") {
            return Err(DENIED);
        }
        Ok(effective)
    }
}
// One writer snapshot and checkout per WebSocket hint or heartbeat. Do not
// retain a successful grant between sends, even for an existing connection.
pub(super) async fn subscription_account(pool: &PgPool, key: &str, wid: Uuid) -> ApiResult<Uuid> {
    if key.len() != 64 {
        return Err(UNAUTH);
    }
    sqlx::query_scalar(
        "SELECT d.user_id FROM devices d
         JOIN memberships m ON m.user_id=d.user_id AND m.workspace_id=$2
         WHERE d.digest=$1 AND d.expires>now() AND (m.guest_until IS NULL OR m.guest_until>clock_timestamp())",
    )
    .bind(digest(key))
    .bind(wid)
    .fetch_optional(pool)
    .await?
    .ok_or(UNAUTH)
}

pub(super) type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

// Keep the device and membership rows shared-locked through the operation.
// Mutations lock in the order device -> workspace -> membership -> session -> resources.
// The websocket check above is intentionally a point-in-time read.
impl User {
    pub(super) async fn begin(&self, pool: &PgPool) -> ApiResult<Tx> {
        let mut tx = pool.begin().await?;
        self.lock_device(&mut tx).await?;
        Ok(tx)
    }
    async fn lock_device(&self, tx: &mut Tx) -> ApiResult<()> {
        sqlx::query("SELECT id FROM devices WHERE id=$1 AND user_id=$2 AND expires>clock_timestamp() FOR SHARE")
            .bind(self.device).bind(self.id).fetch_optional(&mut **tx).await?.ok_or(UNAUTH)?;
        Ok(())
    }
    pub(super) async fn workspace(&self, pool: &PgPool, wid: Uuid) -> ApiResult<(Tx, Membership)> {
        let mut tx = pool.begin().await?;
        let m = self.lock_workspace(&mut tx, wid).await?;
        Ok((tx, m))
    }
    pub(super) async fn lock_workspace(&self, tx: &mut Tx, wid: Uuid) -> ApiResult<Membership> {
        self.lock_device(tx).await?;
        Membership::lock(tx, wid, self.id).await
    }
    pub(super) async fn owner(&self, pool: &PgPool, wid: Uuid) -> ApiResult<Tx> {
        self.account()?;
        let (tx, m) = self.workspace(pool, wid).await?;
        if m.role != "owner" {
            return Err(DENIED);
        }
        Ok(tx)
    }
    pub(super) async fn session(
        &self,
        pool: &PgPool,
        w: Uuid,
        c: Uuid,
        t: Uuid,
        write: bool,
    ) -> ApiResult<(Tx, access::Policy)> {
        let (mut tx, m) = self.workspace(pool, w).await?;
        m.check(c, write)?;
        let policy = access::Policy::load(&mut tx, w, c, self.id).await?;
        policy.session(t, write)?;
        sqlx::query("SELECT 1 FROM sessions WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND NOT deleted FOR SHARE")
            .bind(w).bind(c).bind(t).fetch_one(&mut *tx).await?;
        Ok((tx, policy))
    }
}
#[derive(Deserialize)]
struct Credentials {
    username: String,
    password: String,
    invitation: Option<String>,
    #[serde(default)]
    factor: String,
    #[serde(default)]
    defer_join: bool,
    platform: Option<signin::Platform>,
}
fn username(name: &str) -> ApiResult<String> {
    let n = name.trim().to_ascii_lowercase();
    if !(2..=80).contains(&n.len())
        || !n
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"@._-".contains(&c))
    {
        return Err(INVALID);
    }
    Ok(n)
}
fn hash(password: &str) -> ApiResult<String> {
    if !(12..=512).contains(&password.len()) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Use a password of 12 to 512 bytes",
        ));
    }
    Argon2::default()
        .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
        .map(|p| p.to_string())
        .map_err(|_| INVALID)
}
pub(super) async fn bootstrap(pool: &PgPool) -> ApiResult<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(80818283)")
        .execute(&mut *tx)
        .await?;
    if !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM users)")
        .fetch_one(&mut *tx)
        .await?
    {
        let password = env::var("PWQ_ADMIN_PASSWORD").unwrap_or_default();
        if password.is_empty() {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "Set PWQ_ADMIN_PASSWORD_FILE or PWQ_ADMIN_PASSWORD on first launch, or use --demo-only for the standalone demo",
            ));
        }
        let name = username(&env::var("PWQ_ADMIN_USER").unwrap_or_else(|_| "admin".into()))?;
        let (uid, wid) = (Uuid::new_v4(), Uuid::new_v4());
        sqlx::query("INSERT INTO users(id,username,password_hash) VALUES ($1,$2,$3)")
            .bind(uid)
            .bind(name)
            .bind(hash(&password)?)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO workspaces VALUES ($1,'My campaigns')")
            .bind(wid)
            .execute(&mut *tx)
            .await?;
        media::quota::initialise(&mut tx, wid).await?;
        sqlx::query("INSERT INTO memberships VALUES ($1,$2,'owner',NULL)")
            .bind(wid)
            .bind(uid)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}
/// Assigned at issuance, never derived from a user-supplied label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeviceGrant {
    Browser,
    Native,
    Limited,
}

impl DeviceGrant {
    fn interactive(browser: bool) -> Self {
        if browser { Self::Browser } else { Self::Native }
    }

    fn qr(browser: bool, parent_sync: bool) -> Self {
        if !browser && parent_sync {
            Self::Native
        } else {
            Self::Limited
        }
    }
}

async fn make_device(
    pool: &mut sqlx::PgConnection,
    uid: Uuid,
    label: &str,
    grant: DeviceGrant,
) -> ApiResult<Json<Value>> {
    if label.trim().is_empty() || label.len() > 120 {
        return Err(INVALID);
    }
    let (token, id) = (secret(), Uuid::new_v4());
    sqlx::query(
        "INSERT INTO devices(id,user_id,digest,label,expires,is_login,native_sync)
         VALUES($1,$2,$3,$4,now()+CASE WHEN $5 THEN interval '12 hours' ELSE interval '180 days' END,$5,$6)",
    )
    .bind(id)
    .bind(uid)
    .bind(digest(&token))
    .bind(label)
    .bind(grant == DeviceGrant::Browser)
    .bind(grant == DeviceGrant::Native)
    .execute(pool)
    .await?;
    Ok(Json(json!({"token":token,"id":id,"user_id":uid})))
}
const BUSY: ApiError = ApiError(StatusCode::TOO_MANY_REQUESTS, "Please retry later");
async fn login(
    State(state): State<AppState>,
    Json(body): Json<Credentials>,
) -> ApiResult<Json<Value>> {
    check_password(state, body, None).await
}
async fn native_login(
    State(state): State<AppState>,
    Json(body): Json<Credentials>,
) -> ApiResult<Json<Value>> {
    let platform = body.platform.ok_or(INVALID)?;
    check_password(state, body, Some(platform)).await
}
async fn check_password(
    state: AppState,
    body: Credentials,
    platform: Option<signin::Platform>,
) -> ApiResult<Json<Value>> {
    let (uid, mut tx) = verify_login(&state, body, None).await?;
    let device = make_device(
        &mut tx,
        uid,
        platform.map_or("Browser", signin::Platform::label),
        DeviceGrant::interactive(platform.is_none()),
    )
    .await?;
    activity::record(
        &mut tx,
        uid,
        if platform.is_none() {
            "Browser sign-in"
        } else {
            "App password sign-in"
        },
    )
    .await?;
    tx.commit().await?;
    Ok(device)
}

async fn verify_login(
    state: &AppState,
    body: Credentials,
    expected: Option<Uuid>,
) -> ApiResult<(Uuid, Tx)> {
    let name = username(&body.username)?;
    let (uid, encoded) = verify_password(state, &name, body.password).await?;
    if expected.is_some_and(|id| uid != id) {
        return Err(UNAUTH);
    }
    let mut tx = state.pool.begin().await?;
    // An earlier password check must never mint a session after rotation.
    sqlx::query("UPDATE users SET attempts=0 WHERE id=$1 AND password_hash=$2 RETURNING id")
        .bind(uid)
        .bind(encoded)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(UNAUTH)?;
    factor::check(state, &mut tx, uid, &body.factor, false).await?;
    Ok((uid, tx))
}

async fn verify_password(
    state: &AppState,
    name: &str,
    password: String,
) -> ApiResult<(Uuid, String)> {
    let permit = Arc::clone(&state.login)
        .try_acquire_owned()
        .map_err(|_| BUSY)?;
    if password.len() > 512 {
        return Err(UNAUTH);
    }
    let record:Option<(Uuid,String,i32)>=sqlx::query_as("UPDATE users SET attempts=CASE WHEN login_start < now()-interval '5 minutes' THEN 1 ELSE attempts+1 END,
        login_start=CASE WHEN login_start < now()-interval '5 minutes' THEN now() ELSE login_start END WHERE username=$1 RETURNING id,password_hash,attempts")
        .bind(name).fetch_optional(&state.pool).await?;
    if record.as_ref().is_some_and(|r| r.2 > 12) {
        return Err(BUSY);
    }
    let verified = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let Some((uid, encoded, _)) = record else {
            // Unknown names still pay the cost of a password check.
            let _ = hash("invalid-account-check");
            return None;
        };
        PasswordHash::new(&encoded)
            .is_ok_and(|hash| {
                Argon2::default()
                    .verify_password(password.as_bytes(), &hash)
                    .is_ok()
            })
            .then_some((uid, encoded))
    })
    .await
    .map_err(|_| BUSY)?
    .ok_or(UNAUTH)?;
    Ok(verified)
}
async fn consume(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    uid: Uuid,
    code: &str,
) -> ApiResult<(Uuid, Option<Uuid>)> {
    sqlx::query("SELECT w.id FROM workspaces w JOIN invitations i ON i.workspace_id=w.id WHERE i.digest=$1 FOR SHARE OF w")
        .bind(digest(code.trim())).fetch_optional(&mut **tx).await?.ok_or(DENIED)?;
    let (wid,role,cid,hold,guest):(Uuid,String,Option<Uuid>,bool,Option<i32>)=sqlx::query_as("DELETE FROM invitations WHERE digest=$1 AND expires>clock_timestamp() AND (reserved_for IS NULL OR reserved_for=$2) RETURNING workspace_id,role,campaign_id,hold_sessions,guest_hours").bind(digest(code.trim())).bind(uid).fetch_optional(&mut **tx).await?.ok_or(DENIED)?;
    // Expiry is checked on reads, independent of cleanup. Discard the
    // previous policy and individual grants before redeeming a fresh link.
    let expired = sqlx::query("DELETE FROM memberships WHERE workspace_id=$1 AND user_id=$2 AND guest_until <= clock_timestamp()")
        .bind(wid).bind(uid).execute(&mut **tx).await?;
    if expired.rows_affected() > 0 {
        sqlx::query(
            "UPDATE materials SET recipients=array_remove(recipients,$2),version=version+1
            WHERE workspace_id=$1 AND $2=ANY(recipients)",
        )
        .bind(wid)
        .bind(uid)
        .execute(&mut **tx)
        .await?;
    }
    // Keep the primary scope intact. A second campaign code grants only
    // that specific campaign. Never let a code upgrade an active grant.
    let membership: Option<(Option<Uuid>,bool)> = sqlx::query_as(
        "SELECT campaign_id,guest_until IS NOT NULL FROM memberships WHERE workspace_id=$1 AND user_id=$2 FOR UPDATE",
    )
    .bind(wid)
    .bind(uid)
    .fetch_optional(&mut **tx)
    .await?;
    if membership.is_some_and(|(_, temporary)| temporary || guest.is_some()) {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "A guest visit cannot be combined with another workspace membership.",
        ));
    }
    let current = membership.map(|(scope, _)| scope);
    if let (Some(Some(primary)), Some(scope)) = (current, cid)
        && scope.is_nil()
    {
        // A direct campaign member may subsequently join the workspace
        // library. Preserve their campaign role as an explicit grant before
        // applying the new role to the library alone.
        if !primary.is_nil() {
            sqlx::query(
                "INSERT INTO campaign_departures(workspace_id,user_id,campaign_id,rejoined_as)
                SELECT workspace_id,user_id,campaign_id,role FROM memberships
                WHERE workspace_id=$1 AND user_id=$2 AND NOT library_access
                ON CONFLICT DO NOTHING",
            )
            .bind(wid)
            .bind(uid)
            .execute(&mut **tx)
            .await?;
        }
        sqlx::query(
            "UPDATE memberships SET campaign_id=$3,role=$4,library_access=true
            WHERE workspace_id=$1 AND user_id=$2 AND NOT library_access RETURNING user_id",
        )
        .bind(wid)
        .bind(uid)
        .bind(scope)
        .bind(&role)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(DENIED)?;
    } else if let Some(primary) = current {
        let campaign = cid.filter(|id| !id.is_nil()).ok_or(DENIED)?;
        let added = sqlx::query(
            "INSERT INTO campaign_departures(workspace_id,user_id,campaign_id,rejoined_as)
             SELECT $1,$2,$3,$4 WHERE $5 OR EXISTS (
                 SELECT FROM campaign_departures WHERE workspace_id=$1 AND user_id=$2 AND campaign_id=$3 AND rejoined_as IS NULL)
             ON CONFLICT (workspace_id,user_id,campaign_id) DO UPDATE SET rejoined_as=$4
             WHERE campaign_departures.rejoined_as IS NULL")
            .bind(wid).bind(uid).bind(campaign).bind(&role)
            .bind(primary.is_some_and(|id| id != campaign))
            .execute(&mut **tx).await?;
        if added.rows_affected() != 1 {
            return Err(DENIED);
        }
    } else {
        sqlx::query("INSERT INTO memberships(workspace_id,user_id,role,campaign_id,library_access,guest_until) VALUES ($1,$2,$3,$4,$5,clock_timestamp()+make_interval(hours=>$6))")
            .bind(wid)
            .bind(uid)
            .bind(&role)
            .bind(cid)
            .bind(cid.is_none_or(|id|id.is_nil())).bind(guest)
            .execute(&mut **tx)
            .await?;
    }
    if guest.is_some() && !hold {
        sqlx::query("INSERT INTO campaign_access (workspace_id,campaign_id,user_id,revision,sessions,tracks,transcript,audio,copy,edit,publish)
            VALUES ($1,$2,$3,gen_random_uuid(),NULL,'{}',true,false,false,false,false)")
            .bind(wid).bind(cid).bind(uid).execute(&mut **tx).await?;
    } else if hold {
        sqlx::query("INSERT INTO campaign_access (workspace_id,campaign_id,user_id,revision,sessions,tracks,transcript,audio,copy,edit,publish)
            VALUES ($1,$2,$3,gen_random_uuid(),'{}','{}',false,false,false,false,false)
            ON CONFLICT (workspace_id,campaign_id,user_id) DO UPDATE SET
            revision=excluded.revision, sessions='{}',tracks='{}',transcript=false,audio=false,copy=false,edit=false,publish=false")
            .bind(wid).bind(cid).bind(uid).execute(&mut **tx).await?;
    }
    Ok((wid, cid.filter(|id| !id.is_nil())))
}
pub(super) fn invitation_policy(
    value: &Result<String, env::VarError>,
) -> Result<bool, &'static str> {
    match value.as_deref() {
        Err(env::VarError::NotPresent) | Ok("1" | "true") => Ok(true),
        Ok("0" | "false") => Ok(false),
        _ => Err("Set PWQ_REQUIRE_INVITATION to true or false"),
    }
}

fn requires_invitation() -> bool {
    invitation_policy(&env::var("PWQ_REQUIRE_INVITATION")).unwrap_or(true)
}
async fn registration(State(state): State<AppState>) -> Json<Value> {
    let mut policy = json!({"require_invitation": requires_invitation()});
    if state.mail.is_some() {
        policy["recovery"] = true.into();
    }
    if state.factor_key.is_some() {
        policy["factor"] = true.into();
    }
    Json(policy)
}

async fn register(
    State(state): State<AppState>,
    Json(body): Json<Credentials>,
) -> ApiResult<Json<Value>> {
    let code = body
        .invitation
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if requires_invitation() && code.is_none() {
        return Err(DENIED);
    }
    let name = username(&body.username)?;
    let permit = Arc::clone(&state.login)
        .try_acquire_owned()
        .map_err(|_| BUSY)?;
    let encoded = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        hash(&body.password)
    })
    .await
    .map_err(|_| BUSY)??;
    let mut tx = state.pool.begin().await?;
    let uid = Uuid::new_v4();
    sqlx::query("INSERT INTO users(id,username,password_hash) VALUES ($1,$2,$3)")
        .bind(uid)
        .bind(name)
        .bind(encoded)
        .execute(&mut *tx)
        .await?;
    // Link signup reserves the single use for this account without granting
    // membership. Existing API clients still explicitly redeem a pasted code.
    if let Some(code) = code
        && body.defer_join
    {
        sqlx::query(
            "UPDATE invitations SET reserved_for=$2 WHERE digest=$1 AND reserved_for IS NULL
            AND expires>clock_timestamp() RETURNING id",
        )
        .bind(digest(code))
        .bind(uid)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DENIED)?;
    } else if let Some(code) = code {
        let (wid, _) = consume(&mut tx, uid, code).await?;
        crate::changes::workspace(&mut tx, wid).await?;
        admin::audit(&mut tx, wid, uid, "Joined workspace", None, None, None).await?;
    }
    let device = make_device(&mut tx, uid, "Browser", DeviceGrant::Browser).await?;
    activity::record(&mut tx, uid, "Account registered").await?;
    tx.commit().await?;
    Ok(device)
}
async fn join(
    State(state): State<AppState>,
    user: User,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let mut tx = invitations::recipient(&user, &state.pool).await?;
    let (wid, campaign) = consume(
        &mut tx,
        user.id,
        body["invitation"].as_str().ok_or(INVALID)?,
    )
    .await?;
    crate::changes::workspace(&mut tx, wid).await?;
    admin::audit(&mut tx, wid, user.id, "Joined workspace", None, None, None).await?;
    tx.commit().await?;
    Ok(Json(json!({"id":wid,"campaign":campaign})))
}
async fn issue(
    State(state): State<AppState>,
    user: User,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    let device = make_device(
        &mut tx,
        user.id,
        body["label"].as_str().ok_or(INVALID)?,
        DeviceGrant::Limited,
    )
    .await?;
    activity::record(&mut tx, user.id, "Created device token").await?;
    tx.commit().await?;
    Ok(device)
}
async fn devices(State(state): State<AppState>, user: User) -> ApiResult<Json<Vec<Value>>> {
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    Ok(Json(sqlx::query_scalar(
        "SELECT jsonb_build_object(
             'id',id,'label',label,'expires',expires,'created',created,'current',id=$2,
             'kind',CASE WHEN is_login THEN 'browser' WHEN approved_by IS NOT NULL THEN 'qr' ELSE 'device' END,
             'approved_by',approved_by)
         FROM devices WHERE user_id=$1 AND expires>now() ORDER BY (id=$2) DESC, created DESC"
    ).bind(user.id).bind(user.device).fetch_all(&mut *tx).await?))
}
async fn revoke(
    State(state): State<AppState>,
    user: User,
    Path(device): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.pool.begin().await?;
    if device != user.device {
        // Two login sessions may revoke one another concurrently.
        sqlx::query(
            "SELECT id FROM devices WHERE user_id=$1 AND id IN ($2,$3) ORDER BY id FOR UPDATE",
        )
        .bind(user.id)
        .bind(user.device)
        .bind(device)
        .fetch_all(&mut *tx)
        .await?;
        user.lock_device(&mut tx).await?;
        user.account()?
    }
    let result = sqlx::query("DELETE FROM devices WHERE user_id=$1 AND id=$2")
        .bind(user.id)
        .bind(device)
        .execute(&mut *tx)
        .await?;
    if result.rows_affected() == 1 {
        activity::record(
            &mut tx,
            user.id,
            if user.device == device {
                "Signed out"
            } else {
                "Revoked device"
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn logout(state: State<AppState>, user: User) -> ApiResult<StatusCode> {
    let id = user.device;
    revoke(state, user, Path(id)).await
}
async fn account(State(state): State<AppState>, user: User) -> ApiResult<Json<Value>> {
    let mut tx = user.begin(&state.pool).await?;
    // Unlike /devices (browser only), identify just this login so a user
    // can match it to the browser list without disclosing other devices.
    let data = sqlx::query_scalar(
        "SELECT jsonb_build_object('username',u.username,'user_id',u.id,
            'session',jsonb_build_object('reference',left(d.id::text,8),
                'expires',d.expires,'delegated',d.approved_by IS NOT NULL))
         FROM users u JOIN devices d ON d.user_id=u.id WHERE u.id=$1 AND d.id=$2",
    )
    .bind(user.id)
    .bind(user.device)
    .fetch_one(&mut *tx)
    .await?;
    Ok(Json(data))
}
async fn workspaces(State(state): State<AppState>, user: User) -> ApiResult<Json<Vec<Value>>> {
    let mut tx = user.begin(&state.pool).await?;
    Ok(Json(sqlx::query_scalar("SELECT jsonb_build_object('id',w.id,'name',w.name,'smtp_enabled',$2::boolean,'role',m.role,'campaign_id',m.campaign_id,'guest_until',m.guest_until,'library_access',m.library_access,'user_id',m.user_id,
        'username',u.username,'preferences',coalesce(s.preferences,'{}'::jsonb),'display_name',s.display_name,'default_visibility',coalesce(s.default_visibility,'private'),'owned_campaigns',ARRAY(SELECT campaign_id FROM campaign_owners o
          WHERE o.workspace_id=m.workspace_id AND o.user_id=m.user_id
        ),
        'departed_campaigns',ARRAY(SELECT campaign_id FROM campaign_departures d
          WHERE d.workspace_id=m.workspace_id AND d.user_id=m.user_id AND rejoined_as IS NULL),
        'campaign_roles',COALESCE((SELECT jsonb_object_agg(campaign_id,rejoined_as) FROM campaign_departures d
          WHERE d.workspace_id=m.workspace_id AND d.user_id=m.user_id AND rejoined_as IS NOT NULL),'{}'::jsonb)
        )
        FROM memberships m JOIN workspaces w ON w.id=m.workspace_id JOIN users u ON u.id=m.user_id LEFT JOIN account_settings s ON s.user_id=u.id WHERE m.user_id=$1 AND (m.guest_until IS NULL OR m.guest_until>clock_timestamp()) ORDER BY w.name,w.id").bind(user.id).bind(state.mail.is_some()).fetch_all(&mut *tx).await?))
}
async fn create_workspace(
    State(state): State<AppState>,
    user: User,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    user.account()?;
    let name = body["name"].as_str().ok_or(INVALID)?.trim();
    let mut tx = user.begin(&state.pool).await?;
    let (wid, cap) = new_workspace(&mut tx, user.id, name).await?;
    tx.commit().await?;
    Ok(Json(json!({"id":wid,"operator_limit":cap})))
}

async fn new_workspace(tx: &mut Tx, owner: Uuid, name: &str) -> ApiResult<(Uuid, Option<i64>)> {
    let name = name.trim();
    if name.is_empty() || name.len() > 160 {
        return Err(INVALID);
    }
    let wid = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces VALUES($1,$2)")
        .bind(wid)
        .bind(name)
        .execute(&mut **tx)
        .await?;
    let cap = media::quota::initialise(tx, wid).await?;
    sqlx::query("INSERT INTO memberships VALUES ($1,$2,'owner',NULL)")
        .bind(wid)
        .bind(owner)
        .execute(&mut **tx)
        .await?;
    admin::audit(
        tx,
        wid,
        owner,
        "Created workspace",
        None,
        None,
        Some("owner"),
    )
    .await?;
    Ok((wid, cap))
}

#[derive(Deserialize)]
struct MemberFilter {
    campaign_id: Option<Uuid>,
}
async fn members(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
    axum::extract::Query(filter): axum::extract::Query<MemberFilter>,
) -> ApiResult<Json<Vec<Value>>> {
    let (mut tx, m) = user.workspace(&state.pool, wid).await?;
    let scope = filter.campaign_id.or(m.campaign);
    if filter.campaign_id.is_none() && scope.is_some_and(|id| id.is_nil()) {
        return Ok(Json(vec![]));
    }
    if let Some(cid) = scope {
        m.check(cid, false)?;
    }
    let rows = sqlx::query_scalar(
        "SELECT jsonb_build_object('user_id',m.user_id,'name',coalesce(nullif(s.display_name,'') || ' (@' || u.username || ')',u.username),
            'role',CASE WHEN o.user_id IS NOT NULL THEN 'owner' ELSE COALESCE(d.rejoined_as,m.role) END,
            'campaign_owner',o.user_id IS NOT NULL OR COALESCE(d.rejoined_as,m.role)='owner','campaign_id',CASE WHEN m.campaign_id IS NULL THEN NULL ELSE coalesce($2,m.campaign_id) END,
            'guest_until',CASE WHEN $3 THEN m.guest_until END,
            'protected',m.role='owner' OR ($2::uuid IS NULL AND EXISTS(SELECT FROM campaign_owners c
                WHERE c.workspace_id=m.workspace_id AND c.user_id=m.user_id)))
         FROM memberships m JOIN users u ON u.id=m.user_id
         LEFT JOIN account_settings s ON s.user_id=m.user_id
         LEFT JOIN campaign_owners o ON (o.workspace_id,o.user_id,o.campaign_id)=($1,m.user_id,$2)
         LEFT JOIN campaign_departures d ON (d.workspace_id,d.user_id,d.campaign_id)=($1,m.user_id,$2)
         WHERE m.workspace_id=$1 AND (m.guest_until IS NULL OR m.guest_until>clock_timestamp()) AND ($2::uuid IS NULL OR m.campaign_id IS NULL OR m.campaign_id=$2 OR d.rejoined_as IS NOT NULL)
         AND (d.user_id IS NULL OR d.rejoined_as IS NOT NULL)
         ORDER BY u.username")
         .bind(wid).bind(scope).bind(m.role == "owner").fetch_all(&mut *tx).await?;
    Ok(Json(rows))
}
async fn remove(
    State(state): State<AppState>,
    user: User,
    Path((wid, target)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let mut tx = user.owner(&state.pool, wid).await?;
    sqlx::query("DELETE FROM memberships WHERE workspace_id=$1 AND user_id=$2 AND role<>'owner'
        AND NOT EXISTS (SELECT FROM campaign_owners WHERE workspace_id=$1 AND user_id=$2)
        AND NOT EXISTS (SELECT FROM campaign_transfers WHERE workspace_id=$1 AND $2 IN (sender,recipient)) RETURNING user_id")
        .bind(wid).bind(target).fetch_one(&mut *tx).await?;
    sqlx::query(
        "UPDATE materials SET recipients=array_remove(recipients,$2),version=version+1
        WHERE workspace_id=$1 AND $2=ANY(recipients)",
    )
    .bind(wid)
    .bind(target)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE inference_jobs SET status='cancelled',lease=NULL,prompt=NULL
        WHERE workspace_id=$1 AND requester=$2 AND status IN ('running','queued')",
    )
    .bind(wid)
    .bind(target)
    .execute(&mut *tx)
    .await?;
    crate::changes::workspace(&mut tx, wid).await?;
    admin::audit(
        &mut tx,
        wid,
        user.id,
        "Removed member",
        Some(target),
        None,
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// Only the wizard RPC can use this subject. Recheck the bound login in
// lock_device and the locked grant in the same transaction before use.
pub(super) async fn wizard_subject(pool: &PgPool, hash: &[u8]) -> ApiResult<(User, Uuid, Uuid)> {
    let (id,device,w,c) = sqlx::query_as("SELECT k.issuer,k.device,k.workspace_id,k.campaign_id FROM wizard_keys k JOIN devices d ON d.id=k.device AND d.user_id=k.issuer WHERE k.digest=$1 AND d.is_login AND least(k.expires,d.expires)>now()")
 .bind(hash).fetch_optional(pool).await?.ok_or(UNAUTH)?;
    Ok((
        User {
            id,
            device,
            login: true,
            metadata: false,
        },
        w,
        c,
    ))
}

#[cfg(test)]
mod account_tests {
    use super::{DeviceGrant, User, Uuid};

    #[test]
    fn interactive_sync_never_implies_account_administration() {
        let bearer =
            |login, native_sync| User::bearer(Uuid::nil(), Uuid::nil(), login, native_sync);
        let native = bearer(false, true);
        assert!(native.can_sync_metadata());
        assert!(native.account().is_err());

        let web = bearer(true, false);
        assert!(web.can_sync_metadata());
        assert!(web.account().is_ok());

        let limited = bearer(false, false);
        assert!(!limited.can_sync_metadata());
        assert!(limited.account().is_err());
    }

    #[test]
    fn only_native_qr_can_inherit_sync_from_a_signed_in_parent() {
        assert_eq!(DeviceGrant::interactive(true), DeviceGrant::Browser);
        assert_eq!(DeviceGrant::interactive(false), DeviceGrant::Native);
        assert_eq!(DeviceGrant::qr(false, true), DeviceGrant::Native);
        assert_eq!(DeviceGrant::qr(false, false), DeviceGrant::Limited);
        assert_eq!(DeviceGrant::qr(true, true), DeviceGrant::Limited);
        assert_eq!(DeviceGrant::qr(true, false), DeviceGrant::Limited);
    }

    #[test]
    fn signups_require_an_invitation_unless_explicitly_open() {
        use super::invitation_policy;
        assert_eq!(
            invitation_policy(&Err(std::env::VarError::NotPresent)),
            Ok(true)
        );
        for (s, required) in [("0", false), ("1", true), ("false", false), ("true", true)] {
            assert_eq!(invitation_policy(&Ok(s.to_owned())), Ok(required));
        }
        for invalid in ["", "no", "FALSE ", "off"] {
            assert!(invitation_policy(&Ok(invalid.to_owned())).is_err());
        }
    }

    #[test]
    fn passwords_use_salted_argon2id() {
        let a = super::hash("synthetic-test-only").expect("hash");
        let b = super::hash("synthetic-test-only").expect("hash");
        assert_ne!(a, b);
        assert!(a.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
    }
}
