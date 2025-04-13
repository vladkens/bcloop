mod addr;
mod parser;
mod walker;
mod xstore;

pub use addr::{AddrType, parse_addr};
pub use walker::{BlockInfo, get_blocks_chan, get_blocks_info};
pub use xstore::{TxoObj, XStore};

pub type WithError<T> = Result<T, Box<dyn std::error::Error + Sync + Send>>;
