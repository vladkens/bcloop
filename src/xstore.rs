use std::io::{BufReader, BufWriter};

use bitcoin_hashes::hex::parse;
use hashbrown::{HashMap, HashSet};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use thousands::Separable;

use crate::{parse_addr, parser::hex_256, AddrType, WithError};

pub type TxoId = ([u8; 32], u32);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TxoObj {
  pub height: u32,
  pub amount: u64,
  pub script: Vec<u8>,
}

pub struct XStore {
  txo_buckets: Vec<HashMap<TxoId, TxoObj>>,
  txi_buckets: Vec<HashSet<TxoId>>,
  bkt_bits: u8,
  temp_dir: String,
  height_file: String,
  height_last: u32,
}

impl XStore {
  pub fn new(temp_dir: &str) -> Self {
    let bkt_bits = 3 as u8; // 2^3 = 8
    let capacity = 2usize.pow(bkt_bits as u32);

    let mut txo_buckets = Vec::with_capacity(capacity);
    let mut txi_buckets = Vec::with_capacity(capacity);

    for _ in 0..capacity {
      txo_buckets.push(HashMap::new());
      txi_buckets.push(HashSet::new());
    }

    let temp_dir = temp_dir.to_string();
    if !std::path::Path::new(&temp_dir).exists() {
      std::fs::create_dir_all(&temp_dir).unwrap();
    }

    let height_file = format!("{}/txo-height", temp_dir);
    let height_last = match std::fs::read_to_string(&height_file) {
      Ok(f) => f.trim().parse::<u32>().unwrap(),
      Err(_) => 0,
    };

    XStore { txo_buckets, txi_buckets, bkt_bits, temp_dir, height_file, height_last }
  }

  pub fn add(&mut self, txo_id: TxoId, txo: TxoObj) {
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

  pub fn pending_len(&self) -> usize {
    self.txo_buckets.iter().map(|x| x.len()).sum()
  }

  pub fn get_last_height(&self) -> u32 {
    self.height_last
  }

  fn get_temp_dict(&self, idx: usize) -> (String, HashMap<TxoId, TxoObj>) {
    let tmp_file = format!("{}/txo{:03}.bin", self.temp_dir, idx);
    let tmp_dict = match std::fs::File::open(&tmp_file) {
      Ok(f) => bincode::deserialize_from(BufReader::new(f)).unwrap(),
      Err(_) => HashMap::new(),
    };
    (tmp_file, tmp_dict)
  }

  fn dump_all_internal(&mut self) -> WithError<(u32, i64)> {
    let items = (0..self.txo_buckets.len())
      .into_iter()
      .map(|idx| {
        let txo_bucket = std::mem::replace(&mut self.txo_buckets[idx], HashMap::new());
        let txi_bucket = std::mem::replace(&mut self.txi_buckets[idx], HashSet::new());
        (idx, txo_bucket, txi_bucket)
      })
      .collect::<Vec<_>>();

    // let items = items.into_iter();
    let items = items.into_par_iter();
    let items = items.map(|(idx, txos, txis)| -> WithError<(u32, i64)> {
      let (tmp_file, mut tmp_dict) = self.get_temp_dict(idx);

      let was_size = tmp_dict.len();
      tmp_dict.extend(txos.into_iter());

      for txo_id in txis.iter() {
        tmp_dict.remove(txo_id);
      }

      let wtr = BufWriter::new(std::fs::File::create(&tmp_file)?);
      bincode::serialize_into(wtr, &tmp_dict)?;

      let max_height = tmp_dict.values().map(|x| x.height).max().unwrap_or(0);
      let size_diff = tmp_dict.len() as i64 - was_size as i64;
      Ok((max_height, size_diff))
    });

    let items = items.collect::<Vec<_>>();
    let max_height = items.iter().map(|rs| rs.as_ref().unwrap().0).max().unwrap_or(0);
    let size_diff = items.iter().map(|rs| rs.as_ref().unwrap().1).sum();

    Ok((max_height, size_diff))
  }

  pub fn dump_all(&mut self) -> WithError<(f64, i64)> {
    let pending_txo: usize = self.txo_buckets.iter().map(|x| x.len()).sum();
    let pending_txi: usize = self.txi_buckets.iter().map(|x| x.len()).sum();
    if pending_txo == 0 && pending_txi == 0 {
      return Ok((0.0, 0));
    }

    let stime = std::time::Instant::now();
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build()?;
    let (max_height, size_diff) = pool.install(|| self.dump_all_internal())?;

    self.height_last = max_height;
    std::fs::write(&self.height_file, self.height_last.to_string())?;

    Ok((stime.elapsed().as_secs_f64(), size_diff))
  }

  pub fn dump_to_csv(&self, csv_file: &str) -> WithError<()> {
    let mut wtr = csv::Writer::from_path(csv_file)?;
    wtr.serialize(("height", "txid", "idx", "amount", "addr", "script"))?;

    for idx in 0..self.txo_buckets.len() {
      let (_, txos) = self.get_temp_dict(idx);
      for (txo_id, txo) in txos.iter() {
        let txid = hex_256(&txo_id.0);
        let txidx = txo_id.1;
        let height = txo.height;
        let amount = txo.amount;

        let addr = parse_addr(&txo.script);
        let script = match addr {
          AddrType::Unknown => hex::encode(&txo.script),
          _ => "".to_string(), // skip script for known types to reduce csv size
        };

        let addr = addr.hex();
        wtr.serialize((height, txo_id, idx, amount, addr, script))?;
      }
    }

    wtr.flush()?;
    Ok(())
  }
}
