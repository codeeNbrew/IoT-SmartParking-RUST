use crate::models::access_log::{self, GateActivity, LogEntry, ScanDetail};
use crate::models::gate::Gate;
use crate::models::transaction;
use crate::models::{gate, timestamp};

const RECENT_LOG_LIMIT: i64 = 100;

use super::{AppContext, ControllerError, current_time};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DailyStats {
    pub inside: i64,
    pub entries: i64,
    pub exits: i64,
    pub denied: i64,
}

#[derive(Debug, Clone)]
pub struct Dashboard {
    pub stats: DailyStats,
    pub gates: Vec<(Gate, Option<GateActivity>)>,
    pub last_scan: Option<ScanDetail>,
    pub open_since: Option<String>,
    pub logs: Vec<LogEntry>,
    pub now: String,
}

pub async fn load(ctx: &AppContext) -> Result<Dashboard, ControllerError> {
    let now = current_time(&ctx.pool).await?;
    let (from, until) = timestamp::day_range(now.date_naive(), *now.offset()).unwrap_or_default();
    let stats = DailyStats {
        inside: transaction::count_open(&ctx.pool).await?,
        entries: transaction::count_entries(&ctx.pool, &from, &until).await?,
        exits: transaction::count_exits(&ctx.pool, &from, &until).await?,
        denied: access_log::count_denied(&ctx.pool, &from, &until).await?,
    };
    let mut gates = Vec::new();
    for gate in gate::list_all(&ctx.pool).await? {
        let activity = access_log::latest_for_gate(&ctx.pool, gate.gate_id).await?;
        gates.push((gate, activity));
    }
    let last_scan = access_log::latest_scan(&ctx.pool).await?;
    let open_since = match last_scan.as_ref().and_then(|scan| scan.member_id) {
        Some(member_id) => transaction::find_open_by_member(&ctx.pool, member_id)
            .await?
            .map(|session| session.in_time),
        None => None,
    };
    Ok(Dashboard {
        stats,
        gates,
        last_scan,
        open_since,
        logs: access_log::list_recent(&ctx.pool, RECENT_LOG_LIMIT).await?,
        now: timestamp::format(now),
    })
}
