use std::collections::HashSet;
use std::fmt;
use std::io::Write as _;

use git2::{Buf, ConfigLevel, Indexer, Oid, Repository, Signature, Time};
use repolens_core::{
    discover_references, read_commit_history, HistoryOptions, ReferenceKind, MAX_HISTORY_LIMIT,
};
use tempfile::TempDir;

#[allow(dead_code)]
pub const DEFAULT_SYNTHETIC_SEED: u64 = 0x5245_504F_4C45_4E53;

const BASE_TIMESTAMP: i64 = 1_700_000_000;
const BLOB_POOL_SIZE: usize = 64;

const AUTHORS: [(&str, &str, i32); 8] = [
    ("Alice Chen", "alice.chen@repolens.dev", -480),
    ("Bob Martinez", "bob.martinez@repolens.dev", -300),
    ("Carol Okafor", "carol.okafor@repolens.dev", 0),
    ("David Kim", "david.kim@repolens.dev", 540),
    ("Elena Petrova", "elena.petrova@repolens.dev", 120),
    ("Frank Lindqvist", "frank.lindqvist@repolens.dev", 60),
    ("Grace Park", "grace.park@repolens.dev", -240),
    ("Hassan Al-Mansoor", "hassan.almansoor@repolens.dev", 180),
];

const FILE_PATHS: [&str; 5] = [
    "README.md",
    "config.json",
    "Makefile",
    "src/main.rs",
    "src/app.ts",
];

/// Supported repository scales for deterministic synthetic Git fixture generation.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SyntheticScale {
    Small100,
    Small500,
    Medium2k,
    Large10k,
    Stress50k,
    Custom(usize),
}

impl SyntheticScale {
    /// Returns the exact number of commits generated for this scale.
    #[allow(dead_code)]
    pub const fn target_commits(self) -> usize {
        match self {
            Self::Small100 => 100,
            Self::Small500 => 500,
            Self::Medium2k => 2_000,
            Self::Large10k => 10_000,
            Self::Stress50k => 50_000,
            Self::Custom(count) => count,
        }
    }

    /// Returns a human-readable scale label suitable for reports and tables.
    #[allow(dead_code)]
    pub fn label(self) -> String {
        match self {
            Self::Small100 => "Small100".to_string(),
            Self::Small500 => "Small500".to_string(),
            Self::Medium2k => "Medium2k".to_string(),
            Self::Large10k => "Large10k".to_string(),
            Self::Stress50k => "Stress50k".to_string(),
            Self::Custom(count) => format!("Custom({count})"),
        }
    }
}

impl fmt::Display for SyntheticScale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Small100 => f.write_str("100"),
            Self::Small500 => f.write_str("500"),
            Self::Medium2k => f.write_str("2000"),
            Self::Large10k => f.write_str("10000"),
            Self::Stress50k => f.write_str("50000"),
            Self::Custom(count) => write!(f, "{count}"),
        }
    }
}

/// Deterministic SplitMix64 PRNG so synthetic topologies and OIDs are reproducible.
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_range(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            return 0;
        }
        (self.next_u64() % (upper as u64)) as usize
    }
}

#[derive(Clone)]
struct BranchTip {
    oid: Oid,
    file_variants: [usize; 5],
    src_tree_oid: Oid,
    timestamp: i64,
}

struct RepoBuilder<'a> {
    repo: &'a Repository,
    prng: SplitMix64,
    blob_pool: [[Oid; BLOB_POOL_SIZE]; 5],
    created_count: usize,
    base_step_secs: i64,
}

impl<'a> RepoBuilder<'a> {
    fn new(repo: &'a Repository, seed: u64, target_count: usize) -> Self {
        let blob_pool: [[Oid; BLOB_POOL_SIZE]; 5] = std::array::from_fn(|file_idx| {
            let path = FILE_PATHS[file_idx];
            std::array::from_fn(|variant| {
                let content = render_file_variant(path, variant);
                repo.blob(content.as_bytes()).expect("create pool blob")
            })
        });

        // Keep total timeline span realistic (~6 months to ~2.5 years depending on scale).
        let base_step_secs = if target_count >= 20_000 {
            900
        } else if target_count >= 5_000 {
            1_800
        } else {
            3_600
        };

        Self {
            repo,
            prng: SplitMix64::new(seed),
            blob_pool,
            created_count: 0,
            base_step_secs,
        }
    }

