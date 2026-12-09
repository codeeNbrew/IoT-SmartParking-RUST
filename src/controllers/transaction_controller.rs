use crate::models::transaction::{self, TransactionEntry};

use super::{AppContext, ControllerError};

const SEARCH_LIMIT: i64 = 500;

pub async fn search(
    ctx: &AppContext,
    keyword: &str,
) -> Result<Vec<TransactionEntry>, ControllerError> {
    Ok(transaction::search(&ctx.pool, keyword, SEARCH_LIMIT).await?)
}
