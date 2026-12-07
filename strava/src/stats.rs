use crate::types::{ActivityTotal, AthleteStats, BestEffort, PrRecord, SummaryActivity};
use common::{ActivityHighlight, DashboardStats, LongestBy, RunRaceBest, SportSummary, SportType};
use std::collections::HashMap;

/// Build an `AthleteStats` whose `ytd_*_totals` are summed from `activities`.
/// Used for historical-year (`--year`) requests, since Strava's
/// `/athletes/{id}/stats` endpoint only reports YTD for the current year.
pub fn synthesize_stats_from_activities(activities: &[SummaryActivity]) -> AthleteStats {
  AthleteStats { ytd_run_totals: totals_for_sport(activities, SportType::Run),
                 ytd_ride_totals: totals_for_sport(activities, SportType::Ride),
                 ytd_swim_totals: totals_for_sport(activities, SportType::Swim),
                 ..AthleteStats::default() }
}

fn totals_for_sport(activities: &[SummaryActivity], sport: SportType) -> Option<ActivityTotal> {
  let mut total = ActivityTotal { count:             0,
                                  distance:          0.0,
                                  moving_time:       0.0,
                                  elapsed_time:      0.0,
                                  elevation_gain:    0.0,
                                  achievement_count: None, };
  for a in activities.iter().filter(|a| a.sport() == Some(sport)) {
    total.count += 1;
    total.distance += a.distance;
    total.moving_time += a.moving_time as f64;
    total.elapsed_time += a.elapsed_time as f64;
    total.elevation_gain += a.total_elevation_gain;
  }
  if total.count == 0 { None } else { Some(total) }
}

/// Compute dashboard stats from aggregate athlete stats and the list of
/// individual activities fetched for the current year.
///
/// `longest_by_for` determines whether the "longest" activity per sport is
/// ranked by distance or time.
///
/// `require_last_activity_polyline` restricts the "last activity" pick to
/// activities that have a route polyline, for configurations where the map
/// is the main element on screen.
#[allow(clippy::too_many_arguments)]
pub fn compute(stats: &AthleteStats,
               activities: &[SummaryActivity],
               race: &RaceEfforts,
               athlete_first_name: &str,
               show_all_sports: bool,
               year: i32,
               require_last_activity_polyline: bool,
               longest_by_for: impl Fn(SportType) -> LongestBy)
               -> DashboardStats {
  let all_sport_types = [SportType::Run, SportType::Ride, SportType::Swim];

  let sports: Vec<SportSummary> =
    all_sport_types.iter()
                   .filter_map(|&sport| {
                     let ytd = stats.ytd_totals(sport);
                     let count = ytd.map(|t| t.count).unwrap_or(0);
                     if count == 0 && !show_all_sports {
                       return None;
                     }

                     let sport_activities: Vec<&SummaryActivity> =
                       activities.iter()
                                 .filter(|a| a.sport() == Some(sport) && a.can_be_displayed())
                                 .collect();

                     let fastest = sport_activities.iter()
                                                   .filter(|a| a.distance > 0.0)
                                                   .max_by(|a, b| {
                                                     a.average_speed
                                                      .partial_cmp(&b.average_speed)
                                                      .unwrap_or(std::cmp::Ordering::Equal)
                                                   })
                                                   .map(|a| to_highlight(a, sport));

                     let longest =
                       sport_activities.iter()
                                       .max_by(|a, b| match longest_by_for(sport) {
                                         LongestBy::Distance => {
                                           a.distance
                                            .partial_cmp(&b.distance)
                                            .unwrap_or(std::cmp::Ordering::Equal)
                                         },
                                         LongestBy::Time => a.moving_time.cmp(&b.moving_time),
                                       })
                                       .map(|a| to_highlight(a, sport));

                     let (distance_km, moving_time) = match ytd {
                       Some(t) => (t.distance_km(), t.moving_time as u32),
                       None => (0.0, 0),
                     };

                     Some(SportSummary { sport,
                                         ytd_distance_km: distance_km,
                                         ytd_count: count,
                                         ytd_time_secs: moving_time,
                                         fastest,
                                         longest })
                   })
                   .collect();

  // Last activity = most recent non-commute, public activity by date
  // (optionally restricted to activities that have a route polyline).
  let last_eligible =
    activities.iter()
              .filter(|a| {
                a.can_be_displayed() && (!require_last_activity_polyline || a.has_polyline())
              })
              .max_by(|a, b| a.start_date_local.as_deref().cmp(&b.start_date_local.as_deref()));
  let last_activity = last_eligible.map(|a| {
                                     let sport = a.sport().unwrap_or(SportType::Workout);
                                     to_highlight(a, sport)
                                   });

  let activity_count = activities.len();
  let total_moving_time_secs: u32 = activities.iter().map(|a| a.moving_time).sum();
  let total_kudos: u32 = activities.iter().map(|a| a.kudos_count).sum();
  let total_elevation_gain_m: f64 = activities.iter().map(|a| a.total_elevation_gain).sum();
  let last_activity_polyline = last_eligible.map(|a| a.polyline_points()).unwrap_or_default();

  let total_distance_km: f64 = sports.iter().map(|s| s.ytd_distance_km).sum();
  let run_race_bests = compute_race_bests(activities, race);

  DashboardStats { sports,
                   last_activity,
                   athlete_first_name: athlete_first_name.to_string(),
                   activity_count,
                   total_moving_time_secs,
                   total_kudos,
                   last_activity_polyline,
                   run_race_bests,
                   total_distance_km,
                   total_elevation_gain_m,
                   show_all_sports,
                   year }
}