    fn build_src_tree(&self, variants: &[usize; 5]) -> Oid {
        let mut tb = self.repo.treebuilder(None).expect("src treebuilder");
        tb.insert("main.rs", self.blob_pool[3][variants[3]], 0o100644)
            .expect("insert main.rs");
        tb.insert("app.ts", self.blob_pool[4][variants[4]], 0o100644)
            .expect("insert app.ts");
        tb.write().expect("write src tree")
    }

    fn build_root_tree(&self, variants: &[usize; 5], src_tree_oid: Oid) -> Oid {
        let mut tb = self.repo.treebuilder(None).expect("root treebuilder");
        tb.insert("README.md", self.blob_pool[0][variants[0]], 0o100644)
            .expect("insert README.md");
        tb.insert("config.json", self.blob_pool[1][variants[1]], 0o100644)
            .expect("insert config.json");
        tb.insert("Makefile", self.blob_pool[2][variants[2]], 0o100644)
            .expect("insert Makefile");
        tb.insert("src", src_tree_oid, 0o040000)
            .expect("insert src subtree");
        tb.write().expect("write root tree")
    }

    fn next_delta_seconds(&mut self) -> i64 {
        let jitter = (self.prng.next_u64() % 600) as i64;
        self.base_step_secs + jitter
    }

    fn next_author(&mut self, ts: i64) -> Signature<'static> {
        let idx = self.prng.next_range(AUTHORS.len());
        let (name, email, offset) = AUTHORS[idx];
        Signature::new(name, email, &Time::new(ts, offset)).expect("valid author signature")
    }

    fn create_root_commit(&mut self, message: &str, ts: i64) -> BranchTip {
        let variants = [0usize; 5];
        let src_tree_oid = self.build_src_tree(&variants);
        let root_tree_oid = self.build_root_tree(&variants, src_tree_oid);
        let tree = self.repo.find_tree(root_tree_oid).expect("find root tree");
        let sig = self.next_author(ts);
        let oid = self
            .repo
            .commit(None, &sig, &sig, message, &tree, &[])
            .expect("create root commit");
        self.created_count += 1;

        BranchTip {
            oid,
            file_variants: variants,
            src_tree_oid,
            timestamp: ts,
        }
    }

    fn commit_on_branch(&mut self, tip: &BranchTip, message: &str, ts: Option<i64>) -> BranchTip {
        let file_idx = self.created_count % FILE_PATHS.len();
        let mut next_variants = tip.file_variants;
        let step = 1 + self.prng.next_range(BLOB_POOL_SIZE - 1);
        next_variants[file_idx] = (next_variants[file_idx] + step) % BLOB_POOL_SIZE;

        let src_tree_oid = if file_idx >= 3 {
            self.build_src_tree(&next_variants)
        } else {
            tip.src_tree_oid
        };
        let root_tree_oid = self.build_root_tree(&next_variants, src_tree_oid);
        let tree = self.repo.find_tree(root_tree_oid).expect("find root tree");

        let commit_ts = ts.unwrap_or_else(|| tip.timestamp + self.next_delta_seconds());
        let sig = self.next_author(commit_ts);
        let parent = self.repo.find_commit(tip.oid).expect("find parent commit");
        let oid = self
            .repo
            .commit(None, &sig, &sig, message, &tree, &[&parent])
            .expect("create branch commit");
        self.created_count += 1;

        BranchTip {
            oid,
            file_variants: next_variants,
            src_tree_oid,
            timestamp: commit_ts,
        }
    }

    fn merge_branches(
        &mut self,
        primary: &BranchTip,
        secondary: &BranchTip,
        message: &str,
    ) -> BranchTip {
        let mut merged_variants = primary.file_variants;
        // Blend secondary's changes while forcing at least one deterministic change.
        merged_variants[1] = secondary.file_variants[1];
        merged_variants[3] = secondary.file_variants[3];
        merged_variants[0] = (merged_variants[0] + 1) % BLOB_POOL_SIZE;

        let src_tree_oid = self.build_src_tree(&merged_variants);
        let root_tree_oid = self.build_root_tree(&merged_variants, src_tree_oid);
        let tree = self.repo.find_tree(root_tree_oid).expect("find merge tree");

        let commit_ts = primary.timestamp.max(secondary.timestamp) + self.next_delta_seconds();
        let sig = self.next_author(commit_ts);
        let p1 = self
            .repo
            .find_commit(primary.oid)
            .expect("find primary parent");
        let p2 = self
            .repo
            .find_commit(secondary.oid)
            .expect("find secondary parent");
        let oid = self
            .repo
            .commit(None, &sig, &sig, message, &tree, &[&p1, &p2])
            .expect("create merge commit");
        self.created_count += 1;

        BranchTip {
            oid,
            file_variants: merged_variants,
            src_tree_oid,
            timestamp: commit_ts,
        }
    }
}

