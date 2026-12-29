//! Per-project end-user authentication: signup, login, PBKDF2-HMAC-SHA256 password hashing,
//! HS256 JWT access tokens, refresh token rotation, logout revocation, and admin user ops.

use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::crypto::{
    JwtClaims, hash_password, random_hex, sha256_hex, sign_jwt, verify_jwt, verify_password,
};

use super::{BaasError, get_settings, jwt_secret};

const ACCESS_TOKEN_TTL_SECS: i64 = 3_600;
const REFRESH_TOKEN_TTL_DAYS: i64 = 14;

/// Public representation of a project end-user (never includes `password_hash`).
#[derive(Debug, Clone, Serialize)]
pub struct EndUser {
    pub id: Uuid,
    pub project: String,
    pub email: String,
    pub name: String,
    pub role: String,
    pub metadata: Value,
    pub disabled: bool,
    pub email_verified: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_sign_in_at: Option<OffsetDateTime>,
}

/// Auth response returned on signup, login, or refresh.
#[derive(Debug, Clone, Serialize)]
pub struct AuthSessionResponse {
    pub user: EndUser,
    pub access_token: String,
    pub refresh_token: String,
    pub token_type: &'static str,
    pub expires_in: i64,
}

#[derive(sqlx::FromRow)]
struct UserRow {
    id: Uuid,
    project: String,
    email: String,
    password_hash: String,
    name: String,
    role: String,
    metadata: Value,
    disabled: bool,
    email_verified: bool,
    created_at: OffsetDateTime,
    last_sign_in_at: Option<OffsetDateTime>,
}

impl UserRow {
    fn into_public(self) -> EndUser {
        EndUser {
            id: self.id,
            project: self.project,
            email: self.email,
            name: self.name,
            role: self.role,
            metadata: self.metadata,
            disabled: self.disabled,
            email_verified: self.email_verified,
            created_at: self.created_at,
            last_sign_in_at: self.last_sign_in_at,
        }
    }
}

fn normalize_email(raw: &str) -> Result<String, BaasError> {
    let email = raw.trim().to_ascii_lowercase();
    if email.len() < 3
        || email.len() > 254
        || !email.contains('@')
        || email.contains(char::is_whitespace)
    {
        return Err(BaasError::Validation("invalid email address".to_owned()));
    }
    Ok(email)
}

fn validate_password(password: &str) -> Result<(), BaasError> {
    if password.len() < 8 || password.len() > 128 {
        return Err(BaasError::Validation(
            "password must be between 8 and 128 characters".to_owned(),
        ));
    }
    Ok(())
}

