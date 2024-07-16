use bitcoin_hashes::{sha256d, Hash};
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Read, Write};

#[derive(Debug, Clone)]
pub struct Hash256(pub [u8; 32]);

impl Hash256 {
  pub fn hex(&self) -> String {
    let mut tmp = self.0.clone();
    // reverse bytes order
    for i in 0..16 {
      (tmp[i], tmp[31 - i]) = (tmp[31 - i], tmp[i])
    }
    hex::encode(tmp)
  }
}

#[derive(Debug, Clone)]
pub struct TxIn {
  pub prev_tx: Hash256,
  pub prev_idx: u32,
  pub script_len: u64,
  pub script_sig: Vec<u8>,
  pub sequence: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TxOut {
  pub amount: u64,
  pub script_len: u64,
  pub script_pub: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Tx {
  pub txid: Hash256, // non blockchain field
  pub segwit: bool,  // non blockchain field
  pub version: u32,
  pub in_count: u64,
  pub inputs: Vec<TxIn>,
  pub out_count: u64,
  pub outputs: Vec<TxOut>,
  pub lock_time: u32,
}

pub struct Block {
  pub height: u32,         // non blockchain field
  pub block_hash: Hash256, // non blockchain field
  pub version: u32,
  pub prev_block: Hash256,
  pub merkle_root: Hash256,
  pub timestamp: u32,
  pub bits: u32,
  pub nonce: u32,
  pub tx_count: u64,
  pub txs: Vec<Tx>,
}

fn read_u8(cur: &mut Cursor<Vec<u8>>) -> u8 {
  let mut raw = [0u8; 1];
  std::io::Read::read_exact(cur, &mut raw).unwrap();
  raw[0]
}

fn read_u16(cur: &mut Cursor<Vec<u8>>) -> u16 {
  let mut raw = [0u8; 2];
  std::io::Read::read_exact(cur, &mut raw).unwrap();
  u16::from_le_bytes(raw)
}

fn read_u32(cur: &mut Cursor<Vec<u8>>) -> u32 {
  let mut raw = [0u8; 4];
  std::io::Read::read_exact(cur, &mut raw).unwrap();
  u32::from_le_bytes(raw)
}

fn read_u64(cur: &mut Cursor<Vec<u8>>) -> u64 {
  let mut raw = [0u8; 8];
  std::io::Read::read_exact(cur, &mut raw).unwrap();
  u64::from_le_bytes(raw)
}

fn read_var(cur: &mut Cursor<Vec<u8>>) -> u64 {
  let pre = read_u8(cur);

  match pre {
    0xFD => read_u16(cur) as u64,
    0xFE => read_u32(cur) as u64,
    0xFF => read_u64(cur),
    _ => pre as u64,
  }
}

fn read_256(cur: &mut Cursor<Vec<u8>>) -> Hash256 {
  let mut hash = [0u8; 32];
  std::io::Read::read_exact(cur, &mut hash).unwrap();
  Hash256(hash)
}

fn read_vec(cur: &mut Cursor<Vec<u8>>, len: u64) -> Vec<u8> {
  let mut vec = vec![0; len as usize];
  std::io::Read::read_exact(cur, &mut vec).unwrap();
  assert_eq!(len, vec.len() as u64, "read_vec: {} != {}", len, vec.len());
  vec
}

fn decode_txi(cur: &mut Cursor<Vec<u8>>) -> TxIn {
  let prev_tx = read_256(cur);
  let prev_idx = read_u32(cur);
  let script_len = read_var(cur);
  let script_sig = read_vec(cur, script_len);
  let sequence = read_u32(cur);
  TxIn { prev_tx, prev_idx, script_len, script_sig, sequence }
}

fn decode_txo(cur: &mut Cursor<Vec<u8>>) -> TxOut {
  let amount = read_u64(cur);
  let script_len = read_var(cur);
  let script_pub = read_vec(cur, script_len);
  TxOut { amount, script_len, script_pub }
}

fn decode_tx(cur: &mut Cursor<Vec<u8>>) -> Tx {
  let pos_beg = cur.position() as usize;
  let version = read_u32(cur);

  let mut segwit = false;
  let mut in_count = read_var(cur);
  if in_count == 0 {
    segwit = true;
    read_u8(cur); // skip flag
    in_count = read_var(cur);
  }

  let mut inputs = Vec::<TxIn>::with_capacity(in_count as usize);
  for _ in 0..in_count {
    let txi = decode_txi(cur);
    inputs.push(txi);
  }

  let out_count = read_var(cur);
  let mut outputs = Vec::<TxOut>::with_capacity(out_count as usize);
  for _ in 0..out_count {
    let txo = decode_txo(cur);
    outputs.push(txo);
  }

  let pos_seg = cur.position() as usize;
  if segwit {
    for _ in 0..in_count {
      let num_items = read_var(cur);
      for _ in 0..num_items {
        let item_len = read_var(cur);
        if item_len > 0 {
          let _ = read_vec(cur, item_len);
        }
      }
    }
  }

  let lock_time = read_u32(cur);
  let pos_end = cur.position() as usize;

  let txid;
  let raw = cur.get_ref();

  if segwit {
    let io_size = pos_seg - pos_beg - 6;
    let mut bin = vec![0u8; 4 + io_size + 4];
    bin[0..4].copy_from_slice(&raw[pos_beg..pos_beg + 4]);
    bin[4..4 + io_size].copy_from_slice(&raw[(pos_beg + 6)..(pos_beg + 6) + io_size]);
    bin[(4 + io_size)..(4 + io_size + 4)].copy_from_slice(&raw[pos_end - 4..pos_end]);
    txid = Hash256(sha256d::Hash::hash(&bin).to_byte_array());
  } else {
    let io_size = pos_end - pos_beg;
    let mut bin = vec![0u8; io_size];
    bin.copy_from_slice(&raw[pos_beg..pos_end]);
    txid = Hash256(sha256d::Hash::hash(&bin).to_byte_array());
  }

  Tx { txid, segwit, version, in_count, inputs, out_count, outputs, lock_time }
}

pub fn decode_block(cur: &mut Cursor<Vec<u8>>) -> Block {
  let version = read_u32(cur);
  let prev_block = read_256(cur);
  let merkle_root = read_256(cur);
  let timestamp = read_u32(cur);
  let bits = read_u32(cur);
  let nonce = read_u32(cur);

  let tx_count = read_var(cur);
  let mut txs = Vec::<Tx>::with_capacity(tx_count as usize);
  for _ in 0..tx_count {
    let tx = decode_tx(cur);
    txs.push(tx);
  }

  Block {
    version,
    prev_block,
    merkle_root,
    timestamp,
    bits,
    nonce,
    tx_count,
    txs,
    height: 0,
    block_hash: Hash256([0u8; 32]),
  }
}
