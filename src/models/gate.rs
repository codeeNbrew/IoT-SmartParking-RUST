use sqlx::SqliteExecutor;

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(rename_all = "UPPERCASE")]
pub enum GateType {
    In,
    Out,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Gate {
    pub gate_id: i64,
    pub gate_name: String,
    pub gate_sn: String,
    pub device_sn: String,
    pub gate_type: GateType,
    pub is_active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateInput {
    pub gate_name: String,
    pub gate_sn: String,
    pub device_sn: String,
    pub gate_type: GateType,
    pub is_active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GateInputError {
    #[error("Nama, SN gate, dan SN perangkat wajib diisi")]
    MissingField,
    #[error("Nama atau SN gate sudah dipakai")]
    Duplicate,
}

impl GateInput {
    pub fn normalized(self) -> Result<Self, GateInputError> {
        let gate_name = self.gate_name.trim().to_owned();
        let gate_sn = self.gate_sn.trim().to_owned();
        let device_sn = self.device_sn.trim().to_owned();
        if gate_name.is_empty() || gate_sn.is_empty() || device_sn.is_empty() {
            return Err(GateInputError::MissingField);
        }
        Ok(Self {
            gate_name,
            gate_sn,
            device_sn,
            ..self
        })
    }
}

pub async fn insert(
    executor: impl SqliteExecutor<'_>,
    input: &GateInput,
) -> Result<i64, sqlx::Error> {
    let result = sqlx::query(
        "INSERT INTO gates (gate_name, gate_sn, device_sn, gate_type, is_active)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&input.gate_name)
    .bind(&input.gate_sn)
    .bind(&input.device_sn)
    .bind(input.gate_type)
    .bind(input.is_active)
    .execute(executor)
    .await?;
    Ok(result.last_insert_rowid())
}

pub async fn update(
    executor: impl SqliteExecutor<'_>,
    gate_id: i64,
    input: &GateInput,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE gates SET gate_name = ?, gate_sn = ?, device_sn = ?, gate_type = ?, is_active = ?
         WHERE gate_id = ?",
    )
    .bind(&input.gate_name)
    .bind(&input.gate_sn)
    .bind(&input.device_sn)
    .bind(input.gate_type)
    .bind(input.is_active)
    .bind(gate_id)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn find_active_by_sn(
    executor: impl SqliteExecutor<'_>,
    gate_sn: &str,
) -> Result<Option<Gate>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM gates WHERE gate_sn = ? AND is_active = 1")
        .bind(gate_sn)
        .fetch_optional(executor)
        .await
}

pub async fn find_by_id(
    executor: impl SqliteExecutor<'_>,
    gate_id: i64,
) -> Result<Option<Gate>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM gates WHERE gate_id = ?")
        .bind(gate_id)
        .fetch_optional(executor)
        .await
}

pub async fn list_all(executor: impl SqliteExecutor<'_>) -> Result<Vec<Gate>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM gates ORDER BY gate_id")
        .fetch_all(executor)
        .await
}

pub async fn has_active_out_gate(executor: impl SqliteExecutor<'_>) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM gates WHERE gate_type = 'OUT' AND is_active = 1)",
    )
    .fetch_one(executor)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::memory_pool;

    #[tokio::test]
    async fn finds_seeded_active_gate() {
        let pool = memory_pool().await;
        let gate = find_active_by_sn(&pool, "GATE-IN-01")
            .await
            .expect("query gate")
            .expect("gate exists");
        assert_eq!(gate.gate_type, GateType::In);
        assert_eq!(gate.device_sn, "ESP-01");
    }

    #[tokio::test]
    async fn ignores_inactive_gate() {
        let pool = memory_pool().await;
        let gate = find_active_by_sn(&pool, "GATE-OUT-01")
            .await
            .expect("query gate");
        assert!(gate.is_none());
    }

    #[tokio::test]
    async fn seeded_out_gate_is_inactive() {
        let pool = memory_pool().await;
        assert!(!has_active_out_gate(&pool).await.expect("query gates"));
    }

    fn input() -> GateInput {
        GateInput {
            gate_name: " Gate Keluar 2 ".into(),
            gate_sn: " GATE-OUT-02 ".into(),
            device_sn: "ESP-02".into(),
            gate_type: GateType::Out,
            is_active: true,
        }
    }

    #[test]
    fn normalizes_gate_input() {
        let gate = input().normalized().expect("valid input");
        assert_eq!(gate.gate_name, "Gate Keluar 2");
        assert_eq!(gate.gate_sn, "GATE-OUT-02");
    }

    #[test]
    fn rejects_missing_gate_field() {
        let gate = GateInput {
            device_sn: " ".into(),
            ..input()
        };
        assert_eq!(gate.normalized(), Err(GateInputError::MissingField));
    }

    #[tokio::test]
    async fn activating_out_gate_enables_passback() {
        let pool = memory_pool().await;
        let gate = input().normalized().expect("valid input");
        insert(&pool, &gate).await.expect("insert gate");
        assert!(has_active_out_gate(&pool).await.expect("query gates"));
    }

    #[tokio::test]
    async fn updates_gate() {
        let pool = memory_pool().await;
        let gate = GateInput {
            is_active: true,
            ..input().normalized().expect("valid input")
        };
        update(&pool, 2, &gate).await.expect("update gate");
        let stored = find_by_id(&pool, 2)
            .await
            .expect("query")
            .expect("gate exists");
        assert_eq!(stored.gate_sn, "GATE-OUT-02");
        assert!(stored.is_active);
    }
}
