// Copyright (c) vladkens | MIT License | https://github.com/vladkens/bcloop
//! Finds the blocks in a node's blk*.dat files, orders the best chain and reads it on many threads.

use std::collections::HashMap;
use std::io::{BufReader, ErrorKind, Read, Result, Seek, SeekFrom};
use std::sync::{Arc, Condvar, Mutex, mpsc};

use rayon::prelude::*;

use crate::{Block, sha256d};

// MARK: BlockInfo

#[derive(Debug, Clone)]
pub struct BlockInfo {
  pub file: String,
  pub height: u32,
  pub block_hash: [u8; 32],
  pub prev_block: [u8; 32],
  pub block_pos: u64,
  pub block_len: u32,
  pub xor: [u8; 8],
}

impl BlockInfo {
  pub fn read_raw(&self) -> Result<Vec<u8>> {
    let mut data = Vec::with_capacity(self.block_len as usize);
    let mut file = std::fs::File::open(&self.file)?;

    file.seek(SeekFrom::Start(self.block_pos))?;
    let bytes_read = file.take(self.block_len as u64).read_to_end(&mut data)?;

    if bytes_read != self.block_len as usize {
      return Err(std::io::Error::new(
        std::io::ErrorKind::UnexpectedEof,
        format!("{} != {} at block {} ({})", bytes_read, self.block_len, self.height, self.file),
      ));
    }

    unxor(&mut data, self.block_pos, &self.xor);
    Ok(data)
  }

  pub fn read(&self) -> Result<Block> {
    let dat = self.read_raw()?;
    let mut cur = std::io::Cursor::new(dat);
    let mut block = Block::load(&mut cur).map_err(|e| {
      std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        format!("Error decoding block {} ({}): {}", self.height, self.file, e),
      )
    })?;

    block.height = self.height;
    block.block_hash = self.block_hash;
    Ok(block)
  }
}

// Helper functions

/// Undoes the obfuscation of blk*.dat files by Bitcoin Core 28+: the byte at file offset `pos`
/// is XORed with `xor[pos % 8]`.
fn unxor(buf: &mut [u8], pos: u64, xor: &[u8; 8]) {
  for (i, x) in buf.iter_mut().enumerate() {
    *x ^= xor[((pos + i as u64) % 8) as usize];
  }
}

/// The key from `xor.dat` next to the blk files; zeros for nodes before Bitcoin Core 28.
fn read_xor(datadir: &str) -> Result<[u8; 8]> {
  match std::fs::read(std::path::Path::new(datadir).join("xor.dat")) {
    Ok(x) => x.try_into().map_err(|_| std::io::Error::other("xor.dat is not 8 bytes")),
    Err(e) if e.kind() == ErrorKind::NotFound => Ok([0; 8]),
    Err(e) => Err(e),
  }
}

fn get_dat_files(datadir: &str) -> Result<Vec<String>> {
  let mut files: Vec<String> = Vec::new();
  for file in std::fs::read_dir(datadir)?.filter_map(Result::ok) {
    let path = file.path();
    let name = path.file_name().unwrap().to_str().unwrap();
    if name.starts_with("blk") && name.ends_with(".dat") {
      files.push(path.to_str().unwrap().to_string());
    }
  }

  files.sort();
  Ok(files)
}

fn get_ordered_chain(
  items: &HashMap<[u8; 32], Vec<BlockInfo>>,
  prev_hash: &[u8; 32],
  cur_height: u32,
) -> Vec<BlockInfo> {
  let mut chain = Vec::new();
  let mut prev_hash = *prev_hash;
  let mut cur_height = cur_height;

  while let Some(blocks) = items.get(&prev_hash) {
    match blocks.len() {
      0 => break,
      1 => {
        let mut block = blocks[0].clone();
        block.height = cur_height;
        chain.push(block);
      }
      _ => {
        // two or more blocks with the same hash, only longest chain is valid
        // when we found longest chain, we can join it with the current chain
        let mut longest_chain = Vec::new();
        for block in blocks {
          let mut block = block.clone();
          block.height = cur_height;

          let mut tmp_chain = get_ordered_chain(items, &block.block_hash, cur_height + 1);
          tmp_chain.insert(0, block);

          if tmp_chain.len() > longest_chain.len() {
            longest_chain = tmp_chain;
          }
        }

        chain.extend(longest_chain);
      }
    }

    prev_hash = chain.last().unwrap().block_hash;
    cur_height = chain.last().unwrap().height + 1;
  }

  chain
}

