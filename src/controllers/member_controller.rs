use crate::models::member::{self, Member, MemberInput, MemberInputError};
use crate::models::timestamp;

use super::{AppContext, ControllerError, current_time};

pub async fn search(ctx: &AppContext, keyword: &str) -> Result<Vec<Member>, ControllerError> {
    Ok(member::search(&ctx.pool, keyword).await?)
}

pub async fn find(ctx: &AppContext, member_id: i64) -> Result<Option<Member>, ControllerError> {
    Ok(member::find_by_id(&ctx.pool, member_id).await?)
}

pub async fn save(
    ctx: &AppContext,
    member_id: Option<i64>,
    input: MemberInput,
) -> Result<i64, ControllerError> {
    let now = current_time(&ctx.pool).await?;
    let form = input.into_form(*now.offset())?;
    let owner = member::find_by_card_id(&ctx.pool, &form.card_id).await?;
    if owner.is_some_and(|owner| Some(owner.member_id) != member_id) {
        return Err(MemberInputError::CardAlreadyRegistered.into());
    }
    let stamp = timestamp::format(now);
    match member_id {
        Some(id) => {
            member::update(&ctx.pool, id, &form, &stamp).await?;
            Ok(id)
        }
        None => Ok(member::insert(&ctx.pool, &form, &stamp).await?),
    }
}

pub async fn summary(ctx: &AppContext) -> Result<(i64, i64), ControllerError> {
    Ok(member::count_summary(&ctx.pool).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::test_support::test_app;

    fn input(card_id: &str, name: &str) -> MemberInput {
        MemberInput {
            card_id: card_id.into(),
            name: name.into(),
            is_active: true,
            active_date: "2020-01-01".into(),
            ..MemberInput::default()
        }
    }

    #[tokio::test]
    async fn rejects_card_owned_by_another_member() {
        let app = test_app().await;
        app.add_member("A1B2C3D4").await;
        let result = save(&app.ctx, None, input("A1B2C3D4", "Ani")).await;
        assert!(matches!(
            result,
            Err(ControllerError::MemberInput(
                MemberInputError::CardAlreadyRegistered
            ))
        ));
    }

    #[tokio::test]
    async fn updates_member_keeping_own_card() {
        let app = test_app().await;
        let id = app.add_member("A1B2C3D4").await;
        save(&app.ctx, Some(id), input("A1B2C3D4", "Budi Santoso"))
            .await
            .expect("update member");
        let member = find(&app.ctx, id)
            .await
            .expect("query")
            .expect("member exists");
        assert_eq!(member.name, "Budi Santoso");
    }
}
