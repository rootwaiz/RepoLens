use std::collections::{BTreeMap, HashMap};

use git2::{Oid, Patch, Repository};

use crate::errors::CoreError;
use crate::git::diff::{
    build_tree_diff, find_shallow_missing_parent, inspect_delta_blobs, MAX_INSPECTABLE_BLOB_BYTES,
};
use crate::git::history::read_commit_history;
use crate::models::{
    ActivityBucket, AnalyticsOptions, ContributorAnalytics, ContributorStat, HeadState,
    HistoryOptions, RepositoryOverview, DEFAULT_ANALYTICS_LIMIT,
    DEFAULT_ANALYTICS_MAX_DIFF_COMMITS, MAX_ANALYTICS_DIFF_COMMITS,
};
use crate::repository::OpenedRepository;

const MOST_ACTIVE_CONTRIBUTORS_LIMIT: usize = 5;
const MAX_ANALYTICS_DELTAS_PER_COMMIT: usize = 500;

struct ContributorAccumulator {
    identity_key: String,
    display_name: String,
    display_name_timestamp: i64,
    email: Option<String>,
    commit_count: usize,
    additions: usize,
    deletions: usize,
    first_commit_timestamp: i64,
    last_commit_timestamp: i64,
}

#[derive(Default)]
struct BucketAccumulator {
    commit_count: usize,
    additions: usize,
    deletions: usize,
}

struct CommitLineStats {
    additions: usize,
    deletions: usize,
    skipped_any: bool,
    commit_analyzed: bool,
}

