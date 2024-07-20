use std::sync::Arc;

use bcloop::{get_blocks_chan, get_blocks_info, BlockInfo, WithError, XStore};
use bitcoin_hashes::{sha256, Hash};
use rayon::prelude::*;
use thousands::Separable;

fn get_pbar(blocks_info: Arc<Vec<BlockInfo>>) -> indicatif::ProgressBar {
  let size = blocks_info.iter().map(|b| b.block_len as u64).sum();
  let pbar = indicatif::ProgressBar::new(size);
  let pfmt = "{wide_msg} {decimal_bytes} / {decimal_total_bytes} ~ {elapsed} < {eta} ~ {decimal_bytes_per_sec}";
  pbar.set_style(indicatif::ProgressStyle::with_template(pfmt).unwrap());
  // pbar.enable_steady_tick(std::time::Duration::from_millis(500));
  pbar
}

fn main() -> WithError<()> {
  // when one core doing I/O, the other core can do the processing
  let cpu_count = std::thread::available_parallelism()?.get();
  rayon::ThreadPoolBuilder::new().num_threads(cpu_count * 2).build_global()?;

  let bc_dir = std::env::args().nth(1).unwrap_or("/data/volumes/btc/blocks".to_string());
  let bc_dir = std::path::absolute(&bc_dir)?.to_str().unwrap().to_string();

  let out_csv = std::env::args().nth(2).unwrap_or("utxos.csv".to_string());
  let out_csv = std::path::absolute(&out_csv)?.to_str().unwrap().to_string();

  let bc_hash = sha256::Hash::hash(&bc_dir.as_bytes()).to_byte_array();
  let tmp_dir = format!("/tmp/bcloop-{}", hex::encode(&bc_hash[0..2]));

  let mut txos = XStore::new(&tmp_dir);
  let height = txos.get_last_height();

  println!("Reading blocks from: {}", bc_dir);
  println!("Writing UTXOs to: {} | Using temp dir: {}", out_csv, tmp_dir);

  let stime = std::time::Instant::now();
  let blocks_info = get_blocks_info(&bc_dir)?;
  println!(
    "Found {} blocks in {:.1}s | Restore from height: {}",
    blocks_info.len().separate_with_commas(),
    stime.elapsed().as_secs_f64(),
    height.separate_with_commas()
  );

  let blocks_info = match height {
    0 => blocks_info, // 0 means no blocks processed yet
    _ => blocks_info[(height as usize + 1)..].to_vec(),
  };
  let blocks_info = Arc::new(blocks_info);

  let pbar = get_pbar(blocks_info.clone());
  let rx = get_blocks_chan(blocks_info.clone());
  while let Ok(rs) = rx.recv() {
    let (block, block_len) = rs;
    let block_msg = format!("Block {}", block.height.separate_with_commas());
    pbar.set_message(format!("{block_msg} Q: {}", txos.pending_len().separate_with_commas()));
    pbar.inc(block_len as u64);

    for tx in block.txs.iter() {
      for (idx, txo) in tx.outputs.iter().enumerate() {
        let obj = bcloop::TxoObj {
          height: block.height,
          amount: txo.amount,
          script: txo.script_pub.clone(),
        };
        txos.add((tx.txid, idx as u32), obj);
      }

      for txi in tx.inputs.iter() {
        txos.del((txi.prev_tx, txi.prev_idx));
      }
    }

    if txos.pending_len() >= 20_000_000 {
      pbar.set_message(format!("{block_msg} Checkpoint..."));
      pbar.tick();
      let (elapsed, diff) = txos.dump_all()?;
      pbar.println(format!("Dumped in {:.1}s | Diff: {}", elapsed, diff.separate_with_commas()));
    }
  }

  let (elapsed, diff) = txos.dump_all()?;
  pbar.println(format!("Dumped in {:.1}s | Diff: {}", elapsed, diff.separate_with_commas()));
  pbar.finish();

  let blocks_processed = txos.get_last_height() - height;
  println!(
    "Processed {} blocks in {:.1}s",
    blocks_processed.separate_with_commas(),
    stime.elapsed().as_secs_f64()
  );

  let stime = std::time::Instant::now();
  txos.dump_to_csv(&out_csv)?;
  println!("Dumped to CSV in {:.1}s", stime.elapsed().as_secs_f64());

  Ok(())
}
