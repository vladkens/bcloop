mod parser;
mod walker;
mod xstore;

pub use walker::{get_blocks_chan, get_blocks_info, BlockInfo};
pub use xstore::XStore;

pub type WithError<T> = Result<T, Box<dyn std::error::Error + Sync + Send>>;