fn format_date(raw: &Option<String>) -> String {
  let s = raw.as_deref().unwrap_or("");
  match (s.get(8..10), s.get(5..7)) {
    (Some(dd), Some(mm)) => format!("{dd}/{mm}"),
    _ => String::new(),
  }
}

fn to_highlight(a: &SummaryActivity, sport: SportType) -> ActivityHighlight {
  let pace_or_speed = match sport {
    SportType::Run => a.format_pace_per_km(),
    SportType::Ride => format!("{:.1} km/h", a.avg_speed_kmh()),
    SportType::Swim => a.format_pace_per_100m(),
    SportType::WeightTraining | SportType::Yoga | SportType::Pilates | SportType::Workout => {
      String::new()
    },
  };
  ActivityHighlight { sport,
                      name: a.name.clone().unwrap_or_else(|| "Unnamed".to_string()),
                      distance_km: a.distance_km(),
                      moving_time_secs: a.moving_time,
                      pace_or_speed,
                      date: format_date(&a.start_date_local),
                      kudos: a.kudos_count,
                      elevation_gain_m: a.total_elevation_gain,
                      is_mtb: a.is_mtb() }
}

/// Race distance buckets for finding best running efforts.
const RACE_BUCKETS: &[RaceBucket] = &[RaceBucket { label:       "5K",
                                                   target_km:   5.0,
                                                   min_km:      4.95,
                                                   strava_name: "5K", },
                                      RaceBucket { label:       "10K",
                                                   target_km:   10.0,
                                                   min_km:      9.9,
                                                   strava_name: "10K", },
                                      RaceBucket { label:       "HM",
                                                   target_km:   21.1,
                                                   min_km:      21.0,
                                                   strava_name: "Half-Marathon", }];

struct RaceBucket {
  label:       &'static str,
  target_km:   f64,
  /// Shortest run that still counts, its time is extrapolated to target_km
  min_km:      f64,
  strava_name: &'static str,
}

/// Strava best-effort data for the FASTEST section.
#[derive(Default)]
pub struct RaceEfforts {
  /// Best efforts of the year's runs, by activity id
  pub efforts: HashMap<u64, Vec<BestEffort>>,
  /// All-time Strava records, None until the history scan is complete
  pub records: Option<Vec<PrRecord>>,
}

/// Time of one run for a race bucket.
enum RaceTime {
  /// Strava best effort, with its all-time rank at upload time
  Strava { secs: f64, pr_rank: Option<u8> },
  /// Extrapolated from the run's average pace
  Estimate { secs: f64 },
}

impl RaceTime {
  fn secs(&self) -> f64 {
    match self {
      RaceTime::Strava { secs, .. } | RaceTime::Estimate { secs } => *secs,
    }
  }
}