fn render_file_variant(path: &str, variant: usize) -> String {
    match path {
        "README.md" => format!(
            "# RepoLens Synthetic Fixture\n\nRevision: {variant}\nModule layout: src/main.rs, src/app.ts\n"
        ),
        "config.json" => format!(
            "{{\n  \"fixture\": \"repolens\",\n  \"revision\": {variant},\n  \"cacheEnabled\": true\n}}\n"
        ),
        "Makefile" => format!(
            ".PHONY: check test\ncheck:\n\t@echo \"repolens-check-{variant}\"\ntest:\n\t@echo \"repolens-test-{variant}\"\n"
        ),
        "src/main.rs" => format!(
            "pub fn synthetic_revision() -> usize {{\n    {}\n}}\n\npub fn compute_bucket(idx: usize) -> usize {{\n    (idx + {variant}) % 64\n}}\n",
            variant
        ),
        "src/app.ts" => format!(
            "export const SYNTHETIC_REVISION = {variant};\n\nexport function formatLane(lane: number): string {{\n  return `lane-${{lane}}-${{SYNTHETIC_REVISION}}`;\n}}\n"
        ),
        _ => format!("revision={variant}\n"),
    }
}

/// Generates a deterministic synthetic Git repository at the requested `scale`.
///
/// Uses `git2`'s in-memory `treebuilder` and `commit(None, ...)` directly without
/// touching the working tree so 10,000+ commit fixtures generate in roughly a second.
#[allow(dead_code)]
pub fn generate_synthetic_repo(scale: SyntheticScale) -> (TempDir, Repository) {
    generate_synthetic_repo_with_seed(scale, DEFAULT_SYNTHETIC_SEED)
}