pub fn parse_dat_file(filepath: &str, xor: &[u8; 8]) -> Result<Vec<BlockInfo>> {
  const HEADER_SIZE: usize = 4 + 4 + 80; // magic + block_len + block_hdr
  let mut blocks = Vec::new();

  let mut buf = BufReader::with_capacity(HEADER_SIZE, std::fs::File::open(filepath)?);
  let mut pos: u64 = 0;

  loop {
    buf.seek(SeekFrom::Start(pos))?;

    let mut head = [0u8; 8];
    if buf.read_exact(&mut head).is_err() {
      break; // EOF
    }

    // block reserved, but not loaded yet: zeros on disk, not obfuscated
    if head == [0; 8] {
      break;
    }

    unxor(&mut head, pos, xor);
    let block_len = u32::from_le_bytes(head[4..8].try_into().expect("4 bytes"));
    let block_pos = pos + 4 + 4;
    let mut block_hdr = [0u8; 80];
    buf.read_exact(&mut block_hdr)?;
    unxor(&mut block_hdr, block_pos, xor);

    pos = block_pos + block_len as u64;

    let mut block_hash = sha256d(&block_hdr);
    let mut prev_block: [u8; 32] = block_hdr[4..36].try_into().map_err(|e| {
      std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        format!("Failed to convert prev_block slice to array: {}", e),
      )
    })?;

    // big endian to little endian
    block_hash.reverse();
    prev_block.reverse();

    blocks.push(BlockInfo {
      file: filepath.to_string(),
      height: 0,
      block_hash,
      block_pos,
      block_len,
      prev_block,
      xor: *xor,
    });
  }

  Ok(blocks)
}

// BcWalker

pub struct BcWalker {
  blocks: Vec<BlockInfo>,
}

impl BcWalker {
  pub fn from_dir(datadir: &str) -> Result<BcWalker> {
    let files = get_dat_files(datadir)?;
    let xor = read_xor(datadir)?;

    let items = files.into_par_iter().map(|file| parse_dat_file(&file, &xor));
    let items = items.map(|x| x.unwrap_or_default()).flatten().collect::<Vec<_>>();
    let items = items.iter().fold(HashMap::new(), |mut map, block| {
      map.entry(block.prev_block).or_insert_with(Vec::new).push(block.clone());
      map
    });

    let prev_hash = [0u8; 32]; // genesis block hash
    let ordered_blocks = get_ordered_chain(&items, &prev_hash, 0);

    // verify
    let mut prev_hash = prev_hash;
    for (cur_height, block) in ordered_blocks.iter().enumerate() {
      let cur_height = cur_height as u32;
      let a = hex::encode(prev_hash);
      let b = hex::encode(block.prev_block);
      assert_eq!(cur_height, block.height, "cur_height mismatch at {}", cur_height);
      assert_eq!(a, b, "prev_hash mismatch at {}", cur_height);
      prev_hash = block.block_hash;
      // println!("{:6} {}", block.height, hex::encode(block.block_hash));
    }

    Ok(BcWalker { blocks: ordered_blocks })
  }

  pub fn blocks_count(&self) -> usize {
    self.blocks.len()
  }

  pub fn bc_size(&self) -> u64 {
    self.blocks.iter().map(|b| b.block_len as u64).sum()
  }

