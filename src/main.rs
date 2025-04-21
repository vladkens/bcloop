use std::sync::Arc;

use bcloop::{BlockInfo, WithError, get_blocks_chan, get_blocks_info, sha256};
use fxhash::{FxHashMap as HashMap, FxHashSet as HashSet};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use store::{Store, TxoKey, TxoVal};
use thousands::Separable;

mod store;

fn checkpoint(pbar: &indicatif::ProgressBar, cache: &mut Store, msg: String, height: u32) {
  let (txo, txi) = (cache.pending_txo(), cache.pending_txi());
  if txo + txi == 0 {
    return;
  }

  pbar.set_message(format!("{msg} | flushing..."));
  pbar.println(format!(
    ">> Block {} | {} ~ {}",
    height.separate_with_commas(),
    txo.separate_with_commas(),
    txi.separate_with_commas()
  ));

  let stime = std::time::Instant::now();
  cache.dump(pbar);

  pbar.println(format!(
    ">> Block {} flushed in {:.1}s",
    height.separate_with_commas(),
    stime.elapsed().as_secs_f64()
  ));
}

const GB: usize = 1024 * 1024 * 1024;
const MEM_LIMIT: usize = 4 * GB;

fn main() -> WithError<()> {
  // when one core doing I/O, the other core can do the processing
  let cpu_count = std::thread::available_parallelism()?.get();
  rayon::ThreadPoolBuilder::new().num_threads(cpu_count * 2).build_global()?;

  let blocks_dir = std::env::args().nth(1).expect("Usage: bcloop <bc_dir> [<out_csv>]");
  let blocks_dir = std::path::absolute(&blocks_dir)?.to_str().unwrap().to_string();

  let out_csv = std::env::args().nth(2).unwrap_or("utxos.csv".to_string());
  let out_csv = std::path::absolute(&out_csv)?.to_str().unwrap().to_string();

  let stime = std::time::Instant::now();
  print!("Loading blocks from {} ~ ", blocks_dir);
  let blocks_dat = get_blocks_info(&blocks_dir)?;
  let blocks_len = blocks_dat.len();
  println!("Blocks: {} ({:.1}s)", blocks_len.separate_with_commas(), stime.elapsed().as_secs_f64());

  let stime = std::time::Instant::now();
  let store_dir = format!(".bcloop-{}", hex::encode(&sha256(blocks_dir.as_bytes())[0..2]));
  let store_dir = std::env::current_dir().map(|x| x.join(store_dir))?.to_str().unwrap().to_string();
  print!("Loading store from {} ~ ", store_dir);
  let mut store = Store::open(&store_dir, MEM_LIMIT)?;
  let top_block = store.last_checkpoint();
  println!("Height: {} ({:.1}s)", top_block.separate_with_commas(), stime.elapsed().as_secs_f64());

  let was_size = blocks_dat[0..=top_block as usize].iter().map(|b| b.block_len as u64).sum::<u64>();
  let all_size = blocks_dat.iter().map(|b| b.block_len as u64).sum::<u64>();
  let pbar = indicatif::ProgressBar::new(all_size);
  let pfmt = "{wide_msg} {decimal_bytes} / {decimal_total_bytes} ~ {elapsed} < {eta} ~ {decimal_bytes_per_sec}";
  pbar.set_style(indicatif::ProgressStyle::with_template(pfmt).unwrap());
  pbar.inc(was_size as u64);

  let chan = get_blocks_chan(Arc::new(if top_block > 0 {
    blocks_dat[(top_block as usize + 1)..].to_vec()
  } else {
    blocks_dat
  }));

  while let Ok((blk, blk_size)) = chan.recv() {
    let msg = format!(
      "{} / {} | Chkpt: {} | Q: {}",
      blk.height.separate_with_commas(),
      blocks_len.separate_with_commas(),
      store.last_checkpoint().separate_with_commas(),
      (store.pending_txo() + store.pending_txi()).separate_with_commas()
    );
    pbar.set_message(msg.clone());
    pbar.inc(blk_size as u64);

    if !store.can_take(blk.txs.len(), blk.txs.len()) {
      checkpoint(&pbar, &mut store, msg.clone(), blk.height);
    }

    for tx in blk.txs.iter() {
      for (idx, txo) in tx.outputs.iter().enumerate() {
        let key = TxoKey { txid: tx.txid, idx: idx as u32 };
        let val = TxoVal { height: blk.height, amount: txo.amount, script: txo.script_pub.clone() };
        store.add(key, val);
      }

      for txi in tx.inputs.iter() {
        let key = TxoKey { txid: txi.prev_tx, idx: txi.prev_idx };
        store.del(key);
      }
    }
  }

  checkpoint(&pbar, &mut store, "Final flush".to_string(), blocks_len as u32);
  pbar.finish();

  Ok(())
}
