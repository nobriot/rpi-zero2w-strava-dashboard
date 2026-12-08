use serde::{Deserialize, Serialize};

/// A Strava best effort (fastest 5k, 10k, ... within an activity).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BestEffort {
  /// Strava name, e.g. "5K", "10K", "Half-Marathon"
  pub name:         String,
  #[serde(default)]
  pub elapsed_time: u32,
  #[serde(default)]
  pub moving_time:  u32,
  #[serde(default)]
  pub distance:     f64,
  /// All-time rank (1-3) at upload time, None when outside the top 3
  #[serde(default)]
  pub pr_rank:      Option<u8>,
}

/// Subset of a DetailedActivity (GET /activities/{id}) holding best efforts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityEfforts {
  pub id:           u64,
  #[serde(default)]
  pub best_efforts: Vec<BestEffort>,
}

/// Strava best effort names kept in the effort history (FASTEST distances).
pub const RACE_EFFORT_NAMES: [&str; 3] = ["5K", "10K", "Half-Marathon"];

/// A race-distance best effort from the athlete's whole history.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEffort {
  /// Strava name, one of `RACE_EFFORT_NAMES`
  pub name:             String,
  pub elapsed_time:     u32,
  pub start_date_local: String,
}

/// A run whose best efforts are not in the history yet.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingRun {
  pub id:               u64,
  pub start_date_local: String,
}

/// Race-distance best efforts of every run in the athlete's history, built
/// once by scanning the whole activity list, then incrementally.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EffortHistory {
  /// Start time (unix) of the last scanned activity
  pub scanned_until:   i64,
  /// True once the scan reached the most recent activities
  pub history_scanned: bool,
  pub pending:         Vec<PendingRun>,
  pub efforts:         Vec<HistoryEffort>,
}

impl EffortHistory {
  /// The efforts, once the whole history is fetched.
  pub fn complete(&self) -> Option<&[HistoryEffort]> {
    (self.history_scanned && self.pending.is_empty()).then_some(self.efforts.as_slice())
  }
}