  pub fn bc_size_at(&self, min_block: usize, max_block: usize) -> u64 {
    let max_block = max_block.min(self.blocks.len() - 1);
    self.blocks[min_block..=max_block].iter().map(|b| b.block_len as u64).sum::<u64>()
  }

  pub fn get_chan(&self) -> mpsc::Receiver<(Block, u32)> {
    self.get_chan_at(0, self.blocks.len() - 1)
  }

  pub fn get_chan_at(&self, min_block: usize, max_block: usize) -> mpsc::Receiver<(Block, u32)> {
    let blocks_info: Arc<[BlockInfo]> = Arc::from(&self.blocks[min_block..=max_block]);

    let cpu_count = std::thread::available_parallelism().unwrap().get() * 2;
    let (tx, rx) = mpsc::sync_channel(cpu_count);

    let cur_idx = Arc::new(Mutex::new(0));
    let res_idx = Arc::new((Mutex::new(0), Condvar::new()));

    for _ in 0..cpu_count {
      let blocks_info = blocks_info.clone();
      let cur_idx = cur_idx.clone();
      let res_idx = res_idx.clone();
      let tx = tx.clone();

      std::thread::spawn(move || {
        loop {
          let mut cur_idx_lock = cur_idx.lock().unwrap();
          let idx = *cur_idx_lock;
          *cur_idx_lock += 1;
          drop(cur_idx_lock);

          if idx >= blocks_info.len() {
            break;
          }

          let block_info = &blocks_info[idx];
          let block = block_info.read().unwrap_or_else(|e| {
            panic!("Error reading block {} from {}: {}", block_info.height, block_info.file, e);
          });

          let (res_idx_lock, cvar) = &*res_idx;
          let mut start = cvar.wait_while(res_idx_lock.lock().unwrap(), |x| idx != *x).unwrap();

          tx.send((block, block_info.block_len)).expect("Failed to send block");
          *start += 1;
          cvar.notify_all();
        }
      });
    }

    rx
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::bcreader::tests::{BLOCK0, BLOCK1, BLOCK2};

  #[test]
  fn walk_dir() {
    let want = [
      "000000000019d6689c085ae165831e934ff763ae46a2a6c172b3f1b60a8ce26f",
      "00000000839a8e6886ab5951d76f411475428afc90947ee320161bbf18eb6048",
      "000000006a625f06636b8bb6ac7b960a8d03705d1ace08b1a19da3fdcc99ddbd",
    ];

    // a node downloads blocks out of order, and since Bitcoin Core 28 obfuscates the files
    for xor in [[0; 8], [0x81, 0x02, 0x33, 0x44, 0x55, 0x66, 0x77, 0xf8]] {
      let dir = std::env::temp_dir().join(format!("bcloop-walk-{}-{}", xor[0], std::process::id()));
      std::fs::create_dir_all(&dir).unwrap();
      std::fs::write(dir.join("xor.dat"), xor).unwrap();

      let mut dat = Vec::new();
      for blk in [BLOCK2, BLOCK0, BLOCK1] {
        let blk = hex::decode(blk).unwrap();
        dat.extend(0xd9b4bef9u32.to_le_bytes());
        dat.extend((blk.len() as u32).to_le_bytes());
        dat.extend(blk);
      }

      // preallocated space is zeros, not obfuscated
      unxor(&mut dat, 0, &xor);
      dat.extend([0; 300]);
      std::fs::write(dir.join("blk00000.dat"), dat).unwrap();

      let walker = BcWalker::from_dir(dir.to_str().unwrap()).unwrap();
      let got: Vec<_> =
        walker.get_chan().iter().map(|(x, _)| (x.height, hex::encode(x.block_hash))).collect();
      std::fs::remove_dir_all(&dir).unwrap();

      let want: Vec<_> = want.iter().enumerate().map(|(i, x)| (i as u32, x.to_string())).collect();
      assert_eq!(got, want);
    }
  }
}
