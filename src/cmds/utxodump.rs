use std::sync::Arc;

use bcloop::{AddrType, WithError, get_blocks_chan, parse_addr};
use fxhash::FxHashMap as HashMap;
use serde::{Deserialize, Serialize};
use thousands::Separable;

use super::{get_pbar, load_blocks};

#[derive(Debug, Clone, Serialize, Deserialize, Eq, Hash, PartialEq)]
pub struct TxoKey {
  pub txid: [u8; 32],
  pub idx: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TxoVal {
  pub height: u32,
  pub amount: u64,
  pub script: Box<[u8]>,
}

fn csv_append(outfile: &str, data: &HashMap<TxoKey, TxoVal>) -> WithError {
  let is_new = std::fs::metadata(outfile).is_err();

  let wtr = std::fs::OpenOptions::new().append(true).create(true).open(outfile)?;
  let mut wtr = csv::Writer::from_writer(wtr);

  if is_new {
    wtr.serialize(("height", "txid", "idx", "amount", "addr", "script"))?;
  }

  for (key, val) in data.iter() {
    let txid = hex::encode(&key.txid);
    let txidx = key.idx;
    let height = val.height;
    let amount = val.amount;

    let addr = parse_addr(&val.script);
    let script = match addr {
      AddrType::Unknown => hex::encode(&val.script),
      _ => "".to_string(), // skip script for known types to reduce csv size
    };

    let addr = addr.hex();
    wtr.serialize((height, txid, txidx, amount, addr, script))?;
  }

  wtr.flush()?;
  Ok(())
}

pub fn utxodump(blocks_dir: &str, outfile: &str) -> WithError {
  let blocks_dir = std::fs::canonicalize(blocks_dir).expect("Invalid blocks_dir");
  let blocks_dir = blocks_dir.to_str().unwrap().to_string();
  let outfile = std::env::current_dir()?.join(outfile).to_str().unwrap().to_string();

  println!("Loading blocks from: {}", blocks_dir);
  println!("Output file: {}", outfile);

  let blocks_dat = load_blocks(&blocks_dir)?;
  let mut pbar = get_pbar(&blocks_dat);

  let mut min_block = 0 as usize;
  let mut max_block = blocks_dat.len() - 1;
  let max_cap = 1_000_000 * 64;

  while min_block < max_block {
    let lsize = blocks_dat[0..min_block].iter().map(|b| b.block_len as u64).sum::<u64>();
    let rsize = blocks_dat[min_block..=max_block].iter().map(|b| b.block_len as u64).sum::<u64>();
    pbar.set_position(lsize);
    pbar.set_length(lsize + rsize);

    let mut flag = false;
    let mut txi_len = 0;
    let mut tmp_txo: HashMap<TxoKey, TxoVal> = HashMap::default();
    tmp_txo.reserve(max_cap / 2);

    let itime = std::time::Instant::now();
    let chan = get_blocks_chan(Arc::from(&blocks_dat[min_block..=max_block]));

    let mut cycle = 0;
    let mut cur_block = min_block;
    while let Ok((blk, blk_size)) = chan.recv() {
      cur_block = blk.height as usize;
      let msg = format!(
        "{} / {} | Chkpt: {} | {}: {}",
        cur_block.separate_with_commas(),
        max_block.separate_with_commas(),
        min_block.separate_with_commas(),
        if flag { "D" } else { "C" },
        (tmp_txo.len()).separate_with_commas(),
      );
      pbar.set_message(msg.clone());
      pbar.inc(blk_size as u64);
      cycle += 1;

      if !flag {
        let new_len = blk.txs.iter().map(|tx| tx.outputs.len()).sum::<usize>() + tmp_txo.len();
        let cur_cap = tmp_txo.capacity();
        let new_cap = if new_len > cur_cap { cur_cap * 2 } else { cur_cap };
        flag = new_cap > max_cap;

        if flag {
          min_block = blk.height as usize;
        }
      }

      for (i, tx) in blk.txs.iter().enumerate() {
        if !flag {
          for (idx, txo) in tx.outputs.iter().enumerate() {
            // skip if dust, empty script, or OP_RETURN
            if txo.amount < 546 || txo.script_pub.is_empty() || txo.script_pub[0] == 0x6a {
              continue;
            }

            tmp_txo.insert(
              TxoKey { txid: tx.txid, idx: idx as u32 },
              TxoVal { height: blk.height, amount: txo.amount, script: txo.script_pub.clone() },
            );
          }
        }

        // skip coinbase tx
        if i > 0 {
          for txi in tx.inputs.iter() {
            let key = TxoKey { txid: txi.prev_tx, idx: txi.prev_idx };
            if tmp_txo.remove(&key).is_none() && (cur_block > max_block) {
              txi_len += 1;
            }
          }
        }
      }
    }

    if !flag {
      min_block = cur_block + 1;
    }

    pbar.println(format!(
      ">> {cycle:>3} {:>6.1}s {:>8} {:>12} {:>12}",
      itime.elapsed().as_secs_f64(),
      min_block.separate_with_commas(),
      tmp_txo.len().separate_with_commas(),
      txi_len.separate_with_commas()
    ));

    csv_append(&outfile, &tmp_txo)?;
  }

  pbar.finish();

  Ok(())
}
