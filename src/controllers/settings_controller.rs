use crate::models::gate::{self, GateInput, GateInputError};
use crate::models::setting::{self, Settings, SettingsInput};

use super::{AppContext, ControllerError};

pub async fn load(ctx: &AppContext) -> Result<Settings, ControllerError> {
    Ok(setting::load(&ctx.pool).await?)
}

pub async fn save(ctx: &AppContext, input: SettingsInput) -> Result<Settings, ControllerError> {
    let settings = input.parse()?;
    setting::save(&ctx.pool, &settings).await?;
    Ok(settings)
}

pub async fn save_gate(
    ctx: &AppContext,
    gate_id: Option<i64>,
    input: GateInput,
) -> Result<i64, ControllerError> {
    let input = input.normalized()?;
    let result = match gate_id {
        Some(id) => gate::update(&ctx.pool, id, &input).await.map(|()| id),
        None => gate::insert(&ctx.pool, &input).await,
    };
    result.map_err(|error| match error {
        sqlx::Error::Database(db) if db.is_unique_violation() => GateInputError::Duplicate.into(),
        other => other.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::test_support::test_app;
    use crate::models::gate::GateType;

    #[tokio::test]
    async fn rejects_duplicate_gate_sn() {
        let app = test_app().await;
        let input = GateInput {
            gate_name: "Gate Lain".into(),
            gate_sn: "GATE-IN-01".into(),
            device_sn: "ESP-02".into(),
            gate_type: GateType::In,
            is_active: true,
        };
        let result = save_gate(&app.ctx, None, input).await;
        assert!(matches!(
            result,
            Err(ControllerError::GateInput(GateInputError::Duplicate))
        ));
    }

    #[tokio::test]
    async fn saves_valid_settings() {
        let app = test_app().await;
        let input = SettingsInput {
            timezone_offset: "+08:00".into(),
            mqtt_host: "broker.mqtt.cool".into(),
            mqtt_port: "1884".into(),
            enroll_timeout: "60".into(),
        };
        save(&app.ctx, input).await.expect("save settings");
        assert_eq!(load(&app.ctx).await.expect("load").enroll_timeout_secs, 60);
    }
}
