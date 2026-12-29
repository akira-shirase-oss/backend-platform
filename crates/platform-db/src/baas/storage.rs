//! Per-project object storage metadata (buckets and files) plus signed-URL verification.

use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::crypto::{ct_eq, hmac_sha256_hex};

use super::{BaasError, jwt_secret};

/// Storage bucket configuration & live usage summary.
#[derive(Debug, Clone, Serialize)]
pub struct Bucket {
    pub id: Uuid,
    pub project: String,
    pub name: String,
    pub public: bool,
    pub max_file_bytes: i64,
    pub allowed_mime_types: Vec<String>,
    pub file_count: i64,
    pub total_bytes: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Stored file object metadata.
#[derive(Debug, Clone, Serialize)]
pub struct FileObject {
    pub id: Uuid,
    pub project: String,
    pub bucket: String,
    pub object_path: String,
    pub content_type: String,
    pub size_bytes: i64,
    pub sha256: String,
    #[serde(skip_serializing)]
    pub storage_key: String,
    pub owner_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Validates a bucket name (`^[a-z0-9][a-z0-9-]{1,61}[a-z0-9]$`).
pub fn is_valid_bucket_name(name: &str) -> bool {
    let b = name.as_bytes();
    if b.len() < 3 || b.len() > 63 {
        return false;
    }
    let is_alnum = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    is_alnum(b[0]) && is_alnum(b[b.len() - 1]) && b.iter().all(|&c| is_alnum(c) || c == b'-')
}

/// Normalizes and validates an object path (no leading slash, no `..`, no null bytes).
pub fn normalize_object_path(raw: &str) -> Result<String, BaasError> {
    let trimmed = raw.trim().trim_start_matches('/');
    if trimmed.is_empty() || trimmed.len() > 512 || trimmed.contains('\0') || trimmed.contains('\\')
    {
        return Err(BaasError::Validation("invalid object path".to_owned()));
    }
    for segment in trimmed.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(BaasError::Validation(
                "object path cannot contain empty, '.', or '..' segments".to_owned(),
            ));
        }
    }
    Ok(trimmed.to_owned())
}

#[derive(sqlx::FromRow)]
struct BucketRow {
    id: Uuid,
    project: String,
    name: String,
    public: bool,
    max_file_bytes: i64,
    allowed_mime_types: Value,
    file_count: i64,
    total_bytes: i64,
    created_at: OffsetDateTime,
}

impl BucketRow {
    fn into_bucket(self) -> Bucket {
        let allowed_mime_types =
            serde_json::from_value(self.allowed_mime_types).unwrap_or_default();
        Bucket {
            id: self.id,
            project: self.project,
            name: self.name,
            public: self.public,
            max_file_bytes: self.max_file_bytes,
            allowed_mime_types,
            file_count: self.file_count,
            total_bytes: self.total_bytes,
            created_at: self.created_at,
        }
    }
}

/// Creates a new storage bucket in `project`.
pub async fn create_bucket(
    pool: &PgPool,
    project: &str,
    name: &str,
    public: bool,
    max_file_bytes: Option<i64>,
    allowed_mime_types: Vec<String>,
) -> Result<Bucket, BaasError> {
    if !is_valid_bucket_name(name) {
        return Err(BaasError::Validation(
            "bucket name must be 3-63 lowercase letters, digits, or hyphens".to_owned(),
        ));
    }
    let max_bytes = max_file_bytes.unwrap_or(10 * 1024 * 1024);
    if !(1024..=52_428_800).contains(&max_bytes) {
        return Err(BaasError::Validation(
            "max_file_bytes must be between 1 KiB and 50 MiB".to_owned(),
        ));
    }
    let mimes_json = serde_json::to_value(&allowed_mime_types)
        .map_err(|e| BaasError::Validation(format!("mime types json: {e}")))?;

    let row = sqlx::query_as::<_, BucketRow>(
        "INSERT INTO baas_buckets (id, project, name, public, max_file_bytes, allowed_mime_types)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, project, name, public, max_file_bytes, allowed_mime_types,
                   0::bigint AS file_count, 0::bigint AS total_bytes, created_at",
    )
    .bind(Uuid::now_v7())
    .bind(project)
    .bind(name)
    .bind(public)
    .bind(max_bytes)
    .bind(&mimes_json)
    .fetch_one(pool)
    .await?;
    Ok(row.into_bucket())
}

/// Lists all buckets in `project` with file counts and total bytes.
pub async fn list_buckets(pool: &PgPool, project: &str) -> Result<Vec<Bucket>, BaasError> {
    let rows = sqlx::query_as::<_, BucketRow>(
        "SELECT b.id, b.project, b.name, b.public, b.max_file_bytes, b.allowed_mime_types,
                (SELECT COUNT(*)::bigint FROM baas_files f WHERE f.bucket_id = b.id) AS file_count,
                (SELECT COALESCE(SUM(f.size_bytes), 0)::bigint FROM baas_files f WHERE f.bucket_id = b.id) AS total_bytes,
                b.created_at
           FROM baas_buckets b
          WHERE b.project = $1
          ORDER BY b.name ASC
          LIMIT 100",
    )
    .bind(project)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(BucketRow::into_bucket).collect())
}

