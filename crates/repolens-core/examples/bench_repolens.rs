#[path = "../tests/common/mod.rs"]
mod common;

use std::collections::HashSet;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use common::{generate_synthetic_repo, verify_synthetic_repo_sanity, SyntheticScale};
use repolens_core::{
    build_commit_graph_from_history, compute_contributor_analytics_cached, open_repository_at,
    read_commit_history, read_commit_history_cached, AnalyticsOptions, HistoryOptions, SqliteCache,
    DEFAULT_HISTORY_LIMIT, MAX_HISTORY_LIMIT,
};
use tempfile::TempDir;

#[derive(Debug, Clone, Copy, Default)]
struct ProcessMemoryStats {
    rss_bytes: Option<u64>,
    peak_rss_bytes: Option<u64>,
}

#[cfg(target_os = "windows")]
mod os_mem {
    use super::ProcessMemoryStats;
    use std::ffi::c_void;
    use std::mem::size_of;

    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut c_void,
            ppsmem_counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
    }

    pub fn read_process_memory() -> ProcessMemoryStats {
        let mut counters = ProcessMemoryCounters {
            cb: size_of::<ProcessMemoryCounters>() as u32,
            ..Default::default()
        };
        // SAFETY: `counters` is stack-allocated with `cb` initialized to its exact byte size.
        let ok = unsafe {
            K32GetProcessMemoryInfo(
                GetCurrentProcess(),
                &mut counters,
                size_of::<ProcessMemoryCounters>() as u32,
            )
        };
        if ok != 0 {
            ProcessMemoryStats {
                rss_bytes: Some(counters.working_set_size as u64),
                peak_rss_bytes: Some(counters.peak_working_set_size as u64),
            }
        } else {
            ProcessMemoryStats::default()
        }
    }
}

#[cfg(target_os = "linux")]
mod os_mem {
    use super::ProcessMemoryStats;

    fn parse_proc_kb(line: &str) -> Option<u64> {
        let value = line.split(':').nth(1)?.trim();
        let kb_str = value.split_whitespace().next()?;
        kb_str.parse::<u64>().ok().map(|kb| kb * 1024)
    }

    pub fn read_process_memory() -> ProcessMemoryStats {
        let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
            return ProcessMemoryStats::default();
        };
        let mut rss_bytes = None;
        let mut peak_rss_bytes = None;
        for line in status.lines() {
            if line.starts_with("VmRSS:") {
                rss_bytes = parse_proc_kb(line);
            } else if line.starts_with("VmHWM:") {
                peak_rss_bytes = parse_proc_kb(line);
            }
        }
        ProcessMemoryStats {
            rss_bytes,
            peak_rss_bytes,
        }
    }
}

#[cfg(target_os = "macos")]
mod os_mem {
    use super::ProcessMemoryStats;

    #[repr(C)]
    #[derive(Default)]
    struct Timeval {
        tv_sec: isize,
        tv_usec: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Rusage {
        ru_utime: Timeval,
        ru_stime: Timeval,
        ru_maxrss: isize,
        ru_ixrss: isize,
        ru_idrss: isize,
        ru_isrss: isize,
        ru_minflt: isize,
        ru_majflt: isize,
        ru_nswap: isize,
        ru_inblock: isize,
        ru_oublock: isize,
        ru_msgsnd: isize,
        ru_msgrcv: isize,
        ru_nsignals: isize,
        ru_nvcsw: isize,
        ru_nivcsw: isize,
    }

    #[link(name = "c")]
    extern "C" {
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    }

