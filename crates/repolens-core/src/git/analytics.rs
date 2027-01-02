use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use git2::{DiffDelta, Oid, Patch, Repository};

use crate::errors::CoreError;
use crate::git::diff::{
    build_tree_diff, find_shallow_missing_parent, inspect_delta_blobs, MAX_INSPECTABLE_BLOB_BYTES,
};
use crate::git::history::read_commit_history_with_monitor;
use crate::models::{
    ActivityBucket, AnalyticsOptions, ContributorAnalytics, ContributorStat, ExtensionHotspot,
    FileHotspot, HeadState, HistoryOptions, HourActivity, RepositoryHotspots, RepositoryOverview,
    TemporalCadence, WeekdayActivity, DEFAULT_ANALYTICS_LIMIT, DEFAULT_ANALYTICS_MAX_DIFF_COMMITS,
    DEFAULT_EXTENSION_HOTSPOTS_LIMIT, DEFAULT_FILE_HOTSPOTS_LIMIT, MAX_ANALYTICS_DIFF_COMMITS,
};
use crate::progress::{CancellationFlag, OperationMonitor, OperationProgress, OperationStage};
use crate::repository::OpenedRepository;

const MOST_ACTIVE_CONTRIBUTORS_LIMIT: usize = 5;
const MAX_ANALYTICS_DELTAS_PER_COMMIT: usize = 500;
const MAX_HOTSPOT_TRACKED_FILES: usize = 20_000;
const NO_EXTENSION_LABEL: &str = "(no ext)";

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

struct FileHotspotAccumulator {
    touch_count: usize,
    additions: usize,
    deletions: usize,
    last_touched_timestamp: i64,
}

#[derive(Default)]
struct ExtensionHotspotAccumulator {
    touch_count: usize,
    distinct_file_count: usize,
    additions: usize,
    deletions: usize,
}

#[derive(Default)]
struct HotspotAccumulator {
    files: HashMap<String, FileHotspotAccumulator>,
    extensions: HashMap<String, ExtensionHotspotAccumulator>,
    capped: bool,
}

impl HotspotAccumulator {
    fn record_delta(&mut self, path: String, additions: usize, deletions: usize, timestamp: i64) {
        let ext = extract_normalized_extension(&path);

        if let Some(existing_file) = self.files.get_mut(&path) {
            existing_file.touch_count += 1;
            existing_file.additions += additions;
            existing_file.deletions += deletions;
            existing_file.last_touched_timestamp =
                existing_file.last_touched_timestamp.max(timestamp);

            let ext_entry = self.extensions.entry(ext).or_default();
            ext_entry.touch_count += 1;
            ext_entry.additions += additions;
            ext_entry.deletions += deletions;
            return;
        }

        if self.files.len() >= MAX_HOTSPOT_TRACKED_FILES {
            self.capped = true;
            return;
        }

        self.files.insert(
            path,
            FileHotspotAccumulator {
                touch_count: 1,
                additions,
                deletions,
                last_touched_timestamp: timestamp,
            },
        );

        let ext_entry = self.extensions.entry(ext).or_default();
        ext_entry.touch_count += 1;
        ext_entry.distinct_file_count += 1;
        ext_entry.additions += additions;
        ext_entry.deletions += deletions;
    }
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
    compute_contributor_analytics_with_control(opened, options, None, None)
}

/// Computes repository overview metrics, contributor statistics, and UTC activity timelines
/// with cooperative cancellation and progress reporting.
pub fn compute_contributor_analytics_with_control(
    opened: &OpenedRepository,
    options: Option<&AnalyticsOptions>,
    cancel: Option<&CancellationFlag>,
    on_progress: Option<&(dyn Fn(OperationProgress) + Send + Sync)>,
) -> Result<ContributorAnalytics, CoreError> {
    let mut monitor = OperationMonitor::new(cancel, on_progress);
    compute_contributor_analytics_with_monitor(opened, options, &mut monitor)
}

