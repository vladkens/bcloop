use bcloop::{BlockInfo, WithError, get_blocks_info};
use thousands::Separable;

mod utxodump;

pub use utxodump::{TxoKey, TxoVal, utxodump};

fn get_pbar(blocks_dat: &Vec<BlockInfo>) -> indicatif::ProgressBar {
  let all_size = blocks_dat.iter().map(|b| b.block_len as u64).sum::<u64>();
  let pbar = indicatif::ProgressBar::new(all_size);
  let pfmt = "{wide_msg} {decimal_bytes} / {decimal_total_bytes} ~ {elapsed} < {eta} ~ {decimal_bytes_per_sec}";
  pbar.set_style(indicatif::ProgressStyle::with_template(pfmt).unwrap());
  pbar
}

fn load_blocks(blocks_dir: &str) -> WithError<Vec<BlockInfo>> {
  let stime = std::time::Instant::now();
  print!("Loading blocks from {} ~ ", blocks_dir);

  let blocks_dat = get_blocks_info(&blocks_dir)?;
  let blocks_len = blocks_dat.len();
  println!("Blocks: {} ({:.1}s)", blocks_len.separate_with_commas(), stime.elapsed().as_secs_f64());
  Ok(blocks_dat)
}

#[derive(Debug, serde::Deserialize)]
struct CsvRow {
  height: u32,
  txid: String,
  idx: u32,
  amount: u64,
  addr: String,
  script: String,
}

pub fn print_160(utxofile: &str) -> WithError {
  let utxofile = std::fs::canonicalize(utxofile)?.to_str().unwrap().to_string();

  let mut rdr = csv::Reader::from_path(utxofile)?;
  for row in rdr.deserialize() {
    let row: CsvRow = row?;
    if row.addr.len() != 40 {
      continue;
    }

    println!("{}", row.addr);
  }

  return Ok(());
}
