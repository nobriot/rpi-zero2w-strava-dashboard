use common::{LongestBy, SportType};
use serde::{Deserialize, Serialize};

/// Display orientation.
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
  #[default]
  Landscape,
  Portrait,
}

/// A single sport distance goal for the dashboard progress bars.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct GoalConfig {
  pub sport: SportType,
  pub km:    f64,

  /// Whether the "longest" activity for this sport is ranked by distance
  /// (default) or by time. Default: "distance".
  #[serde(default)]
  pub longest_by: LongestBy,
}

/// Display and scheduling configuration.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DisplayConfig {
  /// Ordered sport goals (1-3). Controls which progress bars appear and their
  /// order. First goal is always full-width; with 3 goals, 2nd and 3rd share
  /// a row. With exactly 2 goals, see `goals_side_by_side`.
  #[serde(default = "default_goals")]
  pub goals: Vec<GoalConfig>,

  /// When exactly 2 goals are configured, show them side-by-side on one
  /// row (half-width each) instead of stacked full-width. Default: false.
  #[serde(default)]
  pub goals_side_by_side: bool,

  /// Thickness of the polyline drawn for the last activity, in pixels
  /// (default: 4).
  #[serde(default = "default_polyline_thickness")]
  pub polyline_thickness: u32,

  /// Whether to show the TOTALS summary row (default: true).
  #[serde(default = "default_show_totals")]
  pub show_totals: bool,

  /// Whether to show the LONGEST / FASTEST section (default: true).
  #[serde(default = "default_show_longest_fastest")]
  pub show_longest_fastest: bool,

  /// Restrict the LONGEST rows to these sports (e.g. `["run", "ride"]` to
  /// skip swim). Does not affect goal bars or the FASTEST section.
  /// Default: unset, all sports with activity shown.
  #[serde(default)]
  pub longest_sports: Option<Vec<SportType>>,

  /// Rotate the image 180 degrees. Useful when the display is mounted
  /// upside-down in a stand. Default: true.
  #[serde(default = "default_flip")]
  pub flip: bool,

  /// Show debug info (last sync timestamp) on the dashboard. Default: false.
  #[serde(default)]
  pub debug: bool,

  /// Display orientation. Default: landscape (800x480).
  /// Set to "portrait" for vertical layout (480x800).
  #[serde(default)]
  pub orientation: Orientation,

  /// Use lighter font weights (Regular/SemiBold/Bold instead of
  /// SemiBold/Bold/Black). Better for screen viewing. Default: false.
  #[serde(default)]
  pub light_fonts: bool,

  /// Display the local IPv4 address in place of the OFFLINE marker when
  /// the device is connected to a network. Useful for headless setup /
  /// SSH access. Default: false.
  #[serde(default)]
  pub display_ip_address: bool,

  /// Only consider activities that have a route polyline when picking the
  /// "last activity" to display. Useful for configurations where the map
  /// is the main element on screen. Default: false.
  #[serde(default)]
  pub require_last_activity_polyline: bool,

  /// Draw a dot at the start and end of the last activity's polyline route,
  /// sized proportionally to `polyline_thickness`. Default: true.
  #[serde(default = "default_polyline_endpoint_dots")]
  pub polyline_endpoint_dots: bool,

  /// Draw a medal with the all-time rank (1st, 2nd, 3rd) next to FASTEST
  /// entries that are an all-time top 3 Strava best effort. Default: false.
  #[serde(default)]
  pub show_all_time_rank: bool,
}

fn default_polyline_thickness() -> u32 {
  4
}
fn default_polyline_endpoint_dots() -> bool {
  true
}
fn default_show_totals() -> bool {
  true
}
fn default_show_longest_fastest() -> bool {
  true
}
fn default_flip() -> bool {
  true
}
fn default_goals() -> Vec<GoalConfig> {
  vec![GoalConfig { sport:      SportType::Run,
                    km:         800.0,
                    longest_by: LongestBy::default(), },
       GoalConfig { sport:      SportType::Ride,
                    km:         5000.0,
                    longest_by: LongestBy::default(), },
       GoalConfig { sport:      SportType::Swim,
                    km:         30.0,
                    longest_by: LongestBy::default(), },]
}

impl Default for DisplayConfig {
  fn default() -> Self {
    Self { goals:                          default_goals(),
           goals_side_by_side:             false,
           polyline_thickness:             default_polyline_thickness(),
           show_totals:                    default_show_totals(),
           show_longest_fastest:           default_show_longest_fastest(),
           longest_sports:                 None,
           flip:                           default_flip(),
           debug:                          false,
           orientation:                    Orientation::default(),
           light_fonts:                    false,
           display_ip_address:             false,
           require_last_activity_polyline: false,
           polyline_endpoint_dots:         default_polyline_endpoint_dots(),
           show_all_time_rank:             false, }
  }
}

impl DisplayConfig {
  /// Look up the goal distance for a sport, if configured.
  pub fn goal_for(&self, sport: SportType) -> Option<f64> {
    self.goals.iter().find(|g| g.sport == sport).map(|g| g.km)
  }

  /// Look up how the "longest" activity is ranked for a sport.
  pub fn longest_by_for(&self, sport: SportType) -> LongestBy {
    self.goals.iter().find(|g| g.sport == sport).map(|g| g.longest_by).unwrap_or_default()
  }
}
