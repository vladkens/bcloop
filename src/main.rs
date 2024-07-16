// use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bcloop::{get_blocks_chan, get_ordered_blocks_info, BlockInfo, WithError};
use bitcoin_hashes::hash160::Hash;
use futures::SinkExt;
use hashbrown::{HashMap, HashSet};
use rayon::prelude::*;

type TxoId = ([u8; 32], u32);

fn get_pbar(blocks_info: Arc<Vec<BlockInfo>>) -> indicatif::ProgressBar {
  let size = blocks_info.iter().map(|b| b.block_len as u64).sum();
  let pbar = indicatif::ProgressBar::new(size);
  let pfmt = "{wide_msg} {decimal_bytes} / {decimal_total_bytes} ~ {elapsed} < {eta} ~ {decimal_bytes_per_sec}";
  pbar.set_style(indicatif::ProgressStyle::with_template(pfmt).unwrap());
  pbar.enable_steady_tick(std::time::Duration::from_millis(500));
  pbar
}

struct XStore {
  txo_buckets: Vec<HashMap<TxoId, bcloop::TxOut>>,
  txi_buckets: Vec<HashSet<TxoId>>,
  bkt_bits: u8,
}

impl XStore {
  fn new() -> Self {
    let bkt_bits = 3 as u8; // 2^3 = 8
    let capacity = 2usize.pow(bkt_bits as u32);

    let mut txo_buckets = Vec::with_capacity(capacity);
    let mut txi_buckets = Vec::with_capacity(capacity);

    for _ in 0..capacity {
      txo_buckets.push(HashMap::new());
      txi_buckets.push(HashSet::new());
    }

    XStore { txo_buckets, txi_buckets, bkt_bits }
  }

  fn add(&mut self, txo_id: TxoId, txo: bcloop::TxOut) {
    let idx = (txo_id.0[0] as usize) >> (8 - self.bkt_bits);
    self.txo_buckets[idx].insert(txo_id, txo);
  }

  fn del(&mut self, txo_id: TxoId) {
    let idx = (txo_id.0[0] as usize) >> (8 - self.bkt_bits);
    if (self.txo_buckets[idx].contains_key(&txo_id)) {
      self.txo_buckets[idx].remove(&txo_id);
    } else {
      self.txi_buckets[idx].insert(txo_id);
    }
  }

  fn temp_len(&self) -> usize {
    self.txo_buckets.iter().map(|b| b.len()).sum()
  }

  fn dump_all(&mut self) -> WithError<Vec<(usize, usize)>> {
    let items = (0..self.txo_buckets.len())
      .into_iter()
      .map(|idx| {
        let txo_bucket = std::mem::replace(&mut self.txo_buckets[idx], HashMap::new());
        let txi_bucket = std::mem::replace(&mut self.txi_buckets[idx], HashSet::new());
        (idx, txo_bucket, txi_bucket)
      })
      .collect::<Vec<_>>();

    let items = items.into_par_iter().map(|(idx, txos, txis)| -> WithError<(usize, usize)> {
      let tmp_file = format!("/tmp/bcloop{:03}.tmp", idx);

      let mut tmp_dict: HashMap<TxoId, bcloop::TxOut> = match std::fs::File::open(&tmp_file) {
        Ok(f) => bincode::deserialize_from(std::io::BufReader::new(f))?,
        Err(_) => HashMap::new(),
      };

      let was_size = tmp_dict.len();
      tmp_dict.extend(txos.into_iter());

      for txo_id in txis.iter() {
        tmp_dict.remove(txo_id);
      }

      let wtr = std::io::BufWriter::new(std::fs::File::create(&tmp_file)?);
      bincode::serialize_into(wtr, &tmp_dict)?;

      let now_size = tmp_dict.len();
      Ok((was_size, now_size))
    });

    let items = items.collect::<Vec<_>>();
    let items = items.into_iter().map(|rs| rs.unwrap_or((0, 0))).collect::<Vec<_>>();

    Ok(items)
  }
}

#[tokio::main]
async fn main() -> WithError<()> {
  let (bc_dir, db_path) = ("/data/volumes/bch/blocks", "/data/bch.db");

  let blocks_info = get_ordered_blocks_info(bc_dir.to_string()).await;
  let blocks_info = Arc::new(blocks_info);

  let pbar = get_pbar(Arc::clone(&blocks_info));
  let mut txos = XStore::new();

  let mut rx = get_blocks_chan(Arc::clone(&blocks_info));

  while let Some(res) = rx.recv().await {
    let (block, block_len) = res;
    pbar.set_message(format!("Block {} / Txo: {}", block.height, txos.temp_len()));
    pbar.inc(block_len);

    for tx in block.txs.iter() {
      for (idx, txo) in tx.outputs.iter().enumerate() {
        txos.add((tx.txid.0, idx as u32), txo.clone());
      }

      for txi in tx.inputs.iter() {
        txos.del((txi.prev_tx.0, txi.prev_idx));
      }
    }

    if txos.temp_len() >= 1_000_000 {
      let stime = std::time::Instant::now();
      let changes = txos.dump_all()?;
      pbar.println(format!("Dumped in {:?} ~ {:?}", stime.elapsed(), changes));
    }
  }

  txos.dump_all()?;

  pbar.finish();
  Ok(())
}
