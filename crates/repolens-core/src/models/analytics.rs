use serde::{Deserialize, Serialize};

use super::commit::DEFAULT_HISTORY_LIMIT;
use super::repository::HeadState;

/// Default maximum commits analyzed for repository overview and contributor analytics.
pub const DEFAULT_ANALYTICS_LIMIT: usize = DEFAULT_HISTORY_LIMIT;

/// Default maximum commits inspected for bounded line addition/deletion statistics.
pub const DEFAULT_ANALYTICS_MAX_DIFF_COMMITS: usize = 200;

/// Hard upper bound on commits diffed for analytics line statistics.
pub const MAX_ANALYTICS_DIFF_COMMITS: usize = 500;

/// Default maximum changed file hotspots returned in repository insights.
pub const DEFAULT_FILE_HOTSPOTS_LIMIT: usize = 15;

/// Default maximum file extension hotspots returned in repository insights.
pub const DEFAULT_EXTENSION_HOTSPOTS_LIMIT: usize = 12;

/// Options controlling repository overview and contributor analytics computation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct AnalyticsOptions {
    pub limit: Option<usize>,
    pub include_remote_branches: bool,
    pub include_tags: bool,
    pub reference_filter: Option<String>,
    pub include_line_stats: bool,
    pub max_diff_commits: Option<usize>,
    pub bypass_cache: bool,
}

impl Default for AnalyticsOptions {
    fn default() -> Self {
        Self {
            limit: Some(DEFAULT_ANALYTICS_LIMIT),
            include_remote_branches: true,
            include_tags: true,
            reference_filter: None,
            include_line_stats: true,
            max_diff_commits: Some(DEFAULT_ANALYTICS_MAX_DIFF_COMMITS),
            bypass_cache: false,
        }
    }
}

/// Commit and line activity aggregated into a UTC day (`YYYY-MM-DD`) or month (`YYYY-MM`) bucket.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActivityBucket {
    pub period: String,
    pub commit_count: usize,
    pub additions: usize,
    pub deletions: usize,
}

/// Aggregated commit and bounded line statistics for a normalized contributor identity.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ContributorStat {
    pub identity_key: String,
    pub display_name: String,
    pub email: Option<String>,
    pub commit_count: usize,
    pub share_percent: f64,
    pub additions: usize,
    pub deletions: usize,
    pub first_commit_timestamp: i64,
    pub last_commit_timestamp: i64,
}

/// High-level repository overview enriched with contributor and activity metrics.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryOverview {
    pub name: String,
    pub path: String,
    pub head: HeadState,
    pub is_bare: bool,
    pub is_empty: bool,
    pub is_shallow: bool,
    pub local_branch_count: usize,
    pub remote_branch_count: usize,
    pub tag_count: usize,
    pub visible_commit_count: usize,
    pub contributor_count: usize,
    pub history_truncated: bool,
    pub is_partial: bool,
    pub latest_commit_timestamp: Option<i64>,
    pub earliest_visible_timestamp: Option<i64>,
    pub active_days_count: usize,
}

/// Commit activity aggregated for a single UTC day of the week (Mon..Sun).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WeekdayActivity {
    pub weekday: u8,
    pub label: String,
    pub commit_count: usize,
}

/// Commit activity aggregated for a single UTC hour of the day (`0..=23`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HourActivity {
    pub hour: u8,
    pub commit_count: usize,
}

/// UTC weekday and hour commit cadence distribution and 7x24 matrix.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TemporalCadence {
    pub by_weekday: Vec<WeekdayActivity>,
    pub by_hour: Vec<HourActivity>,
    pub weekday_hour_matrix: Vec<Vec<usize>>,
    pub peak_weekday: Option<String>,
    pub peak_hour_utc: Option<u8>,
}

impl Default for TemporalCadence {
    fn default() -> Self {
        const WEEKDAY_LABELS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        let by_weekday = WEEKDAY_LABELS
            .iter()
            .enumerate()
            .map(|(idx, label)| WeekdayActivity {
                weekday: idx as u8,
                label: (*label).to_string(),
                commit_count: 0,
            })
            .collect();
        let by_hour = (0u8..24)
            .map(|hour| HourActivity {
                hour,
                commit_count: 0,
            })
            .collect();
        Self {
            by_weekday,
            by_hour,
            weekday_hour_matrix: vec![vec![0; 24]; 7],
            peak_weekday: None,
            peak_hour_utc: None,
        }
    }
}

/// Bounded file-level churn and touch hotspot summary.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileHotspot {
    pub path: String,
    pub touch_count: usize,
    pub additions: usize,
    pub deletions: usize,
    pub last_touched_timestamp: i64,
}

/// Bounded file-extension churn and touch hotspot summary.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionHotspot {
    pub extension: String,
    pub touch_count: usize,
    pub distinct_file_count: usize,
    pub additions: usize,
    pub deletions: usize,
}

/// Bounded repository file and extension churn hotspots derived from analyzed commits.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryHotspots {
    pub available: bool,
    pub commits_analyzed: usize,
    pub truncated: bool,
    pub files: Vec<FileHotspot>,
    pub extensions: Vec<ExtensionHotspot>,
}

/// Contributor leaderboard and UTC activity series derived from bounded commit history.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ContributorAnalytics {
    pub overview: RepositoryOverview,
    pub total_commits_analyzed: usize,
    pub history_truncated: bool,
    pub is_partial: bool,
    pub line_stats_available: bool,
    pub line_stats_commits_analyzed: usize,
    pub line_stats_truncated: bool,
    pub total_additions: usize,
    pub total_deletions: usize,
    pub contributor_count: usize,
    pub contributors: Vec<ContributorStat>,
    pub most_active_contributors: Vec<ContributorStat>,
    pub activity_by_day: Vec<ActivityBucket>,
    pub activity_by_month: Vec<ActivityBucket>,
    #[serde(default)]
    pub cadence: TemporalCadence,
    #[serde(default)]
    pub hotspots: RepositoryHotspots,
    #[serde(default)]
    pub cache_hit: Option<bool>,
}
