use crate::cache::Cache;
use crate::config::StravaConfig;
use crate::errors::StravaError;
use crate::types::{
  ActivityEfforts, AthleteStats, BestEffort, DetailedAthlete, EffortHistory, HistoryEffort,
  PendingRun, RACE_EFFORT_NAMES, SummaryActivity, TokenResponse,
};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use reqwest::blocking::Client as ReqwestClient;
use std::collections::HashMap;

pub struct Client {
  client:          ReqwestClient,
  config:          StravaConfig,
  cache:           Cache,
  access_token:    Option<String>,
  token_refreshed: bool,
}

impl Client {
  /// Query activities at most every hour
  const ACTIVITIES_CACHE_TIME: u64 = 3600;
  /// Past-year activities never change; cache them for a week
  const ACTIVITIES_PAST_YEAR_CACHE_TIME: u64 = 3600 * 24 * 7;
  /// Keep athele cache for 1 week before quering again
  const ATHELE_CACHE_TIME: u64 = 3600 * 24 * 7;
  /// Activity list pages scanned per cycle when building the effort history
  const HISTORY_SCAN_PAGES_PER_CYCLE: u32 = 5;
  /// Max activity detail requests per cycle (Strava read limit: 100 / 15 min)
  const MAX_DETAIL_FETCHES_PER_CYCLE: usize = 20;
  /// Max activity list pages per call
  const MAX_PAGES: u32 = 10;
  /// Activities per list page (Strava max)
  const PER_PAGE: usize = 200;
  /// Refresh generic stats at most twice per day (12h)
  const STATS_CACHE_TIME: u64 = 3600 * 12;
  const STRAVA_API_BASE_URL: &str = "https://www.strava.com/api/v3/";
  const STRAVA_TOKEN_URL: &str = "https://www.strava.com/oauth/token";

  pub fn new(config: StravaConfig) -> Self {
    log::info!("Creating Strava Client");

    Self { client: ReqwestClient::new(),
           config,
           cache: Cache::new(),
           access_token: None,
           token_refreshed: false }
  }

  pub fn get_token(&mut self) -> Result<(), StravaError> {
    log::debug!("Getting token...");

    let response = self.client
                       .post(Self::STRAVA_TOKEN_URL)
                       .form(&[("client_id", self.config.client_id()),
                               ("client_secret", self.config.client_secret()),
                               ("grant_type", "refresh_token"),
                               ("refresh_token", self.config.refresh_token()),
                               ("scope", "read,activity:read_all")])
                       .send()
                       .map_err(Self::classify_reqwest_error)?;

    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
      log::warn!("Could not get token {response:?}");
      return Err(StravaError::Unauthorized);
    }

    if !response.status().is_success() {
      log::warn!("Getting token was refused: {response:?}");
      return Err(StravaError::StravaApiResponseError(format!("Token refresh failed with status: {}",
                                                             response.status())));
    }

    let body = response.text().map_err(|e| StravaError::StravaApiResponseError(e.to_string()))?;

    let token_response: TokenResponse = serde_json::from_str(&body).map_err(|_| {
                                          StravaError::StravaApiResponseDeserializationError(body)
                                        })?;

    self.access_token = Some(token_response.access_token);

    // Update refresh token in memory if it changed — caller persists
    if token_response.refresh_token != self.config.refresh_token() {
      log::info!("Refresh token changed, updating in-memory config");
      self.config.set_refresh_token(token_response.refresh_token);
      self.token_refreshed = true;
    }

