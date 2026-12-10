use crate::models::setting;
use crate::models::timestamp;
use crate::models::transaction::{self, SessionFilter, TransactionEntry, TransactionQuery};

use super::{AppContext, ControllerError, current_time};

pub const SEARCH_LIMIT: i64 = 500;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TransactionFilter {
    pub keyword: String,
    pub date_from: String,
    pub date_until: String,
    pub status: SessionFilter,
}

#[derive(Debug, Clone)]
pub struct TransactionPage {
    pub entries: Vec<TransactionEntry>,
    pub now: String,
}

pub async fn search(
    ctx: &AppContext,
    filter: &TransactionFilter,
) -> Result<TransactionPage, ControllerError> {
    let offset = setting::timezone_offset(&ctx.pool).await?;
    let bound = |text: &str, pick: fn((String, String)) -> String| {
        timestamp::parse_date(text)
            .and_then(|date| timestamp::day_range(date, offset))
            .map(pick)
    };
    let query = TransactionQuery {
        keyword: filter.keyword.clone(),
        from: bound(&filter.date_from, |(start, _)| start),
        until: bound(&filter.date_until, |(_, end)| end),
        status: filter.status,
        limit: SEARCH_LIMIT,
    };
    let entries = transaction::search(&ctx.pool, &query).await?;
    let now = timestamp::format(current_time(&ctx.pool).await?);
    Ok(TransactionPage { entries, now })
}