async fn mint_session(
    pool: &PgPool,
    user: EndUser,
    user_agent: &str,
) -> Result<AuthSessionResponse, BaasError> {
    let secret = jwt_secret(pool, &user.project).await?;
    let now = OffsetDateTime::now_utc();
    let iat = now.unix_timestamp();
    let exp = iat + ACCESS_TOKEN_TTL_SECS;
    let claims = JwtClaims {
        sub: user.id,
        project: user.project.clone(),
        email: user.email.clone(),
        role: user.role.clone(),
        iat,
        exp,
    };
    let access_token = sign_jwt(&claims, &secret)
        .map_err(|e| BaasError::Validation(format!("failed to sign jwt: {e}")))?;

    let refresh_raw = format!("bp_rt_{}", random_hex::<24>());
    let refresh_hash = sha256_hex(refresh_raw.as_bytes());
    let expires_at = now + Duration::days(REFRESH_TOKEN_TTL_DAYS);
    let ua: String = user_agent.chars().take(200).collect();

    sqlx::query(
        "INSERT INTO baas_sessions (id, project, user_id, refresh_token_hash, user_agent, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(Uuid::now_v7())
    .bind(&user.project)
    .bind(user.id)
    .bind(&refresh_hash)
    .bind(&ua)
    .bind(expires_at)
    .execute(pool)
    .await?;

    Ok(AuthSessionResponse {
        user,
        access_token,
        refresh_token: refresh_raw,
        token_type: "Bearer",
        expires_in: ACCESS_TOKEN_TTL_SECS,
    })
}

/// Registers a new end-user (honoring `allow_signup`) and issues a live session.
pub async fn signup_user(
    pool: &PgPool,
    project: &str,
    email: &str,
    password: &str,
    name: &str,
    user_agent: &str,
) -> Result<AuthSessionResponse, BaasError> {
    let settings = get_settings(pool, project).await?;
    if !settings.allow_signup {
        return Err(BaasError::Forbidden(
            "public signups are disabled for this project".to_owned(),
        ));
    }
    let user =
        create_user_inner(pool, project, email, password, name, "authenticated", false).await?;
    mint_session(pool, user, user_agent).await
}

/// Admin user creation (bypasses `allow_signup`).
pub async fn admin_create_user(
    pool: &PgPool,
    project: &str,
    email: &str,
    password: &str,
    name: &str,
    email_verified: bool,
) -> Result<EndUser, BaasError> {
    create_user_inner(
        pool,
        project,
        email,
        password,
        name,
        "authenticated",
        email_verified,
    )
    .await
}

async fn create_user_inner(
    pool: &PgPool,
    project: &str,
    email: &str,
    password: &str,
    name: &str,
    role: &str,
    email_verified: bool,
) -> Result<EndUser, BaasError> {
    let normalized = normalize_email(email)?;
    validate_password(password)?;
    let trimmed_name: String = name.trim().chars().take(120).collect();
    let pw_hash = hash_password(password);
    let id = Uuid::now_v7();

    let row = sqlx::query_as::<_, UserRow>(
        "INSERT INTO baas_users (id, project, email, password_hash, name, role, email_verified, last_sign_in_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now())
         RETURNING id, project, email, password_hash, name, role, metadata, disabled, email_verified, created_at, last_sign_in_at",
    )
    .bind(id)
    .bind(project)
    .bind(&normalized)
    .bind(&pw_hash)
    .bind(&trimmed_name)
    .bind(role)
    .bind(email_verified)
    .fetch_one(pool)
    .await?;
    Ok(row.into_public())
}

/// Signs in an existing end-user by email + password.
pub async fn login_user(
    pool: &PgPool,
    project: &str,
    email: &str,
    password: &str,
    user_agent: &str,
) -> Result<AuthSessionResponse, BaasError> {
    let normalized = normalize_email(email)?;
    let row = sqlx::query_as::<_, UserRow>(
        "SELECT id, project, email, password_hash, name, role, metadata, disabled, email_verified, created_at, last_sign_in_at
           FROM baas_users
          WHERE project = $1 AND email = $2",
    )
    .bind(project)
    .bind(&normalized)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| BaasError::Unauthorized("invalid email or password".to_owned()))?;

    if !verify_password(password, &row.password_hash) {
        return Err(BaasError::Unauthorized(
            "invalid email or password".to_owned(),
        ));
    }
    if row.disabled {
        return Err(BaasError::Forbidden("account is disabled".to_owned()));
    }
    sqlx::query("UPDATE baas_users SET last_sign_in_at = now(), updated_at = now() WHERE id = $1")
        .bind(row.id)
        .execute(pool)
        .await?;

    let mut user = row.into_public();
    user.last_sign_in_at = Some(OffsetDateTime::now_utc());
    mint_session(pool, user, user_agent).await
}

/// Rotates a refresh token and mints a fresh access + refresh pair.
pub async fn refresh_session(
    pool: &PgPool,
    project: &str,
    refresh_token: &str,
    user_agent: &str,
) -> Result<AuthSessionResponse, BaasError> {
    let hash = sha256_hex(refresh_token.as_bytes());
    let user_id: Option<Uuid> = sqlx::query_scalar(
        "UPDATE baas_sessions
            SET revoked_at = now()
          WHERE project = $1
            AND refresh_token_hash = $2
            AND revoked_at IS NULL
            AND expires_at > now()
      RETURNING user_id",
    )
    .bind(project)
    .bind(&hash)
    .fetch_optional(pool)
    .await?;

    let Some(uid) = user_id else {
        return Err(BaasError::Unauthorized(
            "invalid or expired refresh token".to_owned(),
        ));
    };
    let user = get_user(pool, project, uid).await?;
    if user.disabled {
        return Err(BaasError::Forbidden("account is disabled".to_owned()));
    }
    mint_session(pool, user, user_agent).await
}

/// Revokes a refresh token on logout.
pub async fn logout_session(
    pool: &PgPool,
    project: &str,
    refresh_token: &str,
) -> Result<(), BaasError> {
    let hash = sha256_hex(refresh_token.as_bytes());
    sqlx::query(
        "UPDATE baas_sessions
            SET revoked_at = now()
          WHERE project = $1 AND refresh_token_hash = $2 AND revoked_at IS NULL",
    )
    .bind(project)
    .bind(&hash)
    .execute(pool)
    .await?;
    Ok(())
}

