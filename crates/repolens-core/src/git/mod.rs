pub mod history;
pub mod references;

pub use history::{read_commit_history, summarize_repository};
pub use references::discover_references;