/// Strava's best effort when the run has one for this distance, otherwise an
/// estimate from average pace for runs of at least `min_km`.
fn race_time(a: &SummaryActivity,
             efforts: &HashMap<u64, Vec<BestEffort>>,
             bucket: &RaceBucket)
             -> Option<RaceTime> {
  if !a.is_run() || a.distance <= 0.0 || a.moving_time == 0 {
    return None;
  }
  let effort =
    efforts.get(&a.id)
           .and_then(|v| v.iter().find(|e| e.name.eq_ignore_ascii_case(bucket.strava_name)));
  match effort {
    Some(e) => Some(RaceTime::Strava { secs:    e.elapsed_time as f64,
                                       pr_rank: e.pr_rank, }),
    None if a.distance_km() >= bucket.min_km => {
      Some(RaceTime::Estimate { secs: a.moving_time as f64 * bucket.target_km / a.distance_km(), })
    },
    None => None,
  }
}

/// All-time rank (1-3) an estimated time had on the day of `run`, among
/// Strava's records. Any effort in the top 3 on that day was also a top 3 when
/// uploaded, so it is in `records`: the rank is 1 + the number of faster
/// records set before that day. No rank until the records are complete, or
/// while the run's details are not fetched (Strava may still report a real
/// effort for it).
fn estimated_rank(run: &SummaryActivity,
                  secs: f64,
                  bucket: &RaceBucket,
                  race: &RaceEfforts)
                  -> Option<u8> {
  let records = race.records.as_ref()?;
  let date = run.start_date_local.as_deref()?;
  if !race.efforts.contains_key(&run.id) {
    return None;
  }
  let faster = records.iter()
                      .filter(|r| {
                        r.name.eq_ignore_ascii_case(bucket.strava_name)
                        && r.start_date_local.as_str() < date
                        && (r.elapsed_time as f64) < secs
                      })
                      .count();
  (faster < 3).then_some(faster as u8 + 1)
}

