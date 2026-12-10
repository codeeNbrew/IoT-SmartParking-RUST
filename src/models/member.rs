use chrono::{DateTime, FixedOffset, NaiveDate};
use sqlx::SqliteExecutor;

use super::card_id::normalize_card_id;
use super::gate::GateType;
use super::timestamp;

#[allow(dead_code)]
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Member {
    pub member_id: i64,
    pub card_id: String,
    pub name: String,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub plate_number: Option<String>,
    pub is_active: bool,
    pub anti_passback: bool,
    pub active_at: String,
    pub expired_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct MemberForm {
    pub card_id: String,
    pub name: String,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub plate_number: Option<String>,
    pub is_active: bool,
    pub anti_passback: bool,
    pub active_at: String,
    pub expired_at: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemberInput {
    pub card_id: String,
    pub name: String,
    pub phone: String,
    pub address: String,
    pub plate_number: String,
    pub is_active: bool,
    pub anti_passback: bool,
    pub active_date: String,
    pub expired_date: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MemberInputError {
    #[error("Nama wajib diisi")]
    EmptyName,
    #[error("ID kartu tidak valid")]
    InvalidCard,
    #[error("Format tanggal harus YYYY-MM-DD")]
    InvalidDate,
    #[error("Tanggal berakhir lebih awal dari tanggal mulai")]
    ExpiryBeforeStart,
    #[error("Kartu sudah terdaftar")]
    CardAlreadyRegistered,
}

impl MemberInput {
    pub fn from_member(member: &Member) -> Self {
        Self {
            card_id: member.card_id.clone(),
            name: member.name.clone(),
            phone: member.phone.clone().unwrap_or_default(),
            address: member.address.clone().unwrap_or_default(),
            plate_number: member.plate_number.clone().unwrap_or_default(),
            is_active: member.is_active,
            anti_passback: member.anti_passback,
            active_date: timestamp::date_part(&member.active_at),
            expired_date: member
                .expired_at
                .as_deref()
                .map(timestamp::date_part)
                .unwrap_or_default(),
        }
    }

    pub fn into_form(self, offset: FixedOffset) -> Result<MemberForm, MemberInputError> {
        let name = optional_text(&self.name).ok_or(MemberInputError::EmptyName)?;
        let card_id = normalize_card_id(&self.card_id).ok_or(MemberInputError::InvalidCard)?;
        let active = parse_date(&self.active_date)?;
        let expired = optional_text(&self.expired_date)
            .map(|text| parse_date(&text))
            .transpose()?;
        if expired.is_some_and(|end| end < active) {
            return Err(MemberInputError::ExpiryBeforeStart);
        }
        Ok(MemberForm {
            card_id,
            name,
            phone: optional_text(&self.phone),
            address: optional_text(&self.address),
            plate_number: optional_text(&self.plate_number).map(|plate| plate.to_uppercase()),
            is_active: self.is_active,
            anti_passback: self.anti_passback,
            active_at: start_of_day(active, offset)?,
            expired_at: expired.map(|end| end_of_day(end, offset)).transpose()?,
        })
    }
}

fn optional_text(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn parse_date(text: &str) -> Result<NaiveDate, MemberInputError> {
    timestamp::parse_date(text).ok_or(MemberInputError::InvalidDate)
}

fn start_of_day(date: NaiveDate, offset: FixedOffset) -> Result<String, MemberInputError> {
    timestamp::start_of_day(date, offset).ok_or(MemberInputError::InvalidDate)
}

fn end_of_day(date: NaiveDate, offset: FixedOffset) -> Result<String, MemberInputError> {
    timestamp::end_of_day(date, offset).ok_or(MemberInputError::InvalidDate)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnrollRejection {
    AlreadyRegistered,
    InvalidCard,
}

impl EnrollRejection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AlreadyRegistered => "ALREADY_REGISTERED",
            Self::InvalidCard => "INVALID_CARD",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DenyReason {
    NotRegistered,
    Inactive,
    Expired,
    AlreadyInside,
    NotInside,
}

impl DenyReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotRegistered => "NOT_REGISTERED",
            Self::Inactive => "INACTIVE",
            Self::Expired => "EXPIRED",
            Self::AlreadyInside => "ALREADY_INSIDE",
            Self::NotInside => "NOT_INSIDE",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PassbackState {
    pub out_gate_active: bool,
    pub has_open_session: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberStatus {
    Active,
    Inactive,
    Pending,
    Expired,
}

impl Member {
    pub fn status(&self, now: DateTime<FixedOffset>) -> MemberStatus {
        if !self.is_active {
            MemberStatus::Inactive
        } else if self.is_expired(now) {
            MemberStatus::Expired
        } else if !self.has_started(now) {
            MemberStatus::Pending
        } else {
            MemberStatus::Active
        }
    }

    fn has_started(&self, now: DateTime<FixedOffset>) -> bool {
        timestamp::parse(&self.active_at).is_some_and(|start| now >= start)
    }

    fn is_expired(&self, now: DateTime<FixedOffset>) -> bool {
        match &self.expired_at {
            None => false,
            Some(text) => timestamp::parse(text).is_none_or(|end| now > end),
        }
    }

    fn enforces_passback(&self, passback: PassbackState) -> bool {
        self.anti_passback && passback.out_gate_active
    }
}

pub fn validate_scan(
    member: Option<&Member>,
    gate_type: GateType,
    passback: PassbackState,
    now: DateTime<FixedOffset>,
) -> Result<(), DenyReason> {
    let member = member.ok_or(DenyReason::NotRegistered)?;
    if !member.is_active || !member.has_started(now) {
        return Err(DenyReason::Inactive);
    }
    if member.is_expired(now) {
        return Err(DenyReason::Expired);
    }
    if member.enforces_passback(passback) {
        check_passback(gate_type, passback.has_open_session)?;
    }
    Ok(())
}

fn check_passback(gate_type: GateType, has_open_session: bool) -> Result<(), DenyReason> {
    match (gate_type, has_open_session) {
        (GateType::In, true) => Err(DenyReason::AlreadyInside),
        (GateType::Out, false) => Err(DenyReason::NotInside),
        _ => Ok(()),
    }
}

pub async fn find_by_card_id(
    executor: impl SqliteExecutor<'_>,
    card_id: &str,
) -> Result<Option<Member>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM members WHERE card_id = ?")
        .bind(card_id)
        .fetch_optional(executor)
        .await
}

pub async fn count_summary(executor: impl SqliteExecutor<'_>) -> Result<(i64, i64), sqlx::Error> {
    sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(is_active), 0) FROM members")
        .fetch_one(executor)
        .await
}

pub async fn find_by_id(
    executor: impl SqliteExecutor<'_>,
    member_id: i64,
) -> Result<Option<Member>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM members WHERE member_id = ?")
        .bind(member_id)
        .fetch_optional(executor)
        .await
}

pub async fn search(
    executor: impl SqliteExecutor<'_>,
    keyword: &str,
) -> Result<Vec<Member>, sqlx::Error> {
    let pattern = format!("%{}%", keyword.trim());
    sqlx::query_as(
        "SELECT * FROM members
         WHERE name LIKE ?1 OR card_id LIKE ?1 OR plate_number LIKE ?1
         ORDER BY name",
    )
    .bind(pattern)
    .fetch_all(executor)
    .await
}

pub async fn insert(
    executor: impl SqliteExecutor<'_>,
    form: &MemberForm,
    now: &str,
) -> Result<i64, sqlx::Error> {
    let result = sqlx::query(
        "INSERT INTO members (card_id, name, phone, address, plate_number, is_active,
                              anti_passback, active_at, expired_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
    )
    .bind(&form.card_id)
    .bind(&form.name)
    .bind(&form.phone)
    .bind(&form.address)
    .bind(&form.plate_number)
    .bind(form.is_active)
    .bind(form.anti_passback)
    .bind(&form.active_at)
    .bind(&form.expired_at)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(result.last_insert_rowid())
}

pub async fn update(
    executor: impl SqliteExecutor<'_>,
    member_id: i64,
    form: &MemberForm,
    now: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE members SET card_id = ?1, name = ?2, phone = ?3, address = ?4,
                plate_number = ?5, is_active = ?6, anti_passback = ?7, active_at = ?8,
                expired_at = ?9, updated_at = ?10
         WHERE member_id = ?11",
    )
    .bind(&form.card_id)
    .bind(&form.name)
    .bind(&form.phone)
    .bind(&form.address)
    .bind(&form.plate_number)
    .bind(form.is_active)
    .bind(form.anti_passback)
    .bind(&form.active_at)
    .bind(&form.expired_at)
    .bind(now)
    .bind(member_id)
    .execute(executor)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::memory_pool;

    const NOW: &str = "2026-12-09T10:00:00+07:00";

    fn now() -> DateTime<FixedOffset> {
        timestamp::parse(NOW).expect("valid time")
    }

    fn member() -> Member {
        Member {
            member_id: 1,
            card_id: "A1B2C3D4".into(),
            name: "Budi".into(),
            phone: None,
            address: None,
            plate_number: Some("B 1234 CD".into()),
            is_active: true,
            anti_passback: true,
            active_at: "2026-01-01T00:00:00+07:00".into(),
            expired_at: Some("2026-12-31T23:59:59+07:00".into()),
            created_at: NOW.into(),
            updated_at: NOW.into(),
        }
    }

    fn passback(out_gate_active: bool, has_open_session: bool) -> PassbackState {
        PassbackState {
            out_gate_active,
            has_open_session,
        }
    }

    fn validate(
        member: &Member,
        gate_type: GateType,
        state: PassbackState,
    ) -> Result<(), DenyReason> {
        validate_scan(Some(member), gate_type, state, now())
    }

    #[test]
    fn grants_valid_member() {
        assert_eq!(
            validate(&member(), GateType::In, passback(true, false)),
            Ok(())
        );
    }

    #[test]
    fn denies_unregistered_card() {
        let result = validate_scan(None, GateType::In, passback(true, false), now());
        assert_eq!(result, Err(DenyReason::NotRegistered));
    }

    #[test]
    fn denies_inactive_member() {
        let member = Member {
            is_active: false,
            ..member()
        };
        assert_eq!(
            validate(&member, GateType::In, passback(true, false)),
            Err(DenyReason::Inactive)
        );
    }

    #[test]
    fn denies_member_not_yet_started() {
        let member = Member {
            active_at: "2027-01-01T00:00:00+07:00".into(),
            ..member()
        };
        assert_eq!(
            validate(&member, GateType::In, passback(true, false)),
            Err(DenyReason::Inactive)
        );
    }

    #[test]
    fn denies_expired_member() {
        let member = Member {
            expired_at: Some("2026-12-08T23:59:59+07:00".into()),
            ..member()
        };
        assert_eq!(
            validate(&member, GateType::In, passback(true, false)),
            Err(DenyReason::Expired)
        );
    }

    #[test]
    fn grants_member_without_expiry() {
        let member = Member {
            expired_at: None,
            ..member()
        };
        assert_eq!(
            validate(&member, GateType::In, passback(true, false)),
            Ok(())
        );
    }

    #[test]
    fn inactive_is_checked_before_expired() {
        let member = Member {
            is_active: false,
            expired_at: Some("2026-01-02T00:00:00+07:00".into()),
            ..member()
        };
        assert_eq!(
            validate(&member, GateType::In, passback(true, false)),
            Err(DenyReason::Inactive)
        );
    }

    #[test]
    fn denies_entry_when_already_inside() {
        assert_eq!(
            validate(&member(), GateType::In, passback(true, true)),
            Err(DenyReason::AlreadyInside)
        );
    }

    #[test]
    fn denies_exit_when_not_inside() {
        assert_eq!(
            validate(&member(), GateType::Out, passback(true, false)),
            Err(DenyReason::NotInside)
        );
    }

    #[test]
    fn grants_exit_when_inside() {
        assert_eq!(
            validate(&member(), GateType::Out, passback(true, true)),
            Ok(())
        );
    }

    #[test]
    fn skips_passback_without_active_out_gate() {
        assert_eq!(
            validate(&member(), GateType::In, passback(false, true)),
            Ok(())
        );
    }

    #[test]
    fn skips_passback_when_member_flag_off() {
        let member = Member {
            anti_passback: false,
            ..member()
        };
        assert_eq!(
            validate(&member, GateType::In, passback(true, true)),
            Ok(())
        );
    }

    fn form(card_id: &str) -> MemberForm {
        MemberForm {
            card_id: card_id.into(),
            name: "Budi".into(),
            phone: None,
            address: None,
            plate_number: Some("B 1234 CD".into()),
            is_active: true,
            anti_passback: true,
            active_at: NOW.into(),
            expired_at: None,
        }
    }

    fn input() -> MemberInput {
        MemberInput {
            card_id: "a1:b2:c3:d4".into(),
            name: " Budi ".into(),
            plate_number: "b 1234 cd".into(),
            is_active: true,
            anti_passback: true,
            active_date: "2026-01-01".into(),
            expired_date: "2026-12-31".into(),
            ..MemberInput::default()
        }
    }

    fn offset() -> FixedOffset {
        FixedOffset::east_opt(7 * 3600).expect("valid offset")
    }

    #[test]
    fn converts_input_to_form() {
        let form = input().into_form(offset()).expect("valid input");
        assert_eq!(form.card_id, "A1B2C3D4");
        assert_eq!(form.name, "Budi");
        assert_eq!(form.phone, None);
        assert_eq!(form.plate_number.as_deref(), Some("B 1234 CD"));
        assert_eq!(form.active_at, "2026-01-01T00:00:00+07:00");
        assert_eq!(
            form.expired_at.as_deref(),
            Some("2026-12-31T23:59:59+07:00")
        );
    }

    #[test]
    fn empty_expiry_means_no_expiry() {
        let input = MemberInput {
            expired_date: " ".into(),
            ..input()
        };
        assert_eq!(
            input.into_form(offset()).expect("valid input").expired_at,
            None
        );
    }

    #[test]
    fn rejects_empty_name() {
        let input = MemberInput {
            name: "  ".into(),
            ..input()
        };
        assert_eq!(
            input.into_form(offset()).err(),
            Some(MemberInputError::EmptyName)
        );
    }

    #[test]
    fn rejects_invalid_card() {
        let input = MemberInput {
            card_id: "XYZ".into(),
            ..input()
        };
        assert_eq!(
            input.into_form(offset()).err(),
            Some(MemberInputError::InvalidCard)
        );
    }

    #[test]
    fn rejects_invalid_date() {
        let input = MemberInput {
            active_date: "01-01-2026".into(),
            ..input()
        };
        assert_eq!(
            input.into_form(offset()).err(),
            Some(MemberInputError::InvalidDate)
        );
    }

    #[test]
    fn rejects_expiry_before_start() {
        let input = MemberInput {
            expired_date: "2025-12-31".into(),
            ..input()
        };
        assert_eq!(
            input.into_form(offset()).err(),
            Some(MemberInputError::ExpiryBeforeStart)
        );
    }

    #[test]
    fn member_round_trips_to_input() {
        let restored = MemberInput::from_member(&member());
        assert_eq!(restored.active_date, "2026-01-01");
        assert_eq!(restored.expired_date, "2026-12-31");
        assert_eq!(restored.plate_number, "B 1234 CD");
    }

    #[tokio::test]
    async fn inserts_and_finds_by_card_id() {
        let pool = memory_pool().await;
        let id = insert(&pool, &form("A1B2C3D4"), NOW)
            .await
            .expect("insert member");
        let found = find_by_card_id(&pool, "A1B2C3D4")
            .await
            .expect("query member")
            .expect("member exists");
        assert_eq!(found.member_id, id);
        assert!(found.is_active);
    }

    #[tokio::test]
    async fn rejects_duplicate_card_id() {
        let pool = memory_pool().await;
        insert(&pool, &form("A1B2C3D4"), NOW)
            .await
            .expect("insert member");
        assert!(insert(&pool, &form("A1B2C3D4"), NOW).await.is_err());
    }

    #[tokio::test]
    async fn search_matches_plate_number() {
        let pool = memory_pool().await;
        insert(&pool, &form("A1B2C3D4"), NOW)
            .await
            .expect("insert member");
        let found = search(&pool, "1234").await.expect("search members");
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn reports_member_status() {
        let now = timestamp::parse("2026-12-10T10:00:00+07:00").expect("valid time");
        let mut subject = member();
        subject.active_at = "2026-01-01T00:00:00+07:00".into();
        subject.expired_at = None;
        assert_eq!(subject.status(now), MemberStatus::Active);
        subject.expired_at = Some("2026-12-01T23:59:59+07:00".into());
        assert_eq!(subject.status(now), MemberStatus::Expired);
        subject.expired_at = None;
        subject.active_at = "2027-01-01T00:00:00+07:00".into();
        assert_eq!(subject.status(now), MemberStatus::Pending);
        subject.is_active = false;
        assert_eq!(subject.status(now), MemberStatus::Inactive);
    }
}