    pub fn read_process_memory() -> ProcessMemoryStats {
        const RUSAGE_SELF: i32 = 0;
        let mut usage = Rusage::default();
        // SAFETY: `usage` is a valid zero-initialized `Rusage` struct passed by pointer.
        let rc = unsafe { getrusage(RUSAGE_SELF, &mut usage) };
        if rc == 0 && usage.ru_maxrss >= 0 {
            let max_rss = usage.ru_maxrss as u64;
            ProcessMemoryStats {
                rss_bytes: Some(max_rss),
                peak_rss_bytes: Some(max_rss),
            }
        } else {
            ProcessMemoryStats::default()
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
mod os_mem {
    use super::ProcessMemoryStats;

    pub fn read_process_memory() -> ProcessMemoryStats {
        ProcessMemoryStats::default()
    }
}

struct ScaleBenchmarkRow {
    commits: usize,
    fixture_gen_ms: f64,
    cold_live_ms: f64,
    cold_live_commits: usize,
    cold_cached_ms: f64,
    warm_cached_ms: f64,
    warm_cache_hit: Option<bool>,
    paged_warm_ms: Option<f64>,
    pagination_ms: f64,
    pagination_pages: usize,
    pagination_commits: usize,
    graph_layout_ms: f64,
    graph_nodes: usize,
    graph_edges: usize,
    graph_lanes: usize,
    analytics_cold_ms: f64,
    analytics_warm_ms: f64,
    analytics_warm_hit: Option<bool>,
    sqlite_bytes: u64,
    mem_stats: ProcessMemoryStats,
}

fn elapsed_ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1_000.0
}

fn sqlite_total_bytes(db_path: &Path) -> u64 {
    let mut total = std::fs::metadata(db_path).map(|m| m.len()).unwrap_or(0);
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = OsString::from(db_path.as_os_str());
        sidecar.push(suffix);
        let sidecar_path = PathBuf::from(sidecar);
        total += std::fs::metadata(sidecar_path)
            .map(|m| m.len())
            .unwrap_or(0);
    }
    total
}

fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    if (bytes as f64) >= MIB {
        format!("{:.2} MiB", (bytes as f64) / MIB)
    } else if (bytes as f64) >= KIB {
        format!("{:.1} KiB", (bytes as f64) / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn format_opt_bytes(bytes: Option<u64>) -> String {
    match bytes {
        Some(value) => format_bytes(value),
        None => "N/A".to_string(),
    }
}

fn scale_from_count(count: usize) -> SyntheticScale {
    match count {
        100 => SyntheticScale::Small100,
        500 => SyntheticScale::Small500,
        2_000 => SyntheticScale::Medium2k,
        10_000 => SyntheticScale::Large10k,
        50_000 => SyntheticScale::Stress50k,
        other => SyntheticScale::Custom(other),
    }
}

fn parse_cli_args() -> Result<(Vec<SyntheticScale>, bool), String> {
    let mut scales: Vec<usize> = vec![100, 500, 2_000, 10_000];
    let mut include_stress = false;
    let mut verify = false;
    let mut explicit_scales = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            println!(
                "Usage: cargo run --release -p repolens-core --example bench_repolens [-- [OPTIONS]]\n\
                 Options:\n\
                   --scales <csv>   Comma-separated commit counts (e.g. 100,500,2000,10000,50000)\n\
                   --stress         Include 50,000-commit stress scale\n\
                   --all            Include all standard scales (100,500,2000,10000,50000)\n\
                   --verify         Run synthetic repository topology sanity assertions"
            );
            std::process::exit(0);
        } else if arg == "--stress" || arg == "--all" {
            include_stress = true;
        } else if arg == "--verify" {
            verify = true;
        } else if arg == "--scales" {
            let value = args
                .next()
                .ok_or_else(|| "--scales requires a comma-separated list".to_string())?;
            scales = parse_scales_csv(&value)?;
            explicit_scales = true;
        } else if let Some(value) = arg.strip_prefix("--scales=") {
            scales = parse_scales_csv(value)?;
            explicit_scales = true;
        } else {
            return Err(format!("Unknown argument: {arg}"));
        }
    }

    if include_stress && !explicit_scales && !scales.contains(&50_000) {
        scales.push(50_000);
    }

    Ok((scales.into_iter().map(scale_from_count).collect(), verify))
}

fn parse_scales_csv(csv: &str) -> Result<Vec<usize>, String> {
    let mut parsed = Vec::new();
    for part in csv.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let count = part
            .parse::<usize>()
            .map_err(|_| format!("Invalid scale count '{part}'"))?;
        if count == 0 {
            return Err("Scale count must be at least 1".to_string());
        }
        parsed.push(count);
    }
    if parsed.is_empty() {
        return Err("At least one scale must be specified".to_string());
    }
    Ok(parsed)
}

fn run_scale_benchmark(scale: SyntheticScale, verify: bool) -> ScaleBenchmarkRow {
    let target = scale.target_commits();
    let history_limit = target.clamp(1, MAX_HISTORY_LIMIT);

    let gen_start = Instant::now();
    let (repo_dir, repo) = generate_synthetic_repo(scale);
    let fixture_gen_ms = elapsed_ms(gen_start);

    if verify {
        verify_synthetic_repo_sanity(&repo, target);
    }

    let opened = open_repository_at(repo_dir.path()).expect("open synthetic repository");
    let cache_dir = TempDir::new().expect("create cache tempdir");
    let db_path = cache_dir.path().join("bench-cache.sqlite3");
    let cache = SqliteCache::new(&db_path);

    let full_opts = HistoryOptions {
        limit: Some(history_limit),
        ..HistoryOptions::default()
    };

    // 1. Cold live history read
    let cold_live_start = Instant::now();
    let cold_live = read_commit_history(&opened.repo, &full_opts).expect("cold live history");
    let cold_live_ms = elapsed_ms(cold_live_start);
    let cold_live_commits = cold_live.visible_commit_count;

    // 2. Cold cached history read -> SQLite write
    let cold_cached_start = Instant::now();
    let cold_cached =
        read_commit_history_cached(&opened, &full_opts, &cache).expect("cold cached history");
    let cold_cached_ms = elapsed_ms(cold_cached_start);
    assert_eq!(cold_cached.cache_hit, Some(false));

    // 3. Warm cached history read -> SQLite hit
    let warm_cached_start = Instant::now();
    let warm_cached =
        read_commit_history_cached(&opened, &full_opts, &cache).expect("warm cached history");
    let warm_cached_ms = elapsed_ms(warm_cached_start);
    if target <= 10_000 {
        assert_eq!(
            warm_cached.cache_hit,
            Some(true),
            "expected warm SQLite cache hit for {target} commits"
        );
    }

    // If monolithic payload exceeded MAX_CACHE_ENTRY_BYTES (16 MiB), verify SQLite page hit at DEFAULT_HISTORY_LIMIT.
    let paged_warm_ms = if warm_cached.cache_hit != Some(true) {
        let page_opts = HistoryOptions {
            limit: Some(DEFAULT_HISTORY_LIMIT),
            ..HistoryOptions::default()
        };
        let cold_page =
            read_commit_history_cached(&opened, &page_opts, &cache).expect("cold page cached");
        assert_eq!(cold_page.cache_hit, Some(false));
        let warm_page_start = Instant::now();
        let warm_page =
            read_commit_history_cached(&opened, &page_opts, &cache).expect("warm page cached");
        let elapsed = elapsed_ms(warm_page_start);
        assert_eq!(
            warm_page.cache_hit,
            Some(true),
            "expected warm SQLite page cache hit at limit={DEFAULT_HISTORY_LIMIT}"
        );
        Some(elapsed)
    } else {
        None
    };

    // 4. Incremental cursor pagination across full history (limit = 2000)
    let page_start = Instant::now();
    let mut seen_oids = HashSet::with_capacity(cold_live_commits);
    let mut pagination_pages = 0usize;
    let mut pagination_commits = 0usize;
    let mut next_cursor: Option<String> = None;
    loop {
        let page = read_commit_history(
            &opened.repo,
            &HistoryOptions {
                limit: Some(DEFAULT_HISTORY_LIMIT),
                cursor: next_cursor.clone(),
                ..HistoryOptions::default()
            },
        )
        .expect("paginated history");
        assert!(!page.cursor_stale, "unexpected stale cursor on static repo");
        pagination_pages += 1;
        for commit in &page.commits {
            assert!(
                seen_oids.insert(commit.oid.clone()),
                "duplicate OID during pagination: {}",
                commit.oid
            );
        }
        pagination_commits += page.commits.len();
        if !page.has_more {
            assert!(
                page.next_cursor.is_none(),
                "has_more=false must emit next_cursor=None"
            );
            break;
        }
        next_cursor = page.next_cursor;
        assert!(next_cursor.is_some(), "has_more=true requires next_cursor");
    }
    let pagination_ms = elapsed_ms(page_start);
    assert_eq!(pagination_commits, cold_live_commits);

    // 5. Graph layout computation
    let graph_start = Instant::now();
    let graph = build_commit_graph_from_history(&cold_live).expect("build commit graph");
    let graph_layout_ms = elapsed_ms(graph_start);

    // 6. Contributor analytics cold vs warm SQLite hit
    let analytics_opts = AnalyticsOptions {
        limit: Some(history_limit),
        ..AnalyticsOptions::default()
    };
    let analytics_cold_start = Instant::now();
    let analytics_cold =
        compute_contributor_analytics_cached(&opened, Some(&analytics_opts), &cache)
            .expect("cold analytics");
    let analytics_cold_ms = elapsed_ms(analytics_cold_start);
    assert_eq!(analytics_cold.cache_hit, Some(false));

    let analytics_warm_start = Instant::now();
    let analytics_warm =
        compute_contributor_analytics_cached(&opened, Some(&analytics_opts), &cache)
            .expect("warm analytics");
    let analytics_warm_ms = elapsed_ms(analytics_warm_start);
    assert_eq!(analytics_warm.cache_hit, Some(true));

    let sqlite_bytes = sqlite_total_bytes(&db_path);
    let mem_stats = os_mem::read_process_memory();

    let warm_cache_hit = warm_cached.cache_hit;
    let graph_nodes = graph.nodes.len();
    let graph_edges = graph.edges.len();
    let graph_lanes = graph.lane_count;
    let analytics_warm_hit = analytics_warm.cache_hit;

    drop(graph);
    drop(cold_live);
    drop(cold_cached);
    drop(warm_cached);
    drop(analytics_cold);
    drop(analytics_warm);
    drop(cache);
    drop(opened);
    drop(repo);
    drop(repo_dir);
    drop(cache_dir);

    ScaleBenchmarkRow {
        commits: target,
        fixture_gen_ms,
        cold_live_ms,
        cold_live_commits,
        cold_cached_ms,
        warm_cached_ms,
        warm_cache_hit,
        paged_warm_ms,
        pagination_ms,
        pagination_pages,
        pagination_commits,
        graph_layout_ms,
        graph_nodes,
        graph_edges,
        graph_lanes,
        analytics_cold_ms,
        analytics_warm_ms,
        analytics_warm_hit,
        sqlite_bytes,
        mem_stats,
    }
}

fn format_markdown_table(rows: &[ScaleBenchmarkRow]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "| Scale (Commits) | Fixture Gen (ms) | Cold Live History (ms) | Cold Cached Write (ms) | Warm Cached Hit (ms) | Paginated Cursor (`limit=2000`) | Graph Layout (ms / lanes) | Analytics Cold (ms) | Analytics Warm (ms) | SQLite DB Size | Process RSS / Peak |"
    );
    let _ = writeln!(
        out,
        "| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
    );
    for r in rows {
        let warm_label = match (r.warm_cache_hit, r.paged_warm_ms) {
            (Some(true), _) => format!("{:.2}", r.warm_cached_ms),
            (_, Some(paged_ms)) => format!(
                "{:.2} (cap>16MiB; 2k hit {:.2})",
                r.warm_cached_ms, paged_ms
            ),
            _ => format!("{:.2} (cap>16MiB)", r.warm_cached_ms),
        };
        let _ = writeln!(
            out,
            "| {} | {:.2} | {:.2} ({}) | {:.2} | {} | {:.2} ({}p / {}) | {:.2} ({}n, {}e, {}L) | {:.2} | {:.2} ({}) | {} | {} / {} |",
            r.commits,
            r.fixture_gen_ms,
            r.cold_live_ms,
            r.cold_live_commits,
            r.cold_cached_ms,
            warm_label,
            r.pagination_ms,
            r.pagination_pages,
            r.pagination_commits,
            r.graph_layout_ms,
            r.graph_nodes,
            r.graph_edges,
            r.graph_lanes,
            r.analytics_cold_ms,
            r.analytics_warm_ms,
            if r.analytics_warm_hit == Some(true) {
                "hit"
            } else {
                "miss"
            },
            format_bytes(r.sqlite_bytes),
            format_opt_bytes(r.mem_stats.rss_bytes),
            format_opt_bytes(r.mem_stats.peak_rss_bytes),
        );
    }
    out
}

