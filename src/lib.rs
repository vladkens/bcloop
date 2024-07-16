mod parser;
mod txo_map;
mod walker;

pub use parser::{Tx, TxIn, TxOut};
pub use txo_map::TxoMap;
pub use walker::{get_blocks_chan, get_ordered_blocks_info, BlockInfo};

pub type WithError<T> = Result<T, Box<dyn std::error::Error + Sync + Send>>;
