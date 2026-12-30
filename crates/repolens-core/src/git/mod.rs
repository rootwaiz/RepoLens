pub mod analytics;
pub mod comparison;
pub mod diff;
pub mod graph;
pub mod history;
pub mod references;

pub use analytics::compute_contributor_analytics;
pub use comparison::compare_references;
pub use diff::{compute_commit_diff, inspect_commit_detail};
pub use graph::{build_commit_graph, build_commit_graph_from_history};
pub use history::{read_commit_history, summarize_repository};
pub use references::discover_references;