    log::info!("Access token obtained");
    Ok(())
  }

  /// Sends a GET request to the Strava API.
  /// On 401, automatically retries once after refreshing the access token.
  fn strava_api_get(&mut self,
                    api_endpoint: &str)
                    -> Result<reqwest::blocking::Response, StravaError> {
    if self.access_token.is_none() {
      self.get_token()?;
    }

    let response = self.do_api_get(api_endpoint)?;

    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
      log::info!("Got 401, attempting automatic token refresh");
      self.access_token = None;
      self.get_token()?;
      let retry = self.do_api_get(api_endpoint)?;

      if retry.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(StravaError::Unauthorized);
      }

      return Self::check_response(retry, api_endpoint);
    }

    Self::check_response(response, api_endpoint)
  }

  /// Low-level GET request (no retry logic).
  fn do_api_get(&self, api_endpoint: &str) -> Result<reqwest::blocking::Response, StravaError> {
    self.client
        .get(format!("{}{}", Self::STRAVA_API_BASE_URL, api_endpoint))
        .header("Authorization", format!("Bearer {}", self.access_token.as_ref().unwrap()))
        .header("Accept", "application/json")
        .send()
        .map_err(Self::classify_reqwest_error)
  }

  /// Check a non-401 response for success.
  fn check_response(response: reqwest::blocking::Response,
                    api_endpoint: &str)
                    -> Result<reqwest::blocking::Response, StravaError> {
    if response.status() == reqwest::StatusCode::NOT_FOUND {
      return Err(StravaError::NotFound(api_endpoint.to_string()));
    }
    if !response.status().is_success() {
      let status = response.status();
      let text = response.text().unwrap_or(String::from(""));
      return Err(StravaError::StravaApiResponseError(format!("API request to '{}' failed with status: {} - body: {}",
                                                             api_endpoint, status, text)));
    }
    Ok(response)
  }

  /// GET /athlete — returns the authenticated athlete.
  /// Always fetches from the API so the correct athlete is returned for the
  /// current config (avoids cross-contamination when multiple accounts share
  /// the cache directory). Scopes the cache to a per-athlete subdirectory.
  pub fn get_athlete(&mut self) -> Result<DetailedAthlete, StravaError> {
    let response = self.strava_api_get("athlete")?;
    let body = response.text().map_err(|_| StravaError::StravaApiResponseMissingBody)?;
    log::debug!("JSON:\n{body}");

    let athlete: DetailedAthlete = serde_json::from_str(&body).map_err(|_| {
                                     StravaError::StravaApiResponseDeserializationError(body)
                                   })?;

    // Switch to per-athlete dir, then save athlete there
    self.cache = self.cache.for_athlete(athlete.id);
    self.cache.save("athlete", &athlete, Some(Self::ATHELE_CACHE_TIME));
    Ok(athlete)
  }

  /// The current cache directory (per-athlete after `get_athlete`).
  pub fn cache_dir(&self) -> &std::path::Path {
    self.cache.dir()
  }

  /// Download raw bytes from any URL (no authentication).
  /// Used for fetching avatar images, etc.
  pub fn download_bytes(&self, url: &str) -> Result<Vec<u8>, StravaError> {
    let response = self.client.get(url).send().map_err(Self::classify_reqwest_error)?;

    if !response.status().is_success() {
      return Err(StravaError::StravaApiResponseError(format!("Download failed with status: {}",
                                                             response.status())));
    }

    let bytes = response.bytes().map_err(|e| StravaError::StravaApiResponseError(e.to_string()))?;
    Ok(bytes.to_vec())
  }

  /// GET /athletes/{id}/stats — returns aggregate stats. Uses cache.
  pub fn get_athlete_stats(&mut self, athlete_id: u64) -> Result<AthleteStats, StravaError> {
    if let Some(cached) = self.cache.load::<AthleteStats>("stats") {
      return Ok(cached);
    }

    let response = self.strava_api_get(&format!("athletes/{athlete_id}/stats"))?;
    let body = response.text().map_err(|_| StravaError::StravaApiResponseMissingBody)?;
    log::debug!("JSON:\n{body}");

    let stats: Result<AthleteStats, serde_json::Error> = serde_json::from_str(&body);
    // dbg!(&stats);
    let stats = stats.map_err(|_| StravaError::StravaApiResponseDeserializationError(body))?;

    self.cache.save("stats", &stats, Some(Self::STATS_CACHE_TIME));
    Ok(stats)
  }

  /// Fetch all activities for a calendar year. Past years are bounded with a
  /// `before` timestamp (immutable history); the current year stays
  /// open-ended so newly-uploaded activities show up. Caches results under a
  /// per-year subdirectory with a longer TTL for past years.
  pub fn get_activities_for_year(&mut self,
                                 year: i32)
                                 -> Result<Vec<SummaryActivity>, StravaError> {
    let is_past = year < Utc::now().year();
    let year_cache = self.cache.for_year(year);

    if let Some(mut cached) = year_cache.load::<Vec<SummaryActivity>>("activities") {
      cached.sort_by(|a, b| b.start_date_local.as_deref().cmp(&a.start_date_local.as_deref()));
      return Ok(cached);
    }

    let after = jan_first_utc(year);
    let before = if is_past { Some(jan_first_utc(year + 1)) } else { None };
    let mut activities = self.fetch_activities_pages(after, before)?;

    let ttl = if is_past {
      Self::ACTIVITIES_PAST_YEAR_CACHE_TIME
    } else {
      Self::ACTIVITIES_CACHE_TIME
    };
    year_cache.save("activities", &activities, Some(ttl));

    // Sort newest-first (the API with `after` returns oldest-first)
    activities.sort_by(|a, b| b.start_date_local.as_deref().cmp(&a.start_date_local.as_deref()));
    Ok(activities)
  }

  /// Best efforts (with all-time `pr_rank`) for the runs of `year`, keyed by
  /// activity id. Activity details never change, so fetched entries are kept
  /// in an append-only per-year cache. At most
  /// `MAX_DETAIL_FETCHES_PER_CYCLE` details are fetched per call; the rest
  /// follow on later cycles. Errors (e.g. rate limiting) stop fetching but
  /// never fail the call.
  pub fn get_best_efforts(&mut self,
                          year: i32,
                          activities: &[SummaryActivity])
                          -> HashMap<u64, Vec<BestEffort>> {
    let year_cache = self.cache.for_year(year);
    let mut efforts: HashMap<u64, Vec<BestEffort>> =
      year_cache.load_stale("best_efforts").unwrap_or_default();

    let mut missing = runs_missing_best_efforts(activities, &efforts);
    // Fastest average pace first: races and fast workouts hold the best splits
    missing.sort_by(|a, b| b.average_speed.total_cmp(&a.average_speed));
    if missing.is_empty() {
      return efforts;
    }
    log::info!("Fetching best efforts for {} of {} runs",
               missing.len().min(Self::MAX_DETAIL_FETCHES_PER_CYCLE),
               missing.len());

    for a in missing.into_iter().take(Self::MAX_DETAIL_FETCHES_PER_CYCLE) {
      let detail = match self.get_activity_efforts(a.id) {
        Ok(d) => d,
        Err(e) => {
          log::warn!("Stopped fetching best efforts: {e}");
          break;
        },
      };
      // Strava computes best efforts after upload: retry recent empty ones
      // later
      if detail.best_efforts.is_empty() && is_younger_than_a_day(a.start_date.as_deref()) {
        continue;
      }
      efforts.insert(a.id, detail.best_efforts);
    }

    year_cache.save("best_efforts", &efforts, None);
    efforts
  }

  /// GET /activities/{id}, keeping only the best efforts.
  fn get_activity_efforts(&mut self, id: u64) -> Result<ActivityEfforts, StravaError> {
    let response = self.strava_api_get(&format!("activities/{id}"))?;
    let body = response.text().map_err(|_| StravaError::StravaApiResponseMissingBody)?;
    serde_json::from_str(&body).map_err(|_| {
                                 StravaError::StravaApiResponseDeserializationError(body)
                               })
  }

  /// Race-distance best efforts of every 4.95 km+ run in the athlete's
  /// history, used to rank race bests. The first calls scan the whole
  /// activity list (`HISTORY_SCAN_PAGES_PER_CYCLE` pages per call), then each
  /// call only looks at newer activities. Best efforts already in a per-year
  /// cache are reused, others are fetched (`MAX_DETAIL_FETCHES_PER_CYCLE` per
  /// call). Progress is saved as it goes; errors (e.g. rate limit) stop the
  /// work for this cycle but never fail the call.
  pub fn get_effort_history(&mut self) -> EffortHistory {
    let mut history: EffortHistory = self.cache.load_stale("effort_history").unwrap_or_default();

    // `after` moves forward with each page, so it's always page 1
    for _ in 0..Self::HISTORY_SCAN_PAGES_PER_CYCLE {
      let activities = match self.fetch_activities_page(history.scanned_until, None, 1) {
        Ok(a) => a,
        Err(e) => {
          log::warn!("Stopped scanning activity history: {e}");
          break;
        },
      };
      log::info!("Scanned {} activities of the history", activities.len());
      let mut reached_end = activities.len() < Self::PER_PAGE;
      for a in &activities {
        let Some(start) =
          a.start_date.as_deref().and_then(|d| DateTime::parse_from_rfc3339(d).ok())
        else {
          continue;
        };
        // Strava computes best efforts after upload: rescan recent ones later
        if Utc::now().signed_duration_since(start).num_hours() < 24 {
          reached_end = true;
          break;
        }
        if a.is_run() && a.distance_km() >= 4.95 {
          let start_date_local = a.start_date_local.clone().unwrap_or_default();
          history.pending.push(PendingRun { id: a.id, start_date_local });
        }
        history.scanned_until = start.timestamp();
      }
      history.history_scanned |= reached_end;
      self.cache.save("effort_history", &history, None);
      if reached_end {
        break;
      }
    }

    let mut year_efforts: HashMap<i32, HashMap<u64, Vec<BestEffort>>> = HashMap::new();
    let mut fetched = 0;
    let mut done: Vec<u64> = Vec::new();
    for run in &history.pending {
      let year = run.start_date_local.get(..4).and_then(|y| y.parse::<i32>().ok()).unwrap_or(0);
      let cached =
        year_efforts.entry(year)
                    .or_insert_with(|| {
                      self.cache.for_year(year).load_stale("best_efforts").unwrap_or_default()
                    })
                    .get(&run.id)
                    .cloned();
      let efforts = match cached {
        Some(e) => e,
        None if fetched < Self::MAX_DETAIL_FETCHES_PER_CYCLE => {
          fetched += 1;
          match self.get_activity_efforts(run.id) {
            Ok(d) => d.best_efforts,
            Err(StravaError::NotFound(_)) => {
              log::info!("Activity {} was deleted, skipping", run.id);
              Vec::new()
            },
            Err(e) => {
              log::warn!("Stopped fetching history best efforts: {e}");
              break;
            },
          }
        },
        None => continue,
      };
      history.efforts.extend(efforts.into_iter()
                                    .filter(|e| RACE_EFFORT_NAMES.contains(&e.name.as_str()))
                                    .map(|e| HistoryEffort { name:             e.name,
                                                             elapsed_time:     e.elapsed_time,
                                                             start_date_local: run.start_date_local.clone(), }));
      done.push(run.id);
    }
    history.pending.retain(|p| !done.contains(&p.id));
    log::info!("History best efforts: {} fetched, {} runs left", fetched, history.pending.len());

    self.cache.save("effort_history", &history, None);
    history
  }

  /// Paginated fetch of activities in the half-open interval `[after, before)`.
  /// No caching -- callers handle that.
  fn fetch_activities_pages(&mut self,
                            after: i64,
                            before: Option<i64>)
                            -> Result<Vec<SummaryActivity>, StravaError> {
    let mut all_activities: Vec<SummaryActivity> = Vec::new();
    let mut page = 1u32;

    loop {
      if page > Self::MAX_PAGES {
        log::warn!("Reached max pages ({}), stopping activity fetch", Self::MAX_PAGES);
        break;
      }

      let activities = self.fetch_activities_page(after, before, page)?;
      if activities.is_empty() {
        log::debug!("No more activities on page {page}");
        break;
      }

      log::debug!("Page {page}: {} activities", activities.len());
      all_activities.extend(activities);
      page += 1;
    }

    Ok(all_activities)
  }

  /// One page (oldest first) of activities in `[after, before)`.
  fn fetch_activities_page(&mut self,
                           after: i64,
                           before: Option<i64>,
                           page: u32)
                           -> Result<Vec<SummaryActivity>, StravaError> {
    let mut endpoint =
      format!("athlete/activities?after={after}&per_page={}&page={page}", Self::PER_PAGE);
    if let Some(b) = before {
      endpoint.push_str(&format!("&before={b}"));
    }
    let response = self.strava_api_get(&endpoint)?;
    let body = response.text().map_err(|_| StravaError::StravaApiResponseMissingBody)?;
    log::debug!("JSON:\n{body}");

    serde_json::from_str(&body).map_err(|_| {
                                 StravaError::StravaApiResponseDeserializationError(body)
                               })
  }

  /// Whether the refresh token was updated during this session.
  pub fn token_refreshed(&self) -> bool {
    self.token_refreshed
  }

  /// Current refresh token (possibly updated after authentication).
  pub fn refresh_token(&self) -> &str {
    self.config.refresh_token()
  }

  /// Classify a reqwest error as NetworkUnavailable when it's a connectivity
  /// issue.
  fn classify_reqwest_error(e: reqwest::Error) -> StravaError {
    if e.is_connect() || e.is_timeout() {
      StravaError::NetworkUnavailable(e.to_string())
    } else if e.is_request() {
      // DNS resolution failures and similar come through as request errors
      let msg = e.to_string().to_lowercase();
      if msg.contains("dns") || msg.contains("resolve") || msg.contains("no address") {
        StravaError::NetworkUnavailable(e.to_string())
      } else {
        StravaError::StravaApiResponseError(e.to_string())
      }
    } else {
      StravaError::StravaApiResponseError(e.to_string())
    }
  }
}

/// Unix timestamp for Jan 1 of `year` at 00:00:00 UTC.
fn jan_first_utc(year: i32) -> i64 {
  NaiveDate::from_ymd_opt(year, 1, 1).unwrap()
                                     .and_hms_opt(0, 0, 0)
                                     .unwrap()
                                     .and_utc()
                                     .timestamp()
}

fn is_younger_than_a_day(start_date: Option<&str>) -> bool {
  start_date.and_then(|d| DateTime::parse_from_rfc3339(d).ok()).is_some_and(|d| {
                                                                 Utc::now().signed_duration_since(d)
                                                                           .num_hours()
                                                                 < 24
                                                               })
}

/// Runs that may hold a 5K+ best effort but whose details are not fetched yet.
pub fn runs_missing_best_efforts<'a>(activities: &'a [SummaryActivity],
                                     efforts: &HashMap<u64, Vec<BestEffort>>)
                                     -> Vec<&'a SummaryActivity> {
  activities.iter()
            .filter(|a| a.is_run() && a.distance_km() >= 4.95 && !efforts.contains_key(&a.id))
            .collect()
}
