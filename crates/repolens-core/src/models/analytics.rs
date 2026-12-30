use serde::{Deserialize, Serialize};

use super::commit::DEFAULT_HISTORY_LIMIT;
use super::repository::HeadState;

/// Default maximum commits analyzed for repository overview and contributor analytics.
pub const DEFAULT_ANALYTICS_LIMIT: usize = DEFAULT_HISTORY_LIMIT;

/// Default maximum commits inspected for bounded line addition/deletion statistics.
pub const DEFAULT_ANALYTICS_MAX_DIFF_COMMITS: usize = 200;

/// Hard upper bound on commits diffed for analytics line statistics.
pub const MAX_ANALYTICS_DIFF_COMMITS: usize = 500;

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
}