pub(crate) fn compute_contributor_analytics_with_monitor(
    opened: &OpenedRepository,
    options: Option<&AnalyticsOptions>,
    monitor: &mut OperationMonitor<'_>,
) -> Result<ContributorAnalytics, CoreError> {
    monitor.check_cancelled()?;
    let opts = options.cloned().unwrap_or_default();
    let history_opts = HistoryOptions {
        limit: Some(opts.limit.unwrap_or(DEFAULT_ANALYTICS_LIMIT)),
        include_remote_branches: opts.include_remote_branches,
        include_tags: opts.include_tags,
        reference_filter: opts.reference_filter.clone(),
        ..HistoryOptions::default()
    };

    let history = read_commit_history_with_monitor(&opened.repo, &history_opts, monitor)?;
    monitor.check_cancelled()?;

    let repo_is_empty = matches!(history.references.head, HeadState::Unborn { .. })
        && history.references.local_branches.is_empty()
        && history.references.remote_branches.is_empty()
        && history.references.tags.is_empty();

    let total_commits_analyzed = history.commits.len();
    let is_partial = history.history_truncated;

    if history.commits.is_empty() {
        monitor.report(OperationStage::ComputingAnalytics, 0, Some(0), true);
        let overview = RepositoryOverview {
            name: opened.name.clone(),
            path: opened.canonical_root.to_string_lossy().into_owned(),
            head: history.references.head,
            is_bare: opened.is_bare,
            is_empty: repo_is_empty,
            is_shallow: opened.repo.is_shallow(),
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
            cadence: TemporalCadence::default(),
            hotspots: RepositoryHotspots::default(),
            cache_hit: None,
        });
    }

    let max_diff_commits = opts
        .max_diff_commits
        .unwrap_or(DEFAULT_ANALYTICS_MAX_DIFF_COMMITS)
        .min(MAX_ANALYTICS_DIFF_COMMITS);
    let diff_target = if opts.include_line_stats {
        total_commits_analyzed.min(max_diff_commits)
    } else {
        0
    };

    if diff_target > 0 {
        monitor.report(OperationStage::DiffingCommits, 0, Some(diff_target), true);
    } else {
        monitor.report(
            OperationStage::ComputingAnalytics,
            0,
            Some(total_commits_analyzed),
            true,
        );
    }

    let mut contributors_map: HashMap<String, ContributorAccumulator> = HashMap::new();
    let mut day_buckets: BTreeMap<String, BucketAccumulator> = BTreeMap::new();
    let mut month_buckets: BTreeMap<String, BucketAccumulator> = BTreeMap::new();
    let mut cadence = TemporalCadence::default();
    let mut hotspot_acc = HotspotAccumulator::default();

    let mut latest_commit_timestamp: Option<i64> = None;
    let mut earliest_visible_timestamp: Option<i64> = None;

    let mut line_stats_commits_analyzed: usize = 0;
    let mut line_stats_truncated =
        opts.include_line_stats && total_commits_analyzed > max_diff_commits;
    let mut total_additions: usize = 0;
    let mut total_deletions: usize = 0;

    for (idx, commit) in history.commits.iter().enumerate() {
        monitor.check_cancelled()?;
        let ts = commit.author_timestamp;
        latest_commit_timestamp = Some(latest_commit_timestamp.map_or(ts, |cur| cur.max(ts)));
        earliest_visible_timestamp = Some(earliest_visible_timestamp.map_or(ts, |cur| cur.min(ts)));

        record_cadence_commit(&mut cadence, ts);

        let (identity_key, email, display_name) =
            normalize_contributor_identity(&commit.author_name, &commit.author_email);

        let (additions, deletions) = if opts.include_line_stats && idx < max_diff_commits {
            let stats = compute_commit_line_stats(
                &opened.repo,
                &commit.oid,
                ts,
                &mut hotspot_acc,
                monitor,
            )?;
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

        if opts.include_line_stats && idx < max_diff_commits {
            monitor.report(
                OperationStage::DiffingCommits,
                idx + 1,
                Some(diff_target),
                idx + 1 == diff_target,
            );
        } else {
            monitor.report(
                OperationStage::ComputingAnalytics,
                idx + 1,
                Some(total_commits_analyzed),
                idx + 1 == total_commits_analyzed,
            );
        }
    }

    monitor.report(
        OperationStage::ComputingAnalytics,
        total_commits_analyzed,
        Some(total_commits_analyzed),
        true,
    );
    monitor.check_cancelled()?;

    finalize_cadence_peaks(&mut cadence);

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

    let hotspots_available = opts.include_line_stats && line_stats_commits_analyzed > 0;
    let hotspots_truncated = is_partial || line_stats_truncated || hotspot_acc.capped;
    let hotspots = finalize_hotspots(
        hotspot_acc,
        hotspots_available,
        line_stats_commits_analyzed,
        hotspots_truncated,
    );

    let overview = RepositoryOverview {
        name: opened.name.clone(),
        path: opened.canonical_root.to_string_lossy().into_owned(),
        head: history.references.head,
        is_bare: opened.is_bare,
        is_empty: repo_is_empty,
        is_shallow: opened.repo.is_shallow(),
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
        cadence,
        hotspots,
        cache_hit: None,
    })
}

