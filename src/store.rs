use bcloop::WithError;
use fxhash::{FxHashMap as HashMap, FxHashSet as HashSet};
use rusty_leveldb::{CompressorId, DB, Options, WriteBatch};
use serde::{Deserialize, Serialize};
use size_of::SizeOf;
use thousands::Separable;

const LAST_BLOCK_KEY: &[u8] = b"last_block";

#[derive(Debug, Clone, Serialize, Deserialize, SizeOf, Eq, Hash, PartialEq)]
pub struct TxoKey {
  pub txid: [u8; 32],
  pub idx: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, SizeOf)]
pub struct TxoVal {
  pub height: u32,
  pub amount: u64,
  pub script: Box<[u8]>,
}

pub struct Store {
  db: DB,
  txo: HashMap<TxoKey, TxoVal>,
  txi: HashSet<TxoKey>,
  checkpoint: u32, // checkpoint height
  mem_lim: usize,  // approx mem limit
  txo_mem: usize,  // size of txo in memory
  txi_mem: usize,  // size of txi in memory
}

impl Store {
  pub fn open(db_path: &str, mem_lim: usize) -> WithError<Self> {
    let mut db = DB::open(
      db_path,
      Options {
        create_if_missing: true,
        paranoid_checks: true,
        reuse_logs: false,
        reuse_manifest: false,
        max_open_files: 256,
        ..Default::default()
      },
    )?;

    let checkpoint =
      db.get(LAST_BLOCK_KEY).and_then(|v| bincode::deserialize::<u32>(&v).ok()).unwrap_or(0);

    Ok(Store {
      db,
      txo: HashMap::default(),
      txi: HashSet::default(),
      checkpoint,
      mem_lim,
      txo_mem: 0,
      txi_mem: 0,
    })
  }

  pub fn can_take(&self, new_txo: usize, new_txi: usize) -> bool {
    // try to estimate in-memory store size before inserting new items
    // if predicted size is larger than mem_lim then dump to disk may be needed
    let txo_size = self.txo_mem as f64 / self.txo.len() as f64 * 1.2; // + overhead
    let txi_size = self.txi_mem as f64 / self.txi.len() as f64 * 1.1;

    let txo_cap = self.txo.capacity();
    let txo_cap = if self.txo.len() + new_txo > txo_cap { txo_cap * 2 } else { txo_cap };

    let txi_cap = self.txi.capacity();
    let txi_cap = if self.txi.len() + new_txo > txi_cap { txi_cap * 2 } else { txi_cap };

    let new_size = txo_cap as f64 * txo_size + txi_cap as f64 * txi_size;
    new_size < self.mem_lim as f64
  }

  pub fn add(&mut self, key: TxoKey, val: TxoVal) {
    self.txo_mem += key.size_of().total_bytes() + val.size_of().total_bytes();
    self.txo.insert(key, val);
  }

  pub fn del(&mut self, key: TxoKey) {
    if let Some(val) = self.txo.remove(&key) {
      self.txo_mem -= key.size_of().total_bytes() + val.size_of().total_bytes();
    } else {
      self.txi_mem += key.size_of().total_bytes();
      self.txi.insert(key);
    }
  }

  pub fn dump(&mut self, pbar: &indicatif::ProgressBar) -> WithError<()> {
    const BATCH_SIZE: usize = 250_000;
    let mut new_height = self.checkpoint;
    let mut wb = WriteBatch::default();

    let mut itime = std::time::Instant::now();
    let mut log = |s: String| {
      let elapsed = itime.elapsed();
      itime = std::time::Instant::now();
      pbar.println(format!("!! {s} ~ {:.1}s", elapsed.as_secs_f64()));
    };

    for (idx, key) in self.txi.drain().enumerate() {
      let key = bincode::serialize(&key)?;
      wb.delete(&key);

      if idx % BATCH_SIZE == 0 && idx > 0 {
        log(format!("TXI batch: {}", idx.separate_with_commas()));
        self.db.write(wb, true)?;
        wb = WriteBatch::default();
      }
    }

    self.db.write(wb, true)?;
    log(format!("TXI batch done"));
    self.txi.shrink_to_fit();
    wb = WriteBatch::default();

    for (idx, (key, val)) in self.txo.drain().enumerate() {
      new_height = new_height.max(val.height);
      let key = bincode::serialize(&key)?;
      let val = bincode::serialize(&val)?;
      wb.put(&key, &val);

      if idx % BATCH_SIZE == 0 && idx > 0 {
        self.db.write(wb, true)?;
        log(format!("TXO batch: {}", idx.separate_with_commas()));
        wb = WriteBatch::default();
      }
    }

    self.db.write(wb, true)?;
    log(format!("TXO batch done"));
    self.txo.shrink_to_fit();

    self.db.put(LAST_BLOCK_KEY, &bincode::serialize(&new_height)?)?;
    self.db.flush()?;
    log(format!("DB flushed"));

    self.checkpoint = new_height;
    self.txo_mem = 0;
    self.txi_mem = 0;

    Ok(())
  }

  pub fn last_checkpoint(&self) -> u32 {
    self.checkpoint
  }

  pub fn pending_txo(&self) -> usize {
    self.txo.len()
  }

  pub fn pending_txi(&self) -> usize {
    self.txi.len()
  }
}

impl Drop for Store {
  fn drop(&mut self) {
    self.db.close().unwrap();
  }
}
