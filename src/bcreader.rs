// Copyright (c) vladkens | MIT License | https://github.com/vladkens/bcloop
//! Blocks and transactions parsed from their wire format.

use std::io::{Cursor, Result};

use serde::{Deserialize, Serialize};

use crate::sha256d;

// https://en.bitcoin.it/wiki/Protocol_documentation

// MARK: Helpers

#[inline(always)]
fn read_u8(cur: &mut Cursor<Vec<u8>>) -> Result<u8> {
  let mut raw = [0u8; 1];
  std::io::Read::read_exact(cur, &mut raw)?;
  Ok(raw[0])
}

#[inline(always)]
fn read_u16(cur: &mut Cursor<Vec<u8>>) -> Result<u16> {
  let mut raw = [0u8; 2];
  std::io::Read::read_exact(cur, &mut raw)?;
  Ok(u16::from_le_bytes(raw))
}

#[inline(always)]
fn read_u32(cur: &mut Cursor<Vec<u8>>) -> Result<u32> {
  let mut raw = [0u8; 4];
  std::io::Read::read_exact(cur, &mut raw)?;
  Ok(u32::from_le_bytes(raw))
}

#[inline(always)]
fn read_u64(cur: &mut Cursor<Vec<u8>>) -> Result<u64> {
  let mut raw = [0u8; 8];
  std::io::Read::read_exact(cur, &mut raw)?;
  Ok(u64::from_le_bytes(raw))
}

fn read_var(cur: &mut Cursor<Vec<u8>>) -> Result<u64> {
  let pre = read_u8(cur)?;
  Ok(match pre {
    0xFD => read_u16(cur)? as u64,
    0xFE => read_u32(cur)? as u64,
    0xFF => read_u64(cur)? as u64,
    _ => pre as u64,
  })
}

#[inline(always)]
fn read_256(cur: &mut Cursor<Vec<u8>>) -> Result<[u8; 32]> {
  let mut hash = [0u8; 32];
  std::io::Read::read_exact(cur, &mut hash)?;
  hash.reverse(); // big endian to little endian
  Ok(hash)
}

#[inline(always)]
fn read_vec(cur: &mut Cursor<Vec<u8>>, len: u64) -> Result<Box<[u8]>> {
  let mut vec = vec![0; len as usize];
  std::io::Read::read_exact(cur, &mut vec)?;
  assert_eq!(len, vec.len() as u64, "read_vec: {} != {}", len, vec.len());
  Ok(vec.into_boxed_slice())
}

// MARK: TxIn

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TxIn {
  pub prev_tx: [u8; 32],
  pub prev_idx: u32,
  pub script_len: u64,
  pub script_sig: Box<[u8]>,
  pub sequence: u32,
}

impl TxIn {
  pub fn load(cur: &mut Cursor<Vec<u8>>) -> Result<TxIn> {
    let prev_tx = read_256(cur)?;

    let prev_idx = read_u32(cur)?;
    let script_len = read_var(cur)?;
    let script_sig = read_vec(cur, script_len)?;
    let sequence = read_u32(cur)?;
    Ok(TxIn { prev_tx, prev_idx, script_len, script_sig, sequence })
  }
}

// MARK: TxOut

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TxOut {
  pub amount: u64,
  pub script_len: u64,
  pub script_pub: Box<[u8]>,
}

impl TxOut {
  pub fn load(cur: &mut Cursor<Vec<u8>>) -> Result<TxOut> {
    let amount = read_u64(cur)?;
    let script_len = read_var(cur)?;
    let script_pub = read_vec(cur, script_len)?;
    Ok(TxOut { amount, script_len, script_pub })
  }
}

// MARK: Tx

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tx {
  pub txid: [u8; 32], // non blockchain field
  pub segwit: bool,   // non blockchain field
  pub version: u32,
  pub in_count: u64,
  pub inputs: Vec<TxIn>,
  pub out_count: u64,
  pub outputs: Vec<TxOut>,
  pub lock_time: u32,
}