fn utc_weekday_and_hour(timestamp: i64) -> (usize, usize) {
    let days = timestamp.div_euclid(86_400);
    // 1970-01-01 was Thursday (index 3 in Mon=0..Sun=6).
    let weekday = (days.rem_euclid(7) + 3).rem_euclid(7) as usize;
    let hour = (timestamp.rem_euclid(86_400) / 3_600) as usize;
    (weekday, hour)
}

fn record_cadence_commit(cadence: &mut TemporalCadence, timestamp: i64) {
    let (weekday_idx, hour_idx) = utc_weekday_and_hour(timestamp);
    if let Some(entry) = cadence.by_weekday.get_mut(weekday_idx) {
        entry.commit_count += 1;
    }
    if let Some(entry) = cadence.by_hour.get_mut(hour_idx) {
        entry.commit_count += 1;
    }
    if let Some(cell) = cadence
        .weekday_hour_matrix
        .get_mut(weekday_idx)
        .and_then(|row| row.get_mut(hour_idx))
    {
        *cell += 1;
    }
}

fn finalize_cadence_peaks(cadence: &mut TemporalCadence) {
    cadence.peak_weekday = cadence
        .by_weekday
        .iter()
        .filter(|entry| entry.commit_count > 0)
        .fold(None, |best: Option<&WeekdayActivity>, cur| match best {
            Some(prev) if prev.commit_count >= cur.commit_count => Some(prev),
            _ => Some(cur),
        })
        .map(|entry| entry.label.clone());

    cadence.peak_hour_utc = cadence
        .by_hour
        .iter()
        .filter(|entry| entry.commit_count > 0)
        .fold(None, |best: Option<&HourActivity>, cur| match best {
            Some(prev) if prev.commit_count >= cur.commit_count => Some(prev),
            _ => Some(cur),
        })
        .map(|entry| entry.hour);
}

fn extract_delta_path(delta: &DiffDelta<'_>) -> Option<String> {
    delta
        .new_file()
        .path_bytes()
        .filter(|bytes| !bytes.is_empty())
        .or_else(|| {
            delta
                .old_file()
                .path_bytes()
                .filter(|bytes| !bytes.is_empty())
        })
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
}

fn extract_normalized_extension(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| NO_EXTENSION_LABEL.to_string())
}

