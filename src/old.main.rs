use bcloop::{get_blocks_chan, get_ordered_blocks_info, BlockInfo, TxoMap, WithError};
use bitcoin_hashes::{ripemd160, sha256, Hash};
use core::hash;
use std::fmt::format;
use std::hash::DefaultHasher;
use std::mem::size_of;
use std::vec;
use std::{error::Error, sync::Arc};

fn get_pbar(blocks_info: Arc<Vec<BlockInfo>>) -> indicatif::ProgressBar {
  let size = blocks_info.iter().map(|b| b.block_len as u64).sum();
  let pbar = indicatif::ProgressBar::new(size);
  let pfmt = "{wide_msg} {decimal_bytes} / {decimal_total_bytes} ~ {elapsed} < {eta} ~ {decimal_bytes_per_sec}";
  pbar.set_style(indicatif::ProgressStyle::with_template(pfmt).unwrap());
  pbar.enable_steady_tick(std::time::Duration::from_millis(500));
  pbar
}

struct XSet {
  buckets: Vec<Vec<([u8; 29], u16)>>,
}

impl XSet {
  pub fn new() -> Self {
    let capacity = 2usize.pow(24);
    let mut buckets = Vec::with_capacity(capacity);
    for _ in 0..capacity {
      buckets.push(Vec::new());
    }
    Self { buckets }
  }

  pub fn insert(&mut self, key: [u8; 32]) {
    let idx: usize = key[0] as usize | (key[1] as usize) << 8 | (key[2] as usize) << 16;
    let key: [u8; 29] = key[3..].try_into().unwrap();
    let bucket = &mut self.buckets[idx];
    for (pos, (k, v)) in bucket.iter_mut().enumerate() {
      if *k == key {
        *v += 1;
        return;
      }
    }

    bucket.push((key, 0));
  }

  pub fn remove(&mut self, key: [u8; 32]) {
    let idx: usize = key[0] as usize | (key[1] as usize) << 8 | (key[2] as usize) << 16;
    let key: [u8; 29] = key[3..].try_into().unwrap();
    let bucket = &mut self.buckets[idx];
    for (pos, (k, v)) in bucket.iter_mut().enumerate() {
      if *k == key {
        *v -= 1;
        if *v == 0 {
          bucket.remove(pos);
        }
        return;
      }
    }
  }

  pub fn size(&self) -> usize {
    self.buckets.iter().map(|b| b.len()).sum()
  }
}

fn print_mem_usage() {
  if let Some(usage) = memory_stats::memory_stats() {
    let phy_mb: f64 = usage.physical_mem as f64 / 1024.0 / 1024.0;
    let vir_mb: f64 = usage.virtual_mem as f64 / 1024.0 / 1024.0;
    println!("Phys {:.2}MB, Virt {:.2}MB", phy_mb, vir_mb);
  } else {
    println!("Couldn't get the current memory usage :(");
  }
}

#[tokio::main]
async fn main() -> WithError<()> {
  // type X = u32;
  // let val = Vec::<X>::with_capacity(1024);
  // println!("Size of X: {}", size_of::<X>());
  // println!("Size of Vec<X>: {}", size_of::<Vec<X>>());
  // println!("Size of Val<X>: {}", std::mem::size_of_val(&val));

  let (bc_dir, db_path) = ("/data/volumes/btc/blocks", "/data/btc.csv");
  // let (bc_dir, db_path) = ("/data/volumes/bch/blocks", "/data/bch.csv");
  // let (bc_dir, db_path) = ("/data/volumes/ltc/blocks", "/data/out/utxo.db");

  let stime = std::time::Instant::now();
  let blocks_info = get_ordered_blocks_info(bc_dir.to_string()).await;
  let blocks_info = Arc::new(blocks_info);
  println!("{} blocks found in {:.2}s", blocks_info.len(), stime.elapsed().as_secs_f64());

  // let mut txos = TxoMap::with_capacity(2usize.pow(20)); // 1 048 576
  let mut max_tx_txo = 0;

  let mut total_tx = 0;
  let mut total_txo = 0;
  let mut total_txi = 0;

  let mut txos = hashbrown::HashSet::new();

  let pbar = get_pbar(Arc::clone(&blocks_info));
  let mut rx = get_blocks_chan(Arc::clone(&blocks_info));
  while let Some(res) = rx.recv().await {
    let (block, block_len) = res;
    pbar.set_message(format!("Block {} ~ q: {}", block.height, rx.len()));
    pbar.inc(block_len);

    total_tx += block.txs.len();
    for tx in block.txs.iter() {
      total_txo += tx.outputs.len();
      total_txi += tx.inputs.len();

      max_tx_txo = max_tx_txo.max(tx.outputs.len());
      for (idx, txo) in tx.outputs.iter().enumerate() {
        //   // txos.insert((tx.txid.0, idx as u32), txo.clone());
        txos.insert((tx.txid.0, idx as u32));
        // txos.insert(tx.txid.0);
        // cf.add(&(tx.txid.0, idx)).unwrap();
      }

      for txi in tx.inputs.iter() {
        txos.remove(&(txi.prev_tx.0, txi.prev_idx));
        // txos.remove(txi.prev_tx.0);
        // cf.delete(&(txi.prev_tx.0, txi.prev_idx));
      }
    }
  }

  pbar.finish();
  print_mem_usage();

  println!("Total tx: {}", total_tx);
  println!("Total txo: {}", total_txo);
  println!("Total txi: {}", total_txi);

  println!("Max txo per tx: {}", max_tx_txo);
  println!("Avg txo per tx: {:.2}", total_txo as f64 / total_tx as f64);
  println!("Final size: {}", txos.len());
  println!("------------");

  // let mut txos = HashMap::new();

  // let pbar = get_pbar(Arc::clone(&blocks_info));
  // let mut rx = get_blocks_chan(Arc::clone(&blocks_info));
  // while let Some(res) = rx.recv().await {
  //   let (block, block_len) = res;
  //   pbar.set_message(format!("Block {} ~ q: {}", block.height, rx.len()));
  //   pbar.inc(block_len);

  //   total_tx += block.txs.len();
  //   for tx in block.txs.iter() {
  //     total_txo += tx.outputs.len();
  //     total_txi += tx.inputs.len();

  //     max_tx_txo = max_tx_txo.max(tx.outputs.len());
  //     for (idx, txo) in tx.outputs.iter().enumerate() {
  //       let mut k: [u8; 32 + 4] = [0; 36];
  //       k[..32].copy_from_slice(&tx.txid.0);
  //       k[32..].copy_from_slice(&(idx as u32).to_le_bytes());
  //       if qf.lookup_value(&k) {
  //         txos.insert((tx.txid.0, idx as u32), txo.clone());
  //       }
  //     }

  //     // remove false positives
  //     for txi in tx.inputs.iter() {
  //       txos.remove(&(txi.prev_tx.0, txi.prev_idx));
  //     }
  //   }
  // }

  // pbar.finish();

  // let mut wtr = csv::Writer::from_path(db_path)?;
  // for (txid, doc) in txos.iter() {
  //   wtr.write_record(&[
  //     hex::encode(txid.0),
  //     txid.1.to_string(),
  //     doc.amount.to_string(),
  //     hex::encode(&doc.script_pub),
  //   ])?;
  // }
  // wtr.flush()?;

  Ok(())
}