impl Tx {
  pub fn load(cur: &mut Cursor<Vec<u8>>) -> Result<Tx> {
    let pos_beg = cur.position() as usize;
    let version = read_u32(cur)?;

    let mut flags = 0u8;
    let mut in_count = read_var(cur)?;
    if in_count == 0 {
      flags = read_u8(cur)?;
      in_count = read_var(cur)?;
    }

    let mut inputs = Vec::<TxIn>::with_capacity(in_count as usize);
    for _ in 0..in_count {
      inputs.push(TxIn::load(cur)?);
    }

    let out_count = read_var(cur)?;
    let mut outputs = Vec::<TxOut>::with_capacity(out_count as usize);
    for _ in 0..out_count {
      outputs.push(TxOut::load(cur)?);
    }

    let pos_seg = cur.position() as usize;
    let segwit = flags & 1 > 0;

    if segwit {
      for _ in 0..in_count {
        let num_items = read_var(cur)?;
        for _ in 0..num_items {
          let item_len = read_var(cur)?;
          if item_len > 0 {
            let _ = read_vec(cur, item_len)?;
          }
        }
      }
    }

    // https://github.com/litecoin-project/lips/blob/master/lip-0003.mediawiki: Litecoin's HogEx
    // tx has flag 8 and an empty MWEB tx, one 0x00
    if flags & 8 > 0 {
      read_u8(cur)?;
    }

    let lock_time = read_u32(cur)?;
    let pos_end = cur.position() as usize;

    let raw = cur.get_ref();

    let mut txid = if flags > 0 {
      let io_size = pos_seg - pos_beg - 6;
      let mut bin = vec![0u8; 4 + io_size + 4];
      bin[0..4].copy_from_slice(&raw[pos_beg..pos_beg + 4]);
      bin[4..4 + io_size].copy_from_slice(&raw[(pos_beg + 6)..(pos_beg + 6) + io_size]);
      bin[(4 + io_size)..(4 + io_size + 4)].copy_from_slice(&raw[pos_end - 4..pos_end]);
      sha256d(&bin)
    } else {
      let io_size = pos_end - pos_beg;
      let mut bin = vec![0u8; io_size];
      bin.copy_from_slice(&raw[pos_beg..pos_end]);
      sha256d(&bin)
    };

    txid.reverse(); // big endian to little endian

    Ok(Tx { txid, segwit, version, in_count, inputs, out_count, outputs, lock_time })
  }
}

// MARK: Block

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Block {
  pub height: u32,          // non blockchain field
  pub block_hash: [u8; 32], // non blockchain field
  pub version: u32,
  pub prev_block: [u8; 32],
  pub merkle_root: [u8; 32],
  pub timestamp: u32,
  pub bits: u32,
  pub nonce: u32,
  pub tx_count: u64,
  pub txs: Vec<Tx>,
}

impl Block {
  pub fn load(cur: &mut Cursor<Vec<u8>>) -> Result<Block> {
    let version = read_u32(cur)?;
    let prev_block = read_256(cur)?;
    let merkle_root = read_256(cur)?;
    let timestamp = read_u32(cur)?;
    let bits = read_u32(cur)?;
    let nonce = read_u32(cur)?;

    let tx_count = read_var(cur)?;
    let mut txs = Vec::<Tx>::with_capacity(tx_count as usize);
    for _ in 0..tx_count {
      txs.push(Tx::load(cur)?);
    }

    Ok(Block {
      version,
      prev_block,
      merkle_root,
      timestamp,
      bits,
      nonce,
      tx_count,
      txs,
      height: 0,
      block_hash: [0u8; 32],
    })
  }
}

#[cfg(test)]
pub(crate) mod tests {
  use super::*;