fn finalize_hotspots(
    acc: HotspotAccumulator,
    available: bool,
    commits_analyzed: usize,
    truncated: bool,
) -> RepositoryHotspots {
    if !available {
        return RepositoryHotspots {
            available: false,
            commits_analyzed,
            truncated,
            files: Vec::new(),
            extensions: Vec::new(),
        };
    }

    let mut files: Vec<FileHotspot> = acc
        .files
        .into_iter()
        .map(|(path, stats)| FileHotspot {
            path,
            touch_count: stats.touch_count,
            additions: stats.additions,
            deletions: stats.deletions,
            last_touched_timestamp: stats.last_touched_timestamp,
        })
        .collect();

    files.sort_by(|a, b| {
        b.touch_count
            .cmp(&a.touch_count)
            .then_with(|| {
                b.additions
                    .saturating_add(b.deletions)
                    .cmp(&a.additions.saturating_add(a.deletions))
            })
            .then_with(|| a.path.cmp(&b.path))
    });
    files.truncate(DEFAULT_FILE_HOTSPOTS_LIMIT);

    let mut extensions: Vec<ExtensionHotspot> = acc
        .extensions
        .into_iter()
        .map(|(extension, stats)| ExtensionHotspot {
            extension,
            touch_count: stats.touch_count,
            distinct_file_count: stats.distinct_file_count,
            additions: stats.additions,
            deletions: stats.deletions,
        })
        .collect();

    extensions.sort_by(|a, b| {
        b.touch_count
            .cmp(&a.touch_count)
            .then_with(|| {
                b.additions
                    .saturating_add(b.deletions)
                    .cmp(&a.additions.saturating_add(a.deletions))
            })
            .then_with(|| a.extension.cmp(&b.extension))
    });
    extensions.truncate(DEFAULT_EXTENSION_HOTSPOTS_LIMIT);

    RepositoryHotspots {
        available,
        commits_analyzed,
        truncated,
        files,
        extensions,
    }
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
    commit_timestamp: i64,
    hotspots: &mut HotspotAccumulator,
    monitor: &OperationMonitor<'_>,
) -> Result<CommitLineStats, CoreError> {
    monitor.check_cancelled()?;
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
        monitor.check_cancelled()?;
        let Some(delta) = diff.get_delta(idx) else {
            continue;
        };

        let (delta_add, delta_del) =
            match inspect_delta_blobs(repo, &delta, MAX_INSPECTABLE_BLOB_BYTES) {
                Ok(blob_check) if blob_check.is_binary => (0, 0),
                Ok(blob_check) if blob_check.is_huge => {
                    skipped_any = true;
                    (0, 0)
                }
                Ok(_) => match Patch::from_diff(&diff, idx) {
                    Ok(Some(patch)) => {
                        if patch.delta().flags().is_binary() {
                            (0, 0)
                        } else if let Ok((_, add, del)) = patch.line_stats() {
                            (add, del)
                        } else {
                            skipped_any = true;
                            (0, 0)
                        }
                    }
                    Ok(None) => (0, 0),
                    Err(_) => {
                        skipped_any = true;
                        (0, 0)
                    }
                },
                Err(_) => {
                    skipped_any = true;
                    (0, 0)
                }
            };

        additions += delta_add;
        deletions += delta_del;

        if let Some(path) = extract_delta_path(&delta) {
            hotspots.record_delta(path, delta_add, delta_del, commit_timestamp);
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

#[cfg(test)]
mod tests {
    use super::{
        finalize_hotspots, utc_weekday_and_hour, HotspotAccumulator, MAX_HOTSPOT_TRACKED_FILES,
    };

    #[test]
    fn weekday_and_hour_handle_epoch_and_negative_timestamps() {
        // 1970-01-01 00:00:00 UTC -> Thu (3), hour 0
        assert_eq!(utc_weekday_and_hour(0), (3, 0));
        // 1969-12-31 23:59:59 UTC -> Wed (2), hour 23
        assert_eq!(utc_weekday_and_hour(-1), (2, 23));
        // 1969-12-29 05:00:00 UTC -> Mon (0), hour 5
        assert_eq!(utc_weekday_and_hour(-3 * 86_400 + 5 * 3_600), (0, 5));
        // 1969-12-28 18:30:00 UTC -> Sun (6), hour 18
        assert_eq!(
            utc_weekday_and_hour(-4 * 86_400 + 18 * 3_600 + 1_800),
            (6, 18)
        );
    }

    #[test]
    fn hotspot_accumulator_caps_tracked_files_and_keeps_updating_existing_keys() {
        let mut acc = HotspotAccumulator::default();
        for idx in 0..MAX_HOTSPOT_TRACKED_FILES {
            acc.record_delta(format!("dir/file_{idx:05}.rs"), 2, 1, 1_700_000_000);
        }
        assert!(!acc.capped);
        assert_eq!(acc.files.len(), MAX_HOTSPOT_TRACKED_FILES);

        // Existing file continues updating even at the cap without flipping `capped`.
        acc.record_delta("dir/file_00000.rs".to_string(), 10, 5, 1_700_000_100);
        assert!(!acc.capped);
        assert_eq!(acc.files["dir/file_00000.rs"].touch_count, 2);
        assert_eq!(acc.files["dir/file_00000.rs"].additions, 12);
        assert_eq!(acc.files["dir/file_00000.rs"].deletions, 6);
        assert_eq!(
            acc.files["dir/file_00000.rs"].last_touched_timestamp,
            1_700_000_100
        );

        // New file beyond MAX_HOTSPOT_TRACKED_FILES is rejected and sets `capped`.
        acc.record_delta("dir/overflow_new.rs".to_string(), 99, 99, 1_700_000_200);
        assert!(acc.capped);
        assert!(!acc.files.contains_key("dir/overflow_new.rs"));
        assert_eq!(acc.files.len(), MAX_HOTSPOT_TRACKED_FILES);

        let finalized = finalize_hotspots(acc, true, 1, true);
        assert!(finalized.truncated);
        assert_eq!(finalized.files[0].path, "dir/file_00000.rs");
        assert_eq!(finalized.extensions[0].extension, "rs");
        assert_eq!(
            finalized.extensions[0].distinct_file_count,
            MAX_HOTSPOT_TRACKED_FILES
        );
    }
}