fn main() {
    let (scales, verify) = match parse_cli_args() {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("Error: {err}");
            std::process::exit(2);
        }
    };

    let logical_cores = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1);

    println!("=== RepoLens Core Benchmark Suite ===");
    println!(
        "Machine: os={} arch={} logical_cores={} sqlite={}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        logical_cores,
        SqliteCache::sqlite_version()
    );
    println!(
        "Scales: {}",
        scales
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!();

    let mut rows = Vec::with_capacity(scales.len());
    for scale in scales {
        let row = run_scale_benchmark(scale, verify);
        let paged_note = match row.paged_warm_ms {
            Some(ms) => format!(" paged_2k_hit={ms:.2}ms"),
            None => String::new(),
        };
        println!(
            "[{} commits] gen={:.2}ms | live={:.2}ms ({}c) | cached_cold={:.2}ms | cached_warm={:.2}ms (hit={:?}{}) | pages={} ({:.2}ms) | graph={:.2}ms ({}n/{}e/{}L) | analytics={:.2}ms -> {:.2}ms | db={} | rss={} peak={}",
            row.commits,
            row.fixture_gen_ms,
            row.cold_live_ms,
            row.cold_live_commits,
            row.cold_cached_ms,
            row.warm_cached_ms,
            row.warm_cache_hit,
            paged_note,
            row.pagination_pages,
            row.pagination_ms,
            row.graph_layout_ms,
            row.graph_nodes,
            row.graph_edges,
            row.graph_lanes,
            row.analytics_cold_ms,
            row.analytics_warm_ms,
            format_bytes(row.sqlite_bytes),
            format_opt_bytes(row.mem_stats.rss_bytes),
            format_opt_bytes(row.mem_stats.peak_rss_bytes),
        );
        rows.push(row);
    }

    println!();
    println!("### Markdown Summary Table");
    println!();
    print!("{}", format_markdown_table(&rows));
}
