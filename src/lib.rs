mod walker;

pub use walker::{get_blocks_info, BlockInfo};

pub type WithError<T> = Result<T, Box<dyn std::error::Error + Sync + Send>>;
