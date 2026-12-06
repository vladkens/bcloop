// Copyright (c) vladkens | MIT License | https://github.com/vladkens/bcloop
//! Reads Bitcoin-like blockchains from a node's blk*.dat files, block by block in chain order.

mod bcreader;
mod bcutils;
mod bcwalker;

pub use bcreader::{Block, Tx, TxIn, TxOut};
pub use bcutils::{AddrType, hash160, rmd160, sha256, sha256d};
pub use bcwalker::{BcWalker, BlockInfo};
