use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use sqlx::SqliteExecutor;

pub const DEFAULT_ADMIN_USERNAME: &str = "admin";
pub const DEFAULT_ADMIN_PASSWORD: &str = "admin";

#[allow(dead_code)]
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct User {
    pub user_id: i64,
    pub username: String,
    pub password_hash: String,
    pub created_at: String,
}

#[derive(Debug, thiserror::Error)]
pub enum UserError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("password hashing failed")]
    Hash,
}

const MIN_PASSWORD_LENGTH: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PasswordError {
    #[error("Password lama salah")]
    WrongPassword,
    #[error("Password baru minimal 4 karakter")]
    TooShort,
    #[error("Konfirmasi password tidak cocok")]
    Mismatch,
}

pub fn validate_new_password(password: &str, confirmation: &str) -> Result<(), PasswordError> {
    if password.chars().count() < MIN_PASSWORD_LENGTH {
        return Err(PasswordError::TooShort);
    }
    if password != confirmation {
        return Err(PasswordError::Mismatch);
    }
    Ok(())
}

pub fn hash_password(password: &str) -> Result<String, UserError> {
    let hash: PasswordHash = Argon2::default()
        .hash_password(password.as_bytes())
        .map_err(|_| UserError::Hash)?;
    Ok(hash.to_string())
}

pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    PasswordHash::new(stored_hash).is_ok_and(|hash| {
        Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok()
    })
}

pub async fn find_by_id(
    executor: impl SqliteExecutor<'_>,
    user_id: i64,
) -> Result<Option<User>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM users WHERE user_id = ?")
        .bind(user_id)
        .fetch_optional(executor)
        .await
}

pub async fn find_by_username(
    executor: impl SqliteExecutor<'_>,
    username: &str,
) -> Result<Option<User>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM users WHERE username = ?")
        .bind(username)
        .fetch_optional(executor)
        .await
}

pub async fn count(executor: impl SqliteExecutor<'_>) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(executor)
        .await
}

pub async fn insert(
    executor: impl SqliteExecutor<'_>,
    username: &str,
    password: &str,
    now: &str,
) -> Result<i64, UserError> {
    let password_hash = hash_password(password)?;
    let result =
        sqlx::query("INSERT INTO users (username, password_hash, created_at) VALUES (?, ?, ?)")
            .bind(username)
            .bind(password_hash)
            .bind(now)
            .execute(executor)
            .await?;
    Ok(result.last_insert_rowid())
}

pub async fn update_password(
    executor: impl SqliteExecutor<'_>,
    user_id: i64,
    password: &str,
) -> Result<(), UserError> {
    let password_hash = hash_password(password)?;
    sqlx::query("UPDATE users SET password_hash = ? WHERE user_id = ?")
        .bind(password_hash)
        .bind(user_id)
        .execute(executor)
        .await?;
    Ok(())
}

pub async fn authenticate(
    executor: impl SqliteExecutor<'_>,
    username: &str,
    password: &str,
) -> Result<Option<User>, sqlx::Error> {
    let user = find_by_username(executor, username.trim()).await?;
    Ok(user.filter(|user| verify_password(password, &user.password_hash)))
}

pub async fn ensure_default_admin(
    executor: impl SqliteExecutor<'_> + Copy,
    now: &str,
) -> Result<(), UserError> {
    if count(executor).await? == 0 {
        insert(
            executor,
            DEFAULT_ADMIN_USERNAME,
            DEFAULT_ADMIN_PASSWORD,
            now,
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::memory_pool;

    const NOW: &str = "2026-12-09T10:00:00+07:00";

    #[test]
    fn verifies_correct_password() {
        let hash = hash_password("rahasia").expect("hash password");
        assert!(verify_password("rahasia", &hash));
    }

    #[test]
    fn rejects_wrong_password() {
        let hash = hash_password("rahasia").expect("hash password");
        assert!(!verify_password("salah", &hash));
    }

    #[test]
    fn rejects_malformed_hash() {
        assert!(!verify_password("rahasia", "bukan-hash"));
    }

    #[test]
    fn validates_new_password() {
        assert_eq!(validate_new_password("abcd", "abcd"), Ok(()));
        assert_eq!(
            validate_new_password("abc", "abc"),
            Err(PasswordError::TooShort)
        );
        assert_eq!(
            validate_new_password("abcd", "abce"),
            Err(PasswordError::Mismatch)
        );
    }

    #[tokio::test]
    async fn creates_default_admin_once() {
        let pool = memory_pool().await;
        ensure_default_admin(&pool, NOW)
            .await
            .expect("create admin");
        ensure_default_admin(&pool, NOW)
            .await
            .expect("skip existing admin");
        assert_eq!(count(&pool).await.ok(), Some(1));
    }

    #[tokio::test]
    async fn authenticates_default_admin() {
        let pool = memory_pool().await;
        ensure_default_admin(&pool, NOW)
            .await
            .expect("create admin");
        let user = authenticate(&pool, "admin", "admin")
            .await
            .expect("query user");
        assert!(user.is_some());
        let user = authenticate(&pool, "admin", "salah")
            .await
            .expect("query user");
        assert!(user.is_none());
    }
}
