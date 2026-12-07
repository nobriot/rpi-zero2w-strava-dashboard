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

/// A best effort that was an all-time top 3 when uploaded.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrRecord {
  /// Strava name, e.g. "5K"
  pub name:             String,
  pub elapsed_time:     u32,
  pub pr_rank:          u8,
  pub start_date_local: String,
}

/// A run with personal records whose details are not fetched yet.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingRun {
  pub id:               u64,
  pub start_date_local: String,
}

/// All-time Strava records, built by scanning the whole activity history
/// once, then incrementally.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PrRecords {
  /// Start time (unix) of the last scanned activity
  pub scanned_until:   i64,
  /// True once the scan reached the most recent activities
  pub history_scanned: bool,
  pub pending:         Vec<PendingRun>,
  pub records:         Vec<PrRecord>,
}

impl PrRecords {
  /// The records, once complete enough to rank against.
  pub fn complete(&self) -> Option<&[PrRecord]> {
    (self.history_scanned && self.pending.is_empty()).then_some(self.records.as_slice())
  }
}