/// Computes repository overview metrics, contributor statistics, and UTC activity timelines.
pub fn compute_contributor_analytics(
    opened: &OpenedRepository,
    options: Option<&AnalyticsOptions>,
) -> Result<ContributorAnalytics, CoreError> {
    let opts = options.cloned().unwrap_or_default();
    let history_opts = HistoryOptions {
        limit: Some(opts.limit.unwrap_or(DEFAULT_ANALYTICS_LIMIT)),
        include_remote_branches: opts.include_remote_branches,
        include_tags: opts.include_tags,
        reference_filter: opts.reference_filter.clone(),
    };

    let history = read_commit_history(&opened.repo, &history_opts)?;

    let repo_is_empty = matches!(history.references.head, HeadState::Unborn { .. })
        && history.references.local_branches.is_empty()
        && history.references.remote_branches.is_empty()
        && history.references.tags.is_empty();

    let total_commits_analyzed = history.commits.len();
    let is_partial = history.history_truncated;

    if history.commits.is_empty() {
        let overview = RepositoryOverview {
            name: opened.name.clone(),
            path: opened.canonical_root.to_string_lossy().into_owned(),
            head: history.references.head,
            is_bare: opened.is_bare,
            is_empty: repo_is_empty,
            is_shallow: opened.is_shallow,
            local_branch_count: history.references.local_branches.len(),
            remote_branch_count: history.references.remote_branches.len(),
            tag_count: history.references.tags.len(),
            visible_commit_count: 0,
            contributor_count: 0,
            history_truncated: history.history_truncated,
            is_partial,
            latest_commit_timestamp: None,
            earliest_visible_timestamp: None,
            active_days_count: 0,
        };

        return Ok(ContributorAnalytics {
            overview,
            total_commits_analyzed: 0,
            history_truncated: history.history_truncated,
            is_partial,
            line_stats_available: false,
            line_stats_commits_analyzed: 0,
            line_stats_truncated: false,
            total_additions: 0,
            total_deletions: 0,
            contributor_count: 0,
            contributors: Vec::new(),
            most_active_contributors: Vec::new(),
            activity_by_day: Vec::new(),
            activity_by_month: Vec::new(),
        });
    }

    let max_diff_commits = opts
        .max_diff_commits
        .unwrap_or(DEFAULT_ANALYTICS_MAX_DIFF_COMMITS)
        .min(MAX_ANALYTICS_DIFF_COMMITS);

    let mut contributors_map: HashMap<String, ContributorAccumulator> = HashMap::new();
    let mut day_buckets: BTreeMap<String, BucketAccumulator> = BTreeMap::new();
    let mut month_buckets: BTreeMap<String, BucketAccumulator> = BTreeMap::new();

    let mut latest_commit_timestamp: Option<i64> = None;
    let mut earliest_visible_timestamp: Option<i64> = None;

    let mut line_stats_commits_analyzed: usize = 0;
    let mut line_stats_truncated =
        opts.include_line_stats && total_commits_analyzed > max_diff_commits;
    let mut total_additions: usize = 0;
    let mut total_deletions: usize = 0;

    for (idx, commit) in history.commits.iter().enumerate() {
        let ts = commit.author_timestamp;
        latest_commit_timestamp = Some(latest_commit_timestamp.map_or(ts, |cur| cur.max(ts)));
        earliest_visible_timestamp = Some(earliest_visible_timestamp.map_or(ts, |cur| cur.min(ts)));

        let (identity_key, email, display_name) =
            normalize_contributor_identity(&commit.author_name, &commit.author_email);

        let (additions, deletions) = if opts.include_line_stats && idx < max_diff_commits {
            let stats = compute_commit_line_stats(&opened.repo, &commit.oid)?;
            if stats.skipped_any {
                line_stats_truncated = true;
            }
            if stats.commit_analyzed {
                line_stats_commits_analyzed += 1;
            }
            (stats.additions, stats.deletions)
        } else {
            (0, 0)
        };

        total_additions += additions;
        total_deletions += deletions;

        let contributor = contributors_map
            .entry(identity_key.clone())
            .or_insert_with(|| ContributorAccumulator {
                identity_key,
                display_name: display_name.clone(),
                display_name_timestamp: ts,
                email,
                commit_count: 0,
                additions: 0,
                deletions: 0,
                first_commit_timestamp: ts,
                last_commit_timestamp: ts,
            });

        contributor.commit_count += 1;
        contributor.additions += additions;
        contributor.deletions += deletions;
        contributor.first_commit_timestamp = contributor.first_commit_timestamp.min(ts);
        contributor.last_commit_timestamp = contributor.last_commit_timestamp.max(ts);
        if ts > contributor.display_name_timestamp && !commit.author_name.trim().is_empty() {
            contributor.display_name = display_name;
            contributor.display_name_timestamp = ts;
        }

        let (day_period, month_period) = format_utc_day_and_month(ts);

        let day_entry = day_buckets.entry(day_period).or_default();
        day_entry.commit_count += 1;
        day_entry.additions += additions;
        day_entry.deletions += deletions;

        let month_entry = month_buckets.entry(month_period).or_default();
        month_entry.commit_count += 1;
        month_entry.additions += additions;
        month_entry.deletions += deletions;
    }

    let mut contributors: Vec<ContributorStat> = contributors_map
        .into_values()
        .map(|acc| {
            let share_percent =
                ((acc.commit_count as f64 / total_commits_analyzed as f64) * 1000.0).round() / 10.0;
            ContributorStat {
                identity_key: acc.identity_key,
                display_name: acc.display_name,
                email: acc.email,
                commit_count: acc.commit_count,
                share_percent,
                additions: acc.additions,
                deletions: acc.deletions,
                first_commit_timestamp: acc.first_commit_timestamp,
                last_commit_timestamp: acc.last_commit_timestamp,
            }
        })
        .collect();

    contributors.sort_by(|a, b| {
        b.commit_count
            .cmp(&a.commit_count)
            .then_with(|| (b.additions + b.deletions).cmp(&(a.additions + a.deletions)))
            .then_with(|| b.last_commit_timestamp.cmp(&a.last_commit_timestamp))
            .then_with(|| a.identity_key.cmp(&b.identity_key))
    });

    let contributor_count = contributors.len();
    let most_active_contributors: Vec<ContributorStat> = contributors
        .iter()
        .take(MOST_ACTIVE_CONTRIBUTORS_LIMIT)
        .cloned()
        .collect();

    let activity_by_day: Vec<ActivityBucket> = day_buckets
        .into_iter()
        .map(|(period, acc)| ActivityBucket {
            period,
            commit_count: acc.commit_count,
            additions: acc.additions,
            deletions: acc.deletions,
        })
        .collect();

    let activity_by_month: Vec<ActivityBucket> = month_buckets
        .into_iter()
        .map(|(period, acc)| ActivityBucket {
            period,
            commit_count: acc.commit_count,
            additions: acc.additions,
            deletions: acc.deletions,
        })
        .collect();

    let line_stats_available = opts.include_line_stats && line_stats_commits_analyzed > 0;
    if opts.include_line_stats && max_diff_commits == 0 {
        line_stats_truncated = true;
    }

    let overview = RepositoryOverview {
        name: opened.name.clone(),
        path: opened.canonical_root.to_string_lossy().into_owned(),
        head: history.references.head,
        is_bare: opened.is_bare,
        is_empty: repo_is_empty,
        is_shallow: opened.is_shallow,
        local_branch_count: history.references.local_branches.len(),
        remote_branch_count: history.references.remote_branches.len(),
        tag_count: history.references.tags.len(),
        visible_commit_count: history.visible_commit_count,
        contributor_count,
        history_truncated: history.history_truncated,
        is_partial,
        latest_commit_timestamp,
        earliest_visible_timestamp,
        active_days_count: activity_by_day.len(),
    };

    Ok(ContributorAnalytics {
        overview,
        total_commits_analyzed,
        history_truncated: history.history_truncated,
        is_partial,
        line_stats_available,
        line_stats_commits_analyzed,
        line_stats_truncated,
        total_additions,
        total_deletions,
        contributor_count,
        contributors,
        most_active_contributors,
        activity_by_day,
        activity_by_month,
    })
}