/// Fastest run of `activities` per race bucket, with its all-time rank: from
/// Strava for real best efforts, from Strava's records for estimated ones.
fn compute_race_bests(activities: &[SummaryActivity], race: &RaceEfforts) -> Vec<RunRaceBest> {
  RACE_BUCKETS.iter()
              .map(|bucket| {
                let best =
                  activities.iter()
                            .filter_map(|a| race_time(a, &race.efforts, bucket).map(|t| (a, t)))
                            .min_by(|(_, a), (_, b)| a.secs().total_cmp(&b.secs()));

                let Some((run, time)) = best else {
                  return RunRaceBest { label:            bucket.label,
                                       target_km:        bucket.target_km,
                                       distance_km:      None,
                                       moving_time_secs: None,
                                       pace:             None,
                                       name:             None,
                                       date:             None,
                                       pr_rank:          None, };
                };
                let pr_rank = match time {
                  RaceTime::Strava { pr_rank, .. } => pr_rank,
                  RaceTime::Estimate { secs } => estimated_rank(run, secs, bucket, race),
                };
                let time_secs = time.secs();
                let total_pace_secs = (time_secs / bucket.target_km).round() as u32;
                let pace = format!("{}:{:02} /km", total_pace_secs / 60, total_pace_secs % 60);

                RunRaceBest { label: bucket.label,
                              target_km: bucket.target_km,
                              distance_km: Some(run.distance_km()),
                              moving_time_secs: Some(time_secs.round() as u32),
                              pace: Some(pace),
                              name: Some(run.name
                                            .clone()
                                            .unwrap_or_else(|| "Unnamed".to_string())),
                              date: Some(format_date(&run.start_date_local)),
                              pr_rank }
              })
              .collect()
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::types::SummaryActivity;

  fn make_run(distance_m: f64, moving_time: u32, name: &str, date: &str) -> SummaryActivity {
    SummaryActivity { id: 0,
                      name: Some(name.to_string()),
                      activity_type: Some("Run".to_string()),
                      sport_type: Some("Run".to_string()),
                      distance: distance_m,
                      moving_time,
                      elapsed_time: moving_time,
                      total_elevation_gain: 0.0,
                      average_speed: if moving_time > 0 {
                        distance_m / moving_time as f64
                      } else {
                        0.0
                      },
                      max_speed: 0.0,
                      start_date: Some(format!("{date}T08:00:00Z")),
                      start_date_local: Some(format!("{date}T08:00:00Z")),
                      map: None,
                      commute: false,
                      private: false,
                      kudos_count: 0,
                      pr_count: 0 }
  }

  #[test]
  fn test_longer_faster_run_beats_in_bucket_run() {
    let in_bucket = make_run(10_500.0, 3000, "Short run", "2026-03-08");
    let longer = make_run(13_000.0, 3300, "Interval session", "2026-03-10");

    let results = compute_race_bests(&[in_bucket, longer], &RaceEfforts::default());
    let ten_k = results.iter().find(|r| r.label == "10K").unwrap();

    assert_eq!(ten_k.name.as_deref(), Some("Interval session"));
  }

  #[test]
  fn test_exact_target_distance() {
    let exact = make_run(10_000.0, 3000, "Exact 10K", "2026-03-01");
    let results = compute_race_bests(&[exact], &RaceEfforts::default());
    let ten_k = results.iter().find(|r| r.label == "10K").unwrap();

    assert_eq!(ten_k.name.as_deref(), Some("Exact 10K"));
    assert_eq!(ten_k.moving_time_secs, Some(3000));
  }

  #[test]
  fn test_run_below_target_excluded() {
    let short = make_run(9_000.0, 2400, "Short run", "2026-03-01");
    let results = compute_race_bests(&[short], &RaceEfforts::default());
    let ten_k = results.iter().find(|r| r.label == "10K").unwrap();

    assert!(ten_k.name.is_none(), "9km run should not qualify as 10K best");
  }

  #[test]
  fn test_non_run_excluded() {
    let ride = SummaryActivity { activity_type: Some("Ride".to_string()),
                                 sport_type: Some("Ride".to_string()),
                                 ..make_run(15_000.0, 2000, "Fast ride", "2026-03-01") };
    let results = compute_race_bests(&[ride], &RaceEfforts::default());
    let ten_k = results.iter().find(|r| r.label == "10K").unwrap();

    assert!(ten_k.name.is_none());
  }

  #[test]
  fn test_estimated_time_display() {
    let run = make_run(12_000.0, 3600, "Long run", "2026-03-01");
    let results = compute_race_bests(&[run], &RaceEfforts::default());
    let ten_k = results.iter().find(|r| r.label == "10K").unwrap();

    assert_eq!(ten_k.moving_time_secs, Some(3000));
    assert_eq!(ten_k.pace.as_deref(), Some("5:00 /km"));
  }

  fn effort(name: &str, elapsed_time: u32, pr_rank: Option<u8>) -> BestEffort {
    BestEffort { name: name.to_string(),
                 elapsed_time,
                 moving_time: elapsed_time,
                 distance: 0.0,
                 pr_rank }
  }

  #[test]
  fn test_best_effort_replaces_estimate() {
    let run = SummaryActivity { id: 1,
                                ..make_run(10_000.0, 3000, "Tempo", "2026-03-01") };
    let efforts =
      HashMap::from([(1, vec![effort("5K", 1400, Some(2)), effort("10K", 2950, None)])]);
    let results = compute_race_bests(&[run], &RaceEfforts { efforts, records: None });

    let five_k = results.iter().find(|r| r.label == "5K").unwrap();
    assert_eq!(five_k.moving_time_secs, Some(1400));
    assert_eq!(five_k.pr_rank, Some(2));
    let ten_k = results.iter().find(|r| r.label == "10K").unwrap();
    assert_eq!(ten_k.moving_time_secs, Some(2950));
    assert_eq!(ten_k.pr_rank, None);
  }

  #[test]
  fn test_five_k_inside_longer_run_wins() {
    let five = SummaryActivity { id: 1,
                                 ..make_run(5_000.0, 1500, "Parkrun", "2026-03-01") };
    let ten = SummaryActivity { id: 2,
                                ..make_run(10_000.0, 3100, "Race", "2026-03-08") };
    let efforts = HashMap::from([(1, vec![effort("5K", 1500, None)]),
                                 (2,
                                  vec![effort("5K", 1450, Some(1)), effort("10K", 3100, None)])]);
    let results = compute_race_bests(&[five, ten], &RaceEfforts { efforts, records: None });
    let five_k = results.iter().find(|r| r.label == "5K").unwrap();

    assert_eq!(five_k.name.as_deref(), Some("Race"));
    assert_eq!(five_k.moving_time_secs, Some(1450));
    assert_eq!(five_k.pr_rank, Some(1));
  }

  #[test]
  fn test_estimate_used_without_best_efforts() {
    let fetched = SummaryActivity { id: 1,
                                    ..make_run(5_000.0, 1600, "Fetched", "2026-03-01") };
    let treadmill = SummaryActivity { id: 2,
                                      ..make_run(5_000.0, 1500, "Treadmill", "2026-03-02") };
    let efforts = HashMap::from([(1, vec![effort("5K", 1600, Some(3))]), (2, vec![])]);
    let results =
      compute_race_bests(&[fetched, treadmill], &RaceEfforts { efforts, records: None });
    let five_k = results.iter().find(|r| r.label == "5K").unwrap();

    assert_eq!(five_k.name.as_deref(), Some("Treadmill"));
  }

  fn with_id(id: u64, distance_m: f64, moving_time: u32, date: &str) -> SummaryActivity {
    SummaryActivity { id,
                      ..make_run(distance_m, moving_time, &format!("Run {id}"), date) }
  }

  fn record(elapsed_time: u32, pr_rank: u8, date: &str) -> PrRecord {
    PrRecord { name: "5K".to_string(),
               elapsed_time,
               pr_rank,
               start_date_local: format!("{date}T08:00:00Z") }
  }

  /// A 4.98 km race in 17:57 (18:01 for 5K): Strava reports no 5K for it
  fn near_five_k() -> (SummaryActivity, HashMap<u64, Vec<BestEffort>>) {
    (with_id(1, 4_980.0, 1077, "2026-03-01"), HashMap::from([(1, vec![effort("1K", 213, None)])]))
  }

  #[test]
  fn test_near_distance_race_beats_slower_strava_effort() {
    let (near, mut efforts) = near_five_k();
    let longer = with_id(2, 6_087.0, 1379, "2026-11-22");
    efforts.insert(2, vec![effort("5K", 1134, None)]);
    let results = compute_race_bests(&[near, longer], &RaceEfforts { efforts, records: None });
    let five_k = results.iter().find(|r| r.label == "5K").unwrap();

    assert_eq!(five_k.name.as_deref(), Some("Run 1"));
    assert_eq!(five_k.moving_time_secs, Some(1081));
    assert_eq!(five_k.pr_rank, None);
  }

  #[test]
  fn test_estimated_rank_against_records() {
    let (near, efforts) = near_five_k();
    let records = vec![record(1070, 1, "2023-05-01"),
                       record(1075, 1, "2024-02-25"),
                       record(1090, 2, "2024-06-01"),
                       // Set after the race: doesn't count
                       record(1000, 1, "2026-06-01")];
    let results = compute_race_bests(&[near], &RaceEfforts { efforts,
                                                             records: Some(records) });

    assert_eq!(results[0].pr_rank, Some(3));
  }

  #[test]
  fn test_estimated_rank_none_behind_three_records() {
    let (near, efforts) = near_five_k();
    let records = vec![record(1000, 1, "2019-05-01"),
                       record(1010, 1, "2019-06-01"),
                       record(1020, 3, "2020-06-01")];
    let results = compute_race_bests(&[near], &RaceEfforts { efforts,
                                                             records: Some(records) });

    assert_eq!(results[0].pr_rank, None);
  }

  #[test]
  fn test_unfetched_estimate_gets_no_rank() {
    let (near, _) = near_five_k();
    let results = compute_race_bests(&[near], &RaceEfforts { efforts: HashMap::new(),
                                                             records: Some(vec![]), });

    assert_eq!(results[0].moving_time_secs, Some(1081));
    assert_eq!(results[0].pr_rank, None);
  }

  fn make_ride(distance_m: f64, moving_time: u32, name: &str, date: &str) -> SummaryActivity {
    SummaryActivity { activity_type: Some("Ride".to_string()),
                      sport_type: Some("Ride".to_string()),
                      ..make_run(distance_m, moving_time, name, date) }
  }

  fn compute_with(activities: &[SummaryActivity]) -> DashboardStats {
    let stats = crate::types::AthleteStats::default();
    compute(&stats, activities, &RaceEfforts::default(), "Test", false, 2026, false, |_| {
      LongestBy::default()
    })
  }

  #[test]
  fn test_synthesize_stats_from_activities() {
    let run_a = make_run(5_000.0, 1500, "Run A", "2025-01-10");
    let run_b = make_run(10_000.0, 3000, "Run B", "2025-06-15");
    let ride = make_ride(40_000.0, 7200, "Ride", "2025-03-05");
    let activities = vec![run_a, run_b, ride];

    let stats = synthesize_stats_from_activities(&activities);

    let runs = stats.ytd_totals(SportType::Run).unwrap();
    assert_eq!(runs.count, 2);
    assert_eq!(runs.distance, 15_000.0);
    assert_eq!(runs.moving_time, 4500.0);

    let rides = stats.ytd_totals(SportType::Ride).unwrap();
    assert_eq!(rides.count, 1);
    assert_eq!(rides.distance, 40_000.0);

    assert!(stats.ytd_totals(SportType::Swim).is_none());
  }

  #[test]
  fn test_last_activity_picks_most_recent() {
    let old = make_run(5_000.0, 1500, "January run", "2026-01-01");
    let recent = make_run(10_000.0, 3000, "March run", "2026-03-25");
    let mid = make_run(7_000.0, 2000, "February run", "2026-02-15");

    let stats = compute_with(&[old, mid, recent]);
    assert_eq!(stats.last_activity.as_ref().unwrap().name, "March run");
  }

  #[test]
  fn test_last_activity_picks_most_recent_newest_first() {
    let old = make_run(5_000.0, 1500, "January run", "2026-01-01");
    let recent = make_run(10_000.0, 3000, "March run", "2026-03-25");

    let stats = compute_with(&[recent, old]);
    assert_eq!(stats.last_activity.as_ref().unwrap().name, "March run");
  }

  #[test]
  fn test_last_activity_skips_commute() {
    let commute = SummaryActivity { commute: true,
                                    ..make_ride(5_000.0, 900, "Bike commute", "2026-03-25") };
    let regular = make_run(10_000.0, 3000, "Morning run", "2026-03-20");

    let stats = compute_with(&[regular, commute]);
    assert_eq!(stats.last_activity.as_ref().unwrap().name, "Morning run");
  }

  #[test]
  fn test_last_activity_skips_private() {
    let private = SummaryActivity { private: true,
                                    ..make_run(8_000.0, 2400, "Secret run", "2026-03-25") };
    let public = make_run(5_000.0, 1500, "Public run", "2026-03-20");

    let stats = compute_with(&[public, private]);
    assert_eq!(stats.last_activity.as_ref().unwrap().name, "Public run");
  }

  #[test]
  fn test_last_activity_none_when_all_filtered() {
    let commute = SummaryActivity { commute: true,
                                    ..make_ride(5_000.0, 900, "Commute", "2026-03-25") };
    let private = SummaryActivity { private: true,
                                    ..make_run(8_000.0, 2400, "Private", "2026-03-20") };

    let stats = compute_with(&[commute, private]);
    assert!(stats.last_activity.is_none());
  }

  #[test]
  fn test_last_activity_weight_training_sport() {
    let weight = SummaryActivity { activity_type: Some("WeightTraining".to_string()),
                                   sport_type: Some("WeightTraining".to_string()),
                                   distance: 0.0,
                                   ..make_run(0.0, 2700, "Morning Weight Training", "2026-03-25") };
    let earlier_run = make_run(10_000.0, 3000, "Long run", "2026-03-20");

    let stats = compute_with(&[earlier_run, weight]);
    let last = stats.last_activity.as_ref().unwrap();
    assert_eq!(last.name, "Morning Weight Training");
    assert_eq!(last.sport, SportType::WeightTraining);
    assert!(last.pace_or_speed.is_empty());
    assert!(!last.is_mtb);
  }
}
