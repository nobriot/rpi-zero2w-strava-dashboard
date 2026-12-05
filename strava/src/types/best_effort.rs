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