/// Verifies an end-user HS256 JWT and confirms the user still exists and is not disabled.
pub async fn verify_user_jwt(
    pool: &PgPool,
    project: &str,
    token: &str,
) -> Result<Option<EndUser>, BaasError> {
    let secret = jwt_secret(pool, project).await?;
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let Some(claims) = verify_jwt(token, &secret, project, now) else {
        return Ok(None);
    };
    let Ok(user) = get_user(pool, project, claims.sub).await else {
        return Ok(None);
    };
    if user.disabled {
        return Ok(None);
    }
    Ok(Some(user))
}

/// Fetches a user by ID within `project`.
pub async fn get_user(pool: &PgPool, project: &str, user_id: Uuid) -> Result<EndUser, BaasError> {
    let row = sqlx::query_as::<_, UserRow>(
        "SELECT id, project, email, password_hash, name, role, metadata, disabled, email_verified, created_at, last_sign_in_at
           FROM baas_users
          WHERE id = $1 AND project = $2",
    )
    .bind(user_id)
    .bind(project)
    .fetch_optional(pool)
    .await?
    .ok_or(BaasError::NotFound("user"))?;
    Ok(row.into_public())
}

/// Lists end-users in `project` (newest first, optional email/name search).
pub async fn list_users(
    pool: &PgPool,
    project: &str,
    search: Option<&str>,
    limit: i64,
) -> Result<Vec<EndUser>, BaasError> {
    let cap = if limit <= 0 { 100 } else { limit.min(200) };
    let pattern = search
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{s}%"));
    let rows = sqlx::query_as::<_, UserRow>(
        "SELECT id, project, email, password_hash, name, role, metadata, disabled, email_verified, created_at, last_sign_in_at
           FROM baas_users
          WHERE project = $1
            AND ($2::text IS NULL OR email ILIKE $2 OR name ILIKE $2)
          ORDER BY created_at DESC
          LIMIT $3",
    )
    .bind(project)
    .bind(pattern.as_deref())
    .bind(cap)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(UserRow::into_public).collect())
}

/// Updates admin-controlled user flags (`disabled`, `email_verified`, `name`).
pub async fn admin_update_user(
    pool: &PgPool,
    project: &str,
    user_id: Uuid,
    disabled: Option<bool>,
    email_verified: Option<bool>,
    name: Option<&str>,
) -> Result<EndUser, BaasError> {
    let row = sqlx::query_as::<_, UserRow>(
        "UPDATE baas_users
            SET disabled = COALESCE($3, disabled),
                email_verified = COALESCE($4, email_verified),
                name = COALESCE($5, name),
                updated_at = now()
          WHERE id = $1 AND project = $2
      RETURNING id, project, email, password_hash, name, role, metadata, disabled, email_verified, created_at, last_sign_in_at",
    )
    .bind(user_id)
    .bind(project)
    .bind(disabled)
    .bind(email_verified)
    .bind(name.map(|n| n.trim().chars().take(120).collect::<String>()))
    .fetch_optional(pool)
    .await?
    .ok_or(BaasError::NotFound("user"))?;

    if disabled == Some(true) {
        let _ = revoke_user_sessions(pool, project, user_id).await;
    }
    Ok(row.into_public())
}

/// Revokes all active refresh sessions for a user.
pub async fn revoke_user_sessions(
    pool: &PgPool,
    project: &str,
    user_id: Uuid,
) -> Result<u64, BaasError> {
    let affected = sqlx::query(
        "UPDATE baas_sessions
            SET revoked_at = now()
          WHERE project = $1 AND user_id = $2 AND revoked_at IS NULL",
    )
    .bind(project)
    .bind(user_id)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected)
}

/// Deletes an end-user and cascades their sessions.
pub async fn admin_delete_user(
    pool: &PgPool,
    project: &str,
    user_id: Uuid,
) -> Result<(), BaasError> {
    let affected = sqlx::query("DELETE FROM baas_users WHERE id = $1 AND project = $2")
        .bind(user_id)
        .bind(project)
        .execute(pool)
        .await?
        .rows_affected();
    if affected == 0 {
        return Err(BaasError::NotFound("user"));
    }
    Ok(())
}
