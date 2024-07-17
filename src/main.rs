use std::sync::Arc;

use bcloop::{get_blocks_chan, get_blocks_info, BlockInfo, WithError, XStore};
use rayon::prelude::*;
use thousands::Separable;

fn get_pbar(blocks_info: Arc<Vec<BlockInfo>>) -> indicatif::ProgressBar {
  let size = blocks_info.iter().map(|b| b.block_len as u64).sum();
  let pbar = indicatif::ProgressBar::new(size);
  let pfmt = "{wide_msg} {decimal_bytes} / {decimal_total_bytes} ~ {elapsed} < {eta} ~ {decimal_bytes_per_sec}";
  pbar.set_style(indicatif::ProgressStyle::with_template(pfmt).unwrap());
  pbar.enable_steady_tick(std::time::Duration::from_millis(500));
  pbar
}

fn main() -> WithError<()> {
  // when one core doing I/O, the other core can do the processing
  let cpu_count = std::thread::available_parallelism()?.get();
  rayon::ThreadPoolBuilder::new().num_threads(cpu_count * 2).build_global()?;

  let bc_dir = std::env::args().nth(1).unwrap_or("/data/volumes/btc/blocks".to_string());
  println!("Reading blocks from: {}", bc_dir);

  let stime = std::time::Instant::now();
  let blocks_info = get_blocks_info(&bc_dir)?;
  println!("Elapsed: {:?} ~ {}", stime.elapsed(), blocks_info.len());

  let mut txos = XStore::new();
  let stime = std::time::Instant::now();
  let pbar = get_pbar(blocks_info.clone());

  let mut check_height = 0;
  let rx = get_blocks_chan(blocks_info.clone());
  while let Ok(rs) = rx.recv() {
    let (block, block_len) = rs;
    let block_msg = format!("Block {}", block.height.separate_with_commas());
    pbar.set_message(format!("{block_msg} Q: {}", txos.temp_len().separate_with_commas()));
    pbar.inc(block_len as u64);

    assert_eq!(block.height, check_height);
    check_height += 1;

    for tx in block.txs.iter() {
      for (idx, txo) in tx.outputs.iter().enumerate() {
        txos.add((tx.txid, idx as u32), txo.clone());
      }

      for txi in tx.inputs.iter() {
        txos.del((txi.prev_tx, txi.prev_idx));
      }
    }

    if txos.temp_len() >= 25_000_000 {
      pbar.set_message(format!("{block_msg} Checkpoint..."));
      let stime = std::time::Instant::now();
      let changes = txos.dump_all()?;
      pbar.println(format!("Dumped in {:?} ~ {:?}", stime.elapsed(), changes));
    }
  }

  pbar.finish();
  txos.dump_all()?;
  println!("Elapsed: {:?}", stime.elapsed());

  Ok(())
}