  // https://mempool.space/api/block/000000000019d6689c085ae165831e934ff763ae46a2a6c172b3f1b60a8ce26f/raw
  pub const BLOCK0: &str = "0100000000000000000000000000000000000000000000000000000000000000000000003ba3edfd7a7b12b27ac72c3e67768f617fc81bc3888a51323a9fb8aa4b1e5e4a29ab5f49ffff001d1dac2b7c0101000000010000000000000000000000000000000000000000000000000000000000000000ffffffff4d04ffff001d0104455468652054696d65732030332f4a616e2f32303039204368616e63656c6c6f72206f6e206272696e6b206f66207365636f6e64206261696c6f757420666f722062616e6b73ffffffff0100f2052a01000000434104678afdb0fe5548271967f1a67130b7105cd6a828e03909a67962e0ea1f61deb649f6bc3f4cef38c4f35504e51ec112de5c384df7ba0b8d578a4c702b6bf11d5fac00000000";
  pub const BLOCK1: &str = "010000006fe28c0ab6f1b372c1a6a246ae63f74f931e8365e15a089c68d6190000000000982051fd1e4ba744bbbe680e1fee14677ba1a3c3540bf7b1cdb606e857233e0e61bc6649ffff001d01e362990101000000010000000000000000000000000000000000000000000000000000000000000000ffffffff0704ffff001d0104ffffffff0100f2052a0100000043410496b538e853519c726a2c91e61ec11600ae1390813a627c66fb8be7947be63c52da7589379515d4e0a604f8141781e62294721166bf621e73a82cbf2342c858eeac00000000";
  pub const BLOCK2: &str = "010000004860eb18bf1b1620e37e9490fc8a427514416fd75159ab86688e9a8300000000d5fdcc541e25de1c7a5addedf24858b8bb665c9f36ef744ee42c316022c90f9bb0bc6649ffff001d08d2bd610101000000010000000000000000000000000000000000000000000000000000000000000000ffffffff0704ffff001d010bffffffff0100f2052a010000004341047211a824f55b505228e4c3d5194c1fcfaa15a456abdf37f9b9d97a4040afc073dee6c89064984f03385237d92167c13e236446b417ab79a0fcae412ae3316b77ac00000000";
  // https://mempool.space/api/tx/41bbcbed634b86ce645af38dcae0088fa6a2f3bd93d153b02422623a9973b38b/hex
  const SEGWIT_TX: &str = "01000000000101e95c68faca1398a25a53e54b67cc5328d02c20b31d110b09c2f8c2520c59939f0000000000fdffffff018416010000000000225120a17561a701ee7a92505ed3071bc80d31ef461280bdb7f34ecbaa1146bfc73b420140c6c0e11161caaa5f30192d8ecbea10d2c5d02560bce40ae00a5dc13be2f9a87da125ded4b0e89b4eaa5944f23f32d99e1ec02daba0829a5d86b3d0a7f98d488600000000";
  // https://litecoinspace.org/api/tx/e70713653502ad2e5e2002364c8a9de94336b025f4cbc41dc20b4c6f60b4df29/hex
  const HOGEX_TX: &str = "020000000008038b94917c1a6a118dd2c122bc9f82ee14e81daef96c572bb2f917e8316622e4700000000000ffffffff2419f026ad6e77c2318aed43a95603d781f4ebc88baee87b5c2ebbe5112f67110100000000fffffffff7507aa90b4940b5d3e19c2704b6df537b24d3a285ba7afb494bed69b76dccb50100000000ffffffff01792ac853222b0000225820e1f2847aaae35acf8812dd9ccdc15d4024a400308dab8d340cccba0ee07d6f330000000000";

  fn cur(dat: &str) -> Cursor<Vec<u8>> {
    Cursor::new(hex::decode(dat).unwrap())
  }

  #[test]
  fn genesis_block() {
    let blk = Block::load(&mut cur(BLOCK0)).unwrap();
    assert_eq!((blk.prev_block, blk.timestamp, blk.txs.len()), ([0; 32], 1231006505, 1));

    let tx = &blk.txs[0];
    assert_eq!(
      hex::encode(tx.txid),
      "4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b"
    );
    assert_eq!(tx.txid, blk.merkle_root);
    assert_eq!((tx.segwit, tx.inputs.len(), tx.outputs[0].amount), (false, 1, 5_000_000_000));
  }

  #[test]
  fn segwit_tx() {
    let mut cur = cur(SEGWIT_TX);
    let tx = Tx::load(&mut cur).unwrap();
    assert_eq!(cur.position() as usize, cur.get_ref().len());
    assert_eq!(
      hex::encode(tx.txid),
      "41bbcbed634b86ce645af38dcae0088fa6a2f3bd93d153b02422623a9973b38b"
    );
    assert_eq!((tx.segwit, tx.inputs.len(), tx.outputs.len()), (true, 1, 1));
    assert_eq!((tx.outputs[0].amount, tx.outputs[0].script_pub.len()), (71300, 34));
  }

  #[test]
  fn litecoin_hogex_tx() {
    let mut cur = cur(HOGEX_TX);
    let tx = Tx::load(&mut cur).unwrap();
    assert_eq!(cur.position() as usize, cur.get_ref().len());
    assert_eq!(
      hex::encode(tx.txid),
      "e70713653502ad2e5e2002364c8a9de94336b025f4cbc41dc20b4c6f60b4df29"
    );
    assert_eq!((tx.segwit, tx.inputs.len(), tx.outputs.len()), (false, 3, 1));
    assert_eq!((tx.outputs[0].amount, tx.lock_time), (47426434509433, 0));
  }
}