/// Fetches a bucket by `project` and `name`.
pub async fn get_bucket(pool: &PgPool, project: &str, name: &str) -> Result<Bucket, BaasError> {
    let row = sqlx::query_as::<_, BucketRow>(
        "SELECT b.id, b.project, b.name, b.public, b.max_file_bytes, b.allowed_mime_types,
                (SELECT COUNT(*)::bigint FROM baas_files f WHERE f.bucket_id = b.id) AS file_count,
                (SELECT COALESCE(SUM(f.size_bytes), 0)::bigint FROM baas_files f WHERE f.bucket_id = b.id) AS total_bytes,
                b.created_at
           FROM baas_buckets b
          WHERE b.project = $1 AND b.name = $2",
    )
    .bind(project)
    .bind(name)
    .fetch_optional(pool)
    .await?
    .ok_or(BaasError::NotFound("bucket"))?;
    Ok(row.into_bucket())
}

/// Updates a bucket's public flag or max file size.
pub async fn update_bucket(
    pool: &PgPool,
    project: &str,
    name: &str,
    public: Option<bool>,
    max_file_bytes: Option<i64>,
) -> Result<Bucket, BaasError> {
    if let Some(m) = max_file_bytes
        && !(1024..=52_428_800).contains(&m)
    {
        return Err(BaasError::Validation(
            "max_file_bytes must be between 1 KiB and 50 MiB".to_owned(),
        ));
    }
    let row = sqlx::query_as::<_, BucketRow>(
        "UPDATE baas_buckets b
            SET public = COALESCE($3, b.public),
                max_file_bytes = COALESCE($4, b.max_file_bytes)
          WHERE b.project = $1 AND b.name = $2
      RETURNING b.id, b.project, b.name, b.public, b.max_file_bytes, b.allowed_mime_types,
                (SELECT COUNT(*)::bigint FROM baas_files f WHERE f.bucket_id = b.id) AS file_count,
                (SELECT COALESCE(SUM(f.size_bytes), 0)::bigint FROM baas_files f WHERE f.bucket_id = b.id) AS total_bytes,
                b.created_at",
    )
    .bind(project)
    .bind(name)
    .bind(public)
    .bind(max_file_bytes)
    .fetch_optional(pool)
    .await?
    .ok_or(BaasError::NotFound("bucket"))?;
    Ok(row.into_bucket())
}

/// Deletes a bucket and returns the `storage_key`s of deleted files so the caller can unlink blobs.
pub async fn delete_bucket(
    pool: &PgPool,
    project: &str,
    name: &str,
) -> Result<Vec<String>, BaasError> {
    let bucket = get_bucket(pool, project, name).await?;
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT storage_key FROM baas_files WHERE bucket_id = $1 AND project = $2",
    )
    .bind(bucket.id)
    .bind(project)
    .fetch_all(pool)
    .await?;
    sqlx::query("DELETE FROM baas_buckets WHERE id = $1 AND project = $2")
        .bind(bucket.id)
        .bind(project)
        .execute(pool)
        .await?;
    Ok(keys)
}

#[derive(sqlx::FromRow)]
struct FileRow {
    id: Uuid,
    project: String,
    object_path: String,
    content_type: String,
    size_bytes: i64,
    sha256: String,
    storage_key: String,
    owner_id: Option<Uuid>,
    created_at: OffsetDateTime,
}

