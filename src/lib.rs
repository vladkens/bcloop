mod addr;
mod parser;
mod walker;
pub use addr::{AddrType, parse_addr};
use sha2::Digest;
pub use walker::{BlockInfo, get_blocks_chan, get_blocks_info};

pub type WithError<T = ()> = Result<T, Box<dyn std::error::Error + Sync + Send>>;

pub fn sha256(data: &[u8]) -> [u8; 32] {
  let mut hasher = sha2::Sha256::new();
  hasher.update(data);
  hasher.finalize().into()
}

pub fn sha256d(data: &[u8]) -> [u8; 32] {
  sha256(&sha256(data))
}

pub fn rmd160(data: &[u8]) -> [u8; 20] {
  let mut hasher = ripemd::Ripemd160::new();
  hasher.update(data);
  hasher.finalize().into()
}

pub fn hash160(data: &[u8]) -> [u8; 20] {
  rmd160(&sha256(data))
}
