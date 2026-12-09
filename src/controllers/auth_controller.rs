use crate::models::user::{self, PasswordError, User};

use super::{AppContext, ControllerError};

pub async fn login(
    ctx: &AppContext,
    username: &str,
    password: &str,
) -> Result<User, ControllerError> {
    user::authenticate(&ctx.pool, username, password)
        .await?
        .ok_or(ControllerError::InvalidLogin)
}

pub async fn change_password(
    ctx: &AppContext,
    user_id: i64,
    old_password: &str,
    new_password: &str,
    confirmation: &str,
) -> Result<(), ControllerError> {
    let current = user::find_by_id(&ctx.pool, user_id)
        .await?
        .ok_or(ControllerError::InvalidLogin)?;
    if !user::verify_password(old_password, &current.password_hash) {
        return Err(PasswordError::WrongPassword.into());
    }
    user::validate_new_password(new_password, confirmation)?;
    user::update_password(&ctx.pool, user_id, new_password).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::test_support::test_app;

    const NOW: &str = "2026-12-09T10:00:00+07:00";

    #[tokio::test]
    async fn login_rejects_wrong_password() {
        let app = test_app().await;
        user::ensure_default_admin(&app.ctx.pool, NOW)
            .await
            .expect("create admin");
        let result = login(&app.ctx, "admin", "salah").await;
        assert!(matches!(result, Err(ControllerError::InvalidLogin)));
    }

    #[tokio::test]
    async fn changes_password() {
        let app = test_app().await;
        user::ensure_default_admin(&app.ctx.pool, NOW)
            .await
            .expect("create admin");
        let admin = login(&app.ctx, "admin", "admin").await.expect("login");

        change_password(&app.ctx, admin.user_id, "admin", "baru123", "baru123")
            .await
            .expect("change password");

        assert!(login(&app.ctx, "admin", "admin").await.is_err());
        assert!(login(&app.ctx, "admin", "baru123").await.is_ok());
    }

    #[tokio::test]
    async fn change_password_requires_old_password() {
        let app = test_app().await;
        user::ensure_default_admin(&app.ctx.pool, NOW)
            .await
            .expect("create admin");
        let admin = login(&app.ctx, "admin", "admin").await.expect("login");
        let result = change_password(&app.ctx, admin.user_id, "salah", "baru123", "baru123").await;
        assert!(matches!(
            result,
            Err(ControllerError::Password(PasswordError::WrongPassword))
        ));
    }
}