/// Generates a deterministic synthetic Git repository with an explicit PRNG seed.
#[allow(dead_code)]
pub fn generate_synthetic_repo_with_seed(
    scale: SyntheticScale,
    seed: u64,
) -> (TempDir, Repository) {
    let target = scale.target_commits();
    let dir = TempDir::new().expect("create synthetic repo tempdir");
    let repo = Repository::init(dir.path()).expect("init synthetic git repo");

    if target == 0 {
        repo.set_head("refs/heads/main")
            .expect("set unborn HEAD to main");
        return (dir, repo);
    }

    let odb = repo.odb().expect("open repository odb");
    let mempack = odb
        .add_new_mempack_backend(999)
        .expect("attach in-memory mempack backend");

    let mut builder = RepoBuilder::new(&repo, seed, target);

    // Reserve deterministic commit budgets for side topologies so total reachable commits == target.
    let orphan_budget = if target >= 100 {
        (target / 200).clamp(5, 15)
    } else if target >= 25 {
        2
    } else if target >= 10 {
        1
    } else {
        0
    };

    let long_lived_budget = if target >= 100 {
        (target / 50).clamp(6, 40)
    } else if target >= 25 {
        3
    } else {
        0
    };

    let remote_diverged_budget = if target >= 500 {
        5
    } else if target >= 25 {
        3
    } else if target >= 8 {
        1
    } else {
        0
    };

    let active_feat_budget = if target >= 500 {
        4
    } else if target >= 25 {
        2
    } else if target >= 6 {
        1
    } else {
        0
    };

    let mainline_budget =
        target - orphan_budget - long_lived_budget - remote_diverged_budget - active_feat_budget;

    let mut main_tip =
        builder.create_root_commit("chore: initialize synthetic repository", BASE_TIMESTAMP);
    let mut main_milestones: Vec<Oid> = vec![main_tip.oid];
    let mut feat_ref_targets: Vec<(&'static str, Oid)> = Vec::new();
    let mut long_lived_fork_point = main_tip.clone();
    let long_lived_fork_target = (mainline_budget / 6).max(1);
    let mut main_commits_created = 1usize;
    let mut episode_idx = 0usize;

    // Initial mainline sprint before branching.
    let initial_sprint = (mainline_budget.saturating_sub(1)).min(4);
    for idx in 0..initial_sprint {
        main_tip = builder.commit_on_branch(
            &main_tip,
            &format!("chore(core): bootstrap module step {}", idx + 1),
            None,
        );
        main_commits_created += 1;
        main_milestones.push(main_tip.oid);
        if main_commits_created == long_lived_fork_target {
            long_lived_fork_point = main_tip.clone();
        }
    }

    // Interleaved mainline + branch divergence/convergence + normal & nested merges.
    while main_commits_created < mainline_budget {
        let remaining = mainline_budget - main_commits_created;

        if remaining >= 9 && (episode_idx == 0 || episode_idx % 3 == 1) {
            // Nested merge episode (9 commits):
            // main forks feat -> feat forks sub -> sub merges into feat -> feat merges into main.
            let mut feat_tip = builder.commit_on_branch(
                &main_tip,
                &format!("feat(ep-{episode_idx}): start feature branch"),
                None,
            );
            let mut sub_tip = builder.commit_on_branch(
                &feat_tip,
                &format!("feat(ep-{episode_idx}): fork sub-feature"),
                Some(feat_tip.timestamp + 420),
            );
            main_tip = builder.commit_on_branch(
                &main_tip,
                &format!("fix(main-{episode_idx}): concurrent mainline update"),
                Some(feat_tip.timestamp + 780),
            );
            main_milestones.push(main_tip.oid);

            feat_tip = builder.commit_on_branch(
                &feat_tip,
                &format!("feat(ep-{episode_idx}): implement core feature logic"),
                Some(main_tip.timestamp + 300),
            );
            sub_tip = builder.commit_on_branch(
                &sub_tip,
                &format!("feat(ep-{episode_idx}): refine sub-feature edge cases"),
                Some(feat_tip.timestamp + 250),
            );
            feat_tip = builder.merge_branches(
                &feat_tip,
                &sub_tip,
                &format!("merge: integrate sub-feature into feat/ep-{episode_idx}"),
            );
            main_tip = builder.commit_on_branch(
                &main_tip,
                &format!("docs(main-{episode_idx}): update release notes"),
                Some(feat_tip.timestamp + 200),
            );
            main_milestones.push(main_tip.oid);

            feat_tip = builder.commit_on_branch(
                &feat_tip,
                &format!("test(ep-{episode_idx}): finalize feature coverage"),
                Some(main_tip.timestamp + 150),
            );
            let merged_feat_tip = feat_tip.oid;
            main_tip = builder.merge_branches(
                &main_tip,
                &feat_tip,
                &format!("merge: land feat/ep-{episode_idx} into main"),
            );
            main_milestones.push(main_tip.oid);
            if feat_ref_targets.len() < 2 {
                feat_ref_targets.push(("refs/heads/feat/nested-integration", merged_feat_tip));
            }
            main_commits_created += 9;
        } else if remaining >= 6 {
            // Standard 2-branch divergence and convergence (6 commits).
            let mut feat_tip = builder.commit_on_branch(
                &main_tip,
                &format!("feat(br-{episode_idx}): open feature branch"),
                None,
            );
            main_tip = builder.commit_on_branch(
                &main_tip,
                &format!("chore(main-{episode_idx}): mainline housekeeping"),
                Some(feat_tip.timestamp + 480),
            );
            main_milestones.push(main_tip.oid);

            feat_tip = builder.commit_on_branch(
                &feat_tip,
                &format!("feat(br-{episode_idx}): add incremental handler"),
                Some(main_tip.timestamp + 240),
            );
            feat_tip = builder.commit_on_branch(
                &feat_tip,
                &format!("test(br-{episode_idx}): verify feature behavior"),
                Some(feat_tip.timestamp + 360),
            );
            main_tip = builder.commit_on_branch(
                &main_tip,
                &format!("refactor(main-{episode_idx}): prepare integration target"),
                Some(feat_tip.timestamp + 180),
            );
            main_milestones.push(main_tip.oid);

            main_tip = builder.merge_branches(
                &main_tip,
                &feat_tip,
                &format!("merge: merge feat/br-{episode_idx} into main"),
            );
            main_milestones.push(main_tip.oid);
            main_commits_created += 6;
        } else {
            main_tip = builder.commit_on_branch(
                &main_tip,
                &format!("chore(main): sequential commit {main_commits_created}"),
                None,
            );
            main_commits_created += 1;
            main_milestones.push(main_tip.oid);
        }

        if main_commits_created >= long_lived_fork_target
            && long_lived_fork_point.oid == main_milestones[0]
        {
            long_lived_fork_point = main_tip.clone();
        }

        // Add a short linear sprint between branch episodes so topology stays balanced.
        let sprint_len = (mainline_budget - main_commits_created).min(6);
        for sprint_i in 0..sprint_len {
            main_tip = builder.commit_on_branch(
                &main_tip,
                &format!("perf(main): iteration {episode_idx}.{sprint_i}"),
                None,
            );
            main_commits_created += 1;
            main_milestones.push(main_tip.oid);
            if main_commits_created >= long_lived_fork_target
                && long_lived_fork_point.oid == main_milestones[0]
            {
                long_lived_fork_point = main_tip.clone();
            }
        }

        episode_idx += 1;
    }

    // Active unmerged feature branch forked near recent mainline.
    let active_feat_anchor = main_milestones
        .get(main_milestones.len().saturating_sub(4))
        .copied()
        .unwrap_or(main_tip.oid);
    let active_feat_base = BranchTip {
        oid: active_feat_anchor,
        file_variants: main_tip.file_variants,
        src_tree_oid: main_tip.src_tree_oid,
        timestamp: main_tip.timestamp.saturating_sub(3_600),
    };
    let mut active_feat_tip = active_feat_base;
    for i in 0..active_feat_budget {
        active_feat_tip = builder.commit_on_branch(
            &active_feat_tip,
            &format!("feat(workspace): active branch step {}", i + 1),
            Some(main_tip.timestamp + ((i as i64 + 1) * 300)),
        );
    }

    // Divergent remote-only feature branch.
    let remote_anchor = main_milestones
        .get(main_milestones.len().saturating_sub(6))
        .copied()
        .unwrap_or(main_tip.oid);
    let mut remote_feat_tip = BranchTip {
        oid: remote_anchor,
        file_variants: main_tip.file_variants,
        src_tree_oid: main_tip.src_tree_oid,
        timestamp: main_tip.timestamp.saturating_sub(5_400),
    };
    for i in 0..remote_diverged_budget {
        remote_feat_tip = builder.commit_on_branch(
            &remote_feat_tip,
            &format!("feat(remote): origin sync step {}", i + 1),
            Some(main_tip.timestamp + ((i as i64 + 1) * 240)),
        );
    }

    // Long-lived unmerged topic branch spanning from early history toward the top.
    let mut long_lived_tip = long_lived_fork_point;
    if long_lived_budget > 0 {
        let span =
            (main_tip.timestamp - long_lived_tip.timestamp).max(long_lived_budget as i64 * 600);
        let step = (span / (long_lived_budget as i64)).max(60);
        for i in 0..long_lived_budget {
            let ts = if i + 1 == long_lived_budget {
                main_tip.timestamp + 120
            } else {
                long_lived_tip.timestamp + step
            };
            long_lived_tip = builder.commit_on_branch(
                &long_lived_tip,
                &format!("wip(topic): long-lived architecture step {}", i + 1),
                Some(ts),
            );
        }
    }

    // Disconnected / orphan root commit branch (`refs/heads/orphan-notes`).
    let mut orphan_tip: Option<BranchTip> = None;
    if orphan_budget > 0 {
        let orphan_start_ts = main_tip
            .timestamp
            .saturating_sub(orphan_budget as i64 * 900);
        let mut tip = builder.create_root_commit(
            "docs(orphan): initialize orphan notes branch",
            orphan_start_ts,
        );
        for i in 1..orphan_budget {
            tip = builder.commit_on_branch(
                &tip,
                &format!("docs(orphan): update architecture notes {}", i),
                Some(orphan_start_ts + (i as i64) * 900),
            );
        }
        orphan_tip = Some(tip);
    }

    debug_assert_eq!(builder.created_count, target);

    // Register local branches, remote branches, and lightweight/annotated tags.
    repo.reference("refs/heads/main", main_tip.oid, true, "update main")
        .expect("set refs/heads/main");
    repo.set_head("refs/heads/main").expect("set HEAD");

    if active_feat_budget > 0 {
        repo.reference(
            "refs/heads/feat/core-indexing",
            active_feat_tip.oid,
            true,
            "feat/core-indexing",
        )
        .expect("set feat/core-indexing");
    }
    if let Some((ref_name, oid)) = feat_ref_targets.first() {
        repo.reference(ref_name, *oid, true, "feat nested")
            .expect("set nested feat ref");
    }

    if long_lived_budget > 0 {
        repo.reference(
            "refs/heads/topic/long-lived",
            long_lived_tip.oid,
            true,
            "topic/long-lived",
        )
        .expect("set topic/long-lived");
    }

    if let Some(tip) = orphan_tip {
        repo.reference("refs/heads/orphan-notes", tip.oid, true, "orphan-notes")
            .expect("set orphan-notes");
    }

    // Release branches & remote tracking refs.
    let milestone_len = main_milestones.len();
    let release_01_oid = main_milestones[milestone_len / 3];
    let release_02_oid = main_milestones[(milestone_len * 3) / 4];

    if target >= 10 {
        repo.reference(
            "refs/heads/release-0.1",
            release_01_oid,
            true,
            "release-0.1",
        )
        .expect("set release-0.1");
        repo.reference(
            "refs/heads/release-0.2",
            release_02_oid,
            true,
            "release-0.2",
        )
        .expect("set release-0.2");
    }

    let origin_main_oid = main_milestones
        .get(milestone_len.saturating_sub(2))
        .copied()
        .unwrap_or(main_tip.oid);
    repo.reference(
        "refs/remotes/origin/main",
        origin_main_oid,
        true,
        "origin/main",
    )
    .expect("set origin/main");
    if remote_diverged_budget > 0 {
        repo.reference(
            "refs/remotes/origin/feat/remote-sync",
            remote_feat_tip.oid,
            true,
            "origin/feat/remote-sync",
        )
        .expect("set origin/feat/remote-sync");
    }
    if target >= 10 {
        repo.reference(
            "refs/remotes/origin/release-0.2",
            release_02_oid,
            true,
            "origin/release-0.2",
        )
        .expect("set origin/release-0.2");
    }

    // Flush the in-memory pack buffer (commits, trees, blobs) into a packfile + index on disk.
    {
        if let Ok(cfg) = repo.config() {
            if let Ok(mut local_cfg) = cfg.open_level(ConfigLevel::Local) {
                let _ = local_cfg.set_i32("pack.window", 0);
            }
        }
        let mut pack_buf = Buf::new();
        mempack.dump(&repo, &mut pack_buf).expect("dump mempack");
        mempack.reset().expect("reset mempack");
        let pack_dir = repo.path().join("objects").join("pack");
        std::fs::create_dir_all(&pack_dir).expect("create objects/pack directory");
        let mut indexer = Indexer::new(None, &pack_dir, 0, false).expect("create pack indexer");
        indexer
            .write_all(&pack_buf)
            .expect("write mempack buffer to packfile");
        indexer.commit().expect("finalize packfile and index");
    }

    drop(odb);
    drop(repo);

    let repo = Repository::open(dir.path()).expect("reopen packed synthetic repo");

    // Create lightweight and annotated tags after packing commits/trees/blobs so tag objects
    // persist cleanly on disk without being skipped by mempack's commit-only dumper.
    {
        let tag_sig = Signature::new(
            "Release Bot",
            "release@repolens.dev",
            &Time::new(main_tip.timestamp + 60, 0),
        )
        .expect("tag signature");

        let release_01_obj = repo
            .find_object(release_01_oid, None)
            .expect("find release 0.1 object");
        repo.tag("v0.1.0", &release_01_obj, &tag_sig, "Release v0.1.0", false)
            .expect("create annotated tag v0.1.0");

        if milestone_len >= 2 {
            let rc_obj = repo
                .find_object(release_02_oid, None)
                .expect("find release 0.2 object");
            repo.tag_lightweight("v0.2.0-rc1", &rc_obj, false)
                .expect("create lightweight tag v0.2.0-rc1");
        }

        let main_obj = repo
            .find_object(main_tip.oid, None)
            .expect("find main object");
        repo.tag(
            "v0.3.0-dev",
            &main_obj,
            &tag_sig,
            "Synthetic snapshot v0.3.0-dev",
            false,
        )
        .expect("create annotated tag v0.3.0-dev");

        if target >= 25 {
            let mid_oid = main_milestones[milestone_len / 2];
            let mid_obj = repo.find_object(mid_oid, None).expect("find mid object");
            repo.tag_lightweight("v0.2.0-milestone", &mid_obj, false)
                .expect("create lightweight tag v0.2.0-milestone");
        }
    }

    (dir, repo)
}

/// Validates basic topological, reference, and commit-count invariants for a synthetic repo.
#[allow(dead_code)]
pub fn verify_synthetic_repo_sanity(repo: &Repository, expected_commits: usize) {
    let history = read_commit_history(
        repo,
        &HistoryOptions {
            limit: Some(expected_commits.clamp(1, MAX_HISTORY_LIMIT)),
            ..HistoryOptions::default()
        },
    )
    .expect("read synthetic commit history");

    let expected_visible = expected_commits.min(MAX_HISTORY_LIMIT);
    assert_eq!(
        history.visible_commit_count, expected_visible,
        "expected {expected_visible} visible commits, got {}",
        history.visible_commit_count
    );

    if expected_commits >= 25 {
        let (refs, _) = discover_references(repo).expect("discover references");
        assert!(
            refs.local_branches
                .iter()
                .any(|b| b.name == "main" && b.is_head),
            "expected main as HEAD branch"
        );
        assert!(
            refs.local_branches
                .iter()
                .any(|b| b.name.starts_with("feat/")),
            "expected at least one feat/* local branch"
        );
        assert!(
            refs.local_branches
                .iter()
                .any(|b| b.name.starts_with("release-")),
            "expected at least one release-* local branch"
        );
        assert!(
            refs.local_branches.iter().any(|b| b.name == "orphan-notes"),
            "expected orphan-notes branch"
        );
        assert!(
            !refs.remote_branches.is_empty(),
            "expected remote tracking branches"
        );
        assert!(
            refs.tags
                .iter()
                .any(|t| t.kind == ReferenceKind::Tag && t.is_annotated_tag),
            "expected annotated tag"
        );
        assert!(
            refs.tags
                .iter()
                .any(|t| t.kind == ReferenceKind::Tag && !t.is_annotated_tag),
            "expected lightweight tag"
        );

        if !history.history_truncated {
            let root_count = history.commits.iter().filter(|c| c.is_root).count();
            assert!(
                root_count >= 2,
                "expected at least 2 roots (main + orphan-notes), got {root_count}"
            );
        }
        assert!(
            history.commits.iter().any(|c| c.is_merge),
            "expected merge commits"
        );

        let authors: HashSet<&str> = history
            .commits
            .iter()
            .map(|c| c.author_email.as_str())
            .collect();
        assert!(authors.len() >= 2, "expected multiple authors");

        let head_commit = repo
            .head()
            .expect("head ref")
            .peel_to_commit()
            .expect("head commit");
        let head_tree = head_commit.tree().expect("head tree");
        for path in FILE_PATHS {
            assert!(
                head_tree.get_path(std::path::Path::new(path)).is_ok(),
                "expected multi-extension fixture file '{path}' in HEAD tree"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_small100_topology_and_determinism_smoke() {
        let (_dir_a, repo_a) = generate_synthetic_repo(SyntheticScale::Small100);
        verify_synthetic_repo_sanity(&repo_a, 100);

        let (_dir_b, repo_b) = generate_synthetic_repo(SyntheticScale::Small100);
        let hist_a = read_commit_history(&repo_a, &HistoryOptions::default()).expect("hist a");
        let hist_b = read_commit_history(&repo_b, &HistoryOptions::default()).expect("hist b");
        assert_eq!(hist_a.commits.len(), 100);
        assert_eq!(hist_a.commits, hist_b.commits);
    }

    #[test]
    fn synthetic_empty_custom_zero_repo_smoke() {
        let (_dir, repo) = generate_synthetic_repo(SyntheticScale::Custom(0));
        verify_synthetic_repo_sanity(&repo, 0);
    }
}
