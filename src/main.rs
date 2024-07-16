// use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bcloop::{get_blocks_chan, get_ordered_blocks_info, BlockInfo, WithError};
use hashbrown::{HashMap, HashSet};

type TxoId = ([u8; 32], u32);

fn get_pbar(blocks_info: Arc<Vec<BlockInfo>>) -> indicatif::ProgressBar {
  let size = blocks_info.iter().map(|b| b.block_len as u64).sum();
  let pbar = indicatif::ProgressBar::new(size);
  let pfmt = "{wide_msg} {decimal_bytes} / {decimal_total_bytes} ~ {elapsed} < {eta} ~ {decimal_bytes_per_sec}";
  pbar.set_style(indicatif::ProgressStyle::with_template(pfmt).unwrap());
  pbar.enable_steady_tick(std::time::Duration::from_millis(500));
  pbar
}

fn get_db(filepath: &str) -> WithError<rusqlite::Connection> {
  let db = rusqlite::Connection::open(filepath)?;

  db.execute("PRAGMA journal_mode = WAL;", rusqlite::params![]);
  db.execute("PRAGMA synchronous = NORMAL;", rusqlite::params![]);

  db.execute(
    "CREATE TABLE IF NOT EXISTS txos (
      txid BLOB NOT NULL,
      idx INTEGER NOT NULL,
      amount INTEGER NOT NULL,
      script BLOB NOT NULL,
      PRIMARY KEY (txid, idx)
    ) WITHOUT ROWID;",
    rusqlite::params![],
  );

  Ok(db)
}

fn push_txos(db: &mut rusqlite::Connection, txos: &HashMap<TxoId, bcloop::TxOut>) -> WithError<()> {
  let mut tx = db.transaction()?;
  tx.set_drop_behavior(rusqlite::DropBehavior::Commit);

  let qs = "INSERT INTO txos (txid, idx, amount, script) VALUES (?, ?, ?, ?)";
  let mut stmt = tx.prepare_cached(qs)?;

  for (txo_id, txo) in txos.iter() {
    stmt.execute(rusqlite::params![txo_id.0, txo_id.1, txo.amount, txo.script_pub])?;
  }

  Ok(())
}

fn drop_txos(db: &mut rusqlite::Connection, txis: &HashSet<TxoId>) -> WithError<()> {
  let mut tx = db.transaction()?;
  tx.set_drop_behavior(rusqlite::DropBehavior::Commit);

  let qs = "DELETE FROM txos WHERE txid = ? AND idx = ?";
  let mut stmt = tx.prepare_cached(qs)?;

  for txi in txis.iter() {
    stmt.execute(rusqlite::params![txi.0, txi.1])?;
  }

  Ok(())
}

fn dump(txos: &HashMap<TxoId, bcloop::TxOut>, txis: &HashSet<TxoId>) {}

#[tokio::main]
async fn main() -> WithError<()> {
  let (bc_dir, db_path) = ("/data/volumes/bch/blocks", "/data/bch.db");

  let blocks_info = get_ordered_blocks_info(bc_dir.to_string()).await;
  let blocks_info = Arc::new(blocks_info);

  let mut txos = HashMap::new();
  let mut txis = HashSet::new();
  let pbar = get_pbar(Arc::clone(&blocks_info));

  let mut db = get_db(db_path)?;
  let mut rx = get_blocks_chan(Arc::clone(&blocks_info));

  while let Some(res) = rx.recv().await {
    let (block, block_len) = res;
    pbar.set_message(format!("Block {} / Txo: {}", block.height, txos.len()));
    pbar.inc(block_len);

    for tx in block.txs.iter() {
      for (idx, txo) in tx.outputs.iter().enumerate() {
        txos.insert((tx.txid.0, idx as u32), txo.clone());
      }

      for txi in tx.inputs.iter() {
        let key = (txi.prev_tx.0, txi.prev_idx);
        if txos.contains_key(&key) {
          txos.remove(&(txi.prev_tx.0, txi.prev_idx));
        } else {
          txis.insert((txi.prev_tx.0, txi.prev_idx));
        }
      }
    }

    if txos.len() >= 10_000_000 {
      pbar.set_message(format!("Block {}. Saving...", block.height));
      pbar.tick();

      let stime = std::time::Instant::now();
      push_txos(&mut db, &txos)?;
      drop_txos(&mut db, &txis)?;

      let dtime = stime.elapsed().as_secs_f64();
      pbar.println(format!("Push {} / Drop {} in {:.2}s", txos.len(), txis.len(), dtime));

      txos.clear();
      txis.clear();

      pbar.reset_elapsed();
      pbar.reset_eta();
    }
  }

  pbar.finish();
  Ok(())
}
