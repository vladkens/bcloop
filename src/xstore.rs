use std::io::{BufReader, BufWriter};

use hashbrown::{HashMap, HashSet};
use rayon::prelude::*;

use crate::{parser::TxOut, WithError};

pub type TxoId = ([u8; 32], u32);

pub struct XStore {
  txo_buckets: Vec<HashMap<TxoId, TxOut>>,
  txi_buckets: Vec<HashSet<TxoId>>,
  bkt_bits: u8,
}

impl XStore {
  pub fn new() -> Self {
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

  pub fn add(&mut self, txo_id: TxoId, txo: TxOut) {
    let idx = (txo_id.0[0] as usize) >> (8 - self.bkt_bits);
    self.txo_buckets[idx].insert(txo_id, txo);
  }

  pub fn del(&mut self, txo_id: TxoId) {
    let idx = (txo_id.0[0] as usize) >> (8 - self.bkt_bits);
    if (self.txo_buckets[idx].contains_key(&txo_id)) {
      self.txo_buckets[idx].remove(&txo_id);
    } else {
      self.txi_buckets[idx].insert(txo_id);
    }
  }

  pub fn temp_len(&self) -> usize {
    self.txo_buckets.iter().map(|b| b.len()).sum()
  }

  pub fn dump_all(&mut self) -> WithError<Vec<i32>> {
    let items = (0..self.txo_buckets.len())
      .into_iter()
      .map(|idx| {
        let txo_bucket = std::mem::replace(&mut self.txo_buckets[idx], HashMap::new());
        let txi_bucket = std::mem::replace(&mut self.txi_buckets[idx], HashSet::new());
        (idx, txo_bucket, txi_bucket)
      })
      .collect::<Vec<_>>();

    let items = items.into_iter();
    // let items = items.into_par_iter();
    let items = items.map(|(idx, txos, txis)| -> WithError<i32> {
      let tmp_file = format!("/tmp/bcloop{:03}.tmp", idx);

      let mut tmp_dict: HashMap<TxoId, TxOut> = match std::fs::File::open(&tmp_file) {
        Ok(f) => bincode::deserialize_from(BufReader::new(f))?,
        Err(_) => HashMap::new(),
      };

      let was_size = tmp_dict.len();
      tmp_dict.extend(txos.into_iter());

      for txo_id in txis.iter() {
        tmp_dict.remove(txo_id);
      }

      let wtr = BufWriter::new(std::fs::File::create(&tmp_file)?);
      bincode::serialize_into(wtr, &tmp_dict)?;

      let now_size = tmp_dict.len();
      let size_diff = now_size as i32 - was_size as i32;
      Ok(size_diff)
    });

    let items = items.collect::<Vec<_>>();
    let items = items.into_iter().map(|rs| rs.unwrap_or(0)).collect::<Vec<_>>();

    Ok(items)
  }
}