/// Records or overwrites file metadata in `bucket`; returns `(FileObject, Option<old_storage_key>)`.
#[expect(
    clippy::too_many_arguments,
    reason = "file metadata upsert fields map 1:1 to baas_files columns"
)]
pub async fn upsert_file(
    pool: &PgPool,
    bucket: &Bucket,
    object_path: &str,
    content_type: &str,
    size_bytes: i64,
    sha256: &str,
    storage_key: &str,
    owner_id: Option<Uuid>,
) -> Result<(FileObject, Option<String>), BaasError> {
    let path = normalize_object_path(object_path)?;
    let old_key: Option<String> = sqlx::query_scalar(
        "SELECT storage_key FROM baas_files WHERE bucket_id = $1 AND object_path = $2",
    )
    .bind(bucket.id)
    .bind(&path)
    .fetch_optional(pool)
    .await?;

    let row = sqlx::query_as::<_, FileRow>(
        "INSERT INTO baas_files (id, project, bucket_id, object_path, content_type, size_bytes, sha256, storage_key, owner_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (bucket_id, object_path) DO UPDATE
            SET content_type = EXCLUDED.content_type,
                size_bytes = EXCLUDED.size_bytes,
                sha256 = EXCLUDED.sha256,
                storage_key = EXCLUDED.storage_key,
                owner_id = EXCLUDED.owner_id,
                created_at = now()
         RETURNING id, project, object_path, content_type, size_bytes, sha256, storage_key, owner_id, created_at",
    )
    .bind(Uuid::now_v7())
    .bind(&bucket.project)
    .bind(bucket.id)
    .bind(&path)
    .bind(content_type)
    .bind(size_bytes)
    .bind(sha256)
    .bind(storage_key)
    .bind(owner_id)
    .fetch_one(pool)
    .await?;

    Ok((
        FileObject {
            id: row.id,
            project: row.project,
            bucket: bucket.name.clone(),
            object_path: row.object_path,
            content_type: row.content_type,
            size_bytes: row.size_bytes,
            sha256: row.sha256,
            storage_key: row.storage_key,
            owner_id: row.owner_id,
            created_at: row.created_at,
        },
        old_key,
    ))
}

/// Lists all files in `bucket`.
pub async fn list_files(pool: &PgPool, bucket: &Bucket) -> Result<Vec<FileObject>, BaasError> {
    let rows = sqlx::query_as::<_, FileRow>(
        "SELECT id, project, object_path, content_type, size_bytes, sha256, storage_key, owner_id, created_at
           FROM baas_files
          WHERE bucket_id = $1 AND project = $2
          ORDER BY created_at DESC
          LIMIT 200",
    )
    .bind(bucket.id)
    .bind(&bucket.project)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| FileObject {
            id: row.id,
            project: row.project,
            bucket: bucket.name.clone(),
            object_path: row.object_path,
            content_type: row.content_type,
            size_bytes: row.size_bytes,
            sha256: row.sha256,
            storage_key: row.storage_key,
            owner_id: row.owner_id,
            created_at: row.created_at,
        })
        .collect())
}

/// Fetches a single file object by path.
pub async fn get_file(
    pool: &PgPool,
    bucket: &Bucket,
    object_path: &str,
) -> Result<FileObject, BaasError> {
    let path = normalize_object_path(object_path)?;
    let row = sqlx::query_as::<_, FileRow>(
        "SELECT id, project, object_path, content_type, size_bytes, sha256, storage_key, owner_id, created_at
           FROM baas_files
          WHERE bucket_id = $1 AND project = $2 AND object_path = $3",
    )
    .bind(bucket.id)
    .bind(&bucket.project)
    .bind(&path)
    .fetch_optional(pool)
    .await?
    .ok_or(BaasError::NotFound("file"))?;
    Ok(FileObject {
        id: row.id,
        project: row.project,
        bucket: bucket.name.clone(),
        object_path: row.object_path,
        content_type: row.content_type,
        size_bytes: row.size_bytes,
        sha256: row.sha256,
        storage_key: row.storage_key,
        owner_id: row.owner_id,
        created_at: row.created_at,
    })
}

/// Deletes a file record and returns its `storage_key`.
pub async fn delete_file(
    pool: &PgPool,
    bucket: &Bucket,
    object_path: &str,
) -> Result<String, BaasError> {
    let path = normalize_object_path(object_path)?;
    let key: Option<String> = sqlx::query_scalar(
        "DELETE FROM baas_files
          WHERE bucket_id = $1 AND project = $2 AND object_path = $3
      RETURNING storage_key",
    )
    .bind(bucket.id)
    .bind(&bucket.project)
    .bind(&path)
    .fetch_optional(pool)
    .await?;
    key.ok_or(BaasError::NotFound("file"))
}

/// Computes an expiring HMAC-SHA256 signature for downloading a private storage object.
pub async fn sign_object_url(
    pool: &PgPool,
    project: &str,
    bucket: &str,
    object_path: &str,
    expires_at_unix: i64,
) -> Result<String, BaasError> {
    let secret = jwt_secret(pool, project).await?;
    let msg = format!("storage:{project}:{bucket}:{object_path}:{expires_at_unix}");
    Ok(hmac_sha256_hex(secret.as_bytes(), msg.as_bytes()))
}

/// Verifies an expiring signed URL token in constant time.
pub async fn verify_signed_object_url(
    pool: &PgPool,
    project: &str,
    bucket: &str,
    object_path: &str,
    expires_at_unix: i64,
    token: &str,
) -> Result<bool, BaasError> {
    if expires_at_unix <= OffsetDateTime::now_utc().unix_timestamp() {
        return Ok(false);
    }
    let expected = sign_object_url(pool, project, bucket, object_path, expires_at_unix).await?;
    Ok(ct_eq(expected.as_bytes(), token.as_bytes()))
}
