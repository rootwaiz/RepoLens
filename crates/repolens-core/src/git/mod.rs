pub mod analytics;
pub mod comparison;
pub mod diff;
pub mod graph;
pub mod history;
pub mod references;

pub use analytics::{compute_contributor_analytics, compute_contributor_analytics_with_control};
pub use comparison::compare_references;
pub use diff::{compute_commit_diff, inspect_commit_detail};
pub use graph::{
    build_commit_graph, build_commit_graph_from_history,
    build_commit_graph_from_history_with_control, build_commit_graph_with_control,
};
pub use history::{
    merge_commit_history_pages, read_commit_history, read_commit_history_with_control,
    summarize_repository, summarize_repository_with_control,
};
pub use references::discover_references;