fn normalize_contributor_identity(
    author_name: &str,
    author_email: &str,
) -> (String, Option<String>, String) {
    let trimmed_email = author_email.trim();
    let trimmed_name = author_name.trim();

    if !trimmed_email.is_empty() {
        let normalized_email = trimmed_email.to_lowercase();
        let display_name = if trimmed_name.is_empty() {
            normalized_email.clone()
        } else {
            trimmed_name.to_string()
        };
        return (
            normalized_email.clone(),
            Some(normalized_email),
            display_name,
        );
    }

    if !trimmed_name.is_empty() {
        let identity_key = format!("name:{}", trimmed_name.to_lowercase());
        return (identity_key, None, trimmed_name.to_string());
    }

    ("unknown".to_string(), None, "Unknown".to_string())
}

fn compute_commit_line_stats(
    repo: &Repository,
    oid_str: &str,
) -> Result<CommitLineStats, CoreError> {
    let oid = Oid::from_str(oid_str).map_err(CoreError::from_git_operation)?;
    let commit = repo
        .find_commit(oid)
        .map_err(CoreError::from_git_operation)?;

    let new_tree = match commit.tree() {
        Ok(tree) => tree,
        Err(_) => {
            return Ok(CommitLineStats {
                additions: 0,
                deletions: 0,
                skipped_any: true,
                commit_analyzed: false,
            });
        }
    };

    let old_tree = if commit.parent_count() == 0 {
        if find_shallow_missing_parent(repo, &commit).is_some() {
            return Ok(CommitLineStats {
                additions: 0,
                deletions: 0,
                skipped_any: true,
                commit_analyzed: false,
            });
        }
        None
    } else {
        match commit.parent(0).and_then(|parent| parent.tree()) {
            Ok(tree) => Some(tree),
            Err(_) => {
                // Shallow boundary or missing parent object: skip line stats cleanly without failing analytics.
                return Ok(CommitLineStats {
                    additions: 0,
                    deletions: 0,
                    skipped_any: true,
                    commit_analyzed: false,
                });
            }
        }
    };

    let diff = match build_tree_diff(repo, old_tree.as_ref(), Some(&new_tree)) {
        Ok(d) => d,
        Err(_) => {
            return Ok(CommitLineStats {
                additions: 0,
                deletions: 0,
                skipped_any: true,
                commit_analyzed: false,
            });
        }
    };

    let delta_count = diff.deltas().len();
    let mut additions: usize = 0;
    let mut deletions: usize = 0;
    let mut skipped_any = delta_count > MAX_ANALYTICS_DELTAS_PER_COMMIT;

    for idx in 0..delta_count.min(MAX_ANALYTICS_DELTAS_PER_COMMIT) {
        let Some(delta) = diff.get_delta(idx) else {
            continue;
        };

        let Ok(blob_check) = inspect_delta_blobs(repo, &delta, MAX_INSPECTABLE_BLOB_BYTES) else {
            skipped_any = true;
            continue;
        };

        if blob_check.is_binary {
            continue;
        }
        if blob_check.is_huge {
            skipped_any = true;
            continue;
        }

        if let Ok(Some(patch)) = Patch::from_diff(&diff, idx) {
            if patch.delta().flags().is_binary() {
                continue;
            }
            if let Ok((_, add, del)) = patch.line_stats() {
                additions += add;
                deletions += del;
            }
        }
    }

    Ok(CommitLineStats {
        additions,
        deletions,
        skipped_any,
        commit_analyzed: true,
    })
}

fn unix_seconds_to_utc_ymd(timestamp: i64) -> (i64, u32, u32) {
    let days = timestamp.div_euclid(86_400);
    // Howard Hinnant's civil_from_days algorithm (days since 1970-01-01).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m as u32, d as u32)
}

fn format_utc_day_and_month(timestamp: i64) -> (String, String) {
    let (year, month, day) = unix_seconds_to_utc_ymd(timestamp);
    if year < 0 {
        let abs_year = year.unsigned_abs();
        (
            format!("-{abs_year:04}-{month:02}-{day:02}"),
            format!("-{abs_year:04}-{month:02}"),
        )
    } else {
        (
            format!("{year:04}-{month:02}-{day:02}"),
            format!("{year:04}-{month:02}"),
        )
    }
}
