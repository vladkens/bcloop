use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::sync::{Arc, Condvar, Mutex, mpsc};

use rayon::prelude::*;

use crate::parser::{Block, decode_block};
use crate::{WithError, sha256d};

#[derive(Debug, Clone)]
pub struct BlockInfo {
  pub file: Arc<String>,
  pub height: u32,
  pub block_hash: [u8; 32],
  pub prev_block: [u8; 32],
  pub block_pos: u64,
  pub block_len: u32,
}

fn read_u32(buf: &mut BufReader<std::fs::File>) -> WithError<u32> {
  let mut bytes = [0u8; 4];
  buf.read_exact(&mut bytes)?;
  Ok(u32::from_le_bytes(bytes))
}

fn get_dat_files(datadir: &str) -> WithError<Vec<String>> {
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

fn tx_from_hex(s: &str) -> WithError<[u8; 32]> {
  Ok(hex::decode(s)?.as_slice().try_into()?)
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

pub fn get_blocks_info(datadir: &str) -> WithError<Vec<BlockInfo>> {
  let files = get_dat_files(datadir)?;

  let items = files.into_par_iter().map(|file| -> WithError<Vec<BlockInfo>> {
    const HEADER_SIZE: usize = 4 + 4 + 80; // magic + block_len + block_hdr
    let mut buf = BufReader::with_capacity(HEADER_SIZE, std::fs::File::open(&file)?);
    let mut pos: u64 = 0;

    let file = Arc::new(file);
    let mut blocks = Vec::new();

    loop {
      buf.seek(SeekFrom::Start(pos))?;
      buf.consume(HEADER_SIZE);
      // buf.fill_buf()?;

      let magic = match read_u32(&mut buf) {
        Ok(m) => m,
        Err(_) => break, // EOF
      };

      let block_len = match read_u32(&mut buf) {
        Ok(l) => l,
        Err(_) => break, // EOF
      };

      if magic == 0 || block_len == 0 {
        break; // block reserved, but not loaded yet
      }

      let block_pos = pos + 4 + 4;
      let mut block_hdr = [0u8; 80];
      buf.read_exact(&mut block_hdr)?;

      pos = block_pos + block_len as u64;

      let mut block_hash = sha256d(&block_hdr);
      let mut prev_block: [u8; 32] = block_hdr[4..36].try_into()?;

      // big endian to little endian
      block_hash.reverse();
      prev_block.reverse();

      blocks.push(BlockInfo {
        file: file.clone(),
        height: 0,
        block_hash,
        block_pos,
        block_len,
        prev_block,
      });
    }

    Ok(blocks)
  });

  let items = items.map(|x| x.unwrap_or_default()).flatten().collect::<Vec<_>>();
  let items = items.iter().fold(HashMap::new(), |mut map, (block)| {
    map.entry(block.prev_block).or_insert_with(Vec::new).push(block.clone());
    map
  });

  let prev_hash = [0u8; 32]; // genesis block hash
  let ordered_items = get_ordered_chain(&items, &prev_hash, 0);

  // verify
  let mut prev_hash = prev_hash;
  let mut cur_height = 0;
  for block in &ordered_items {
    let a = hex::encode(prev_hash);
    let b = hex::encode(block.prev_block);
    assert_eq!(cur_height, block.height, "cur_height mismatch at {}", cur_height);
    assert_eq!(a, b, "prev_hash mismatch at {}", cur_height);
    prev_hash = block.block_hash.clone();
    cur_height += 1;
    // println!("{:6} {}", block.height, hex::encode(block.block_hash));
  }

  Ok(ordered_items)
}

fn read_block(info: &BlockInfo) -> WithError<Block> {
  let mut data = Vec::with_capacity(info.block_len as usize);
  let mut file = std::fs::File::open(info.file.as_ref())?;

  file.seek(SeekFrom::Start(info.block_pos))?;
  let bytes_read = file.take(info.block_len as u64).read_to_end(&mut data)?;

  assert_eq!(
    bytes_read, info.block_len as usize,
    "{} != {} at block {}",
    bytes_read, info.block_len, info.height,
  );

  let mut cur = std::io::Cursor::new(data);
  let mut block = decode_block(&mut cur);

  block.height = info.height;
  block.block_hash = info.block_hash; // todo: no clone?
  Ok(block)
}

pub fn get_blocks_chan(blocks_info: Arc<Vec<BlockInfo>>) -> mpsc::Receiver<(Block, u32)> {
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

        let info = &blocks_info[idx];
        let block = read_block(info).unwrap();
        let block = match read_block(info) {
          Ok(b) => b,
          Err(e) => {
            eprintln!("Error reading block #{} from {}: {}", info.height, info.file, e);
            panic!("Error reading block {}", info.height);
          }
        };

        let (res_idx_lock, cvar) = &*res_idx;
        let mut start = cvar.wait_while(res_idx_lock.lock().unwrap(), |x| idx != *x).unwrap();

        tx.send((block, info.block_len)).expect("Failed to send block");
        *start += 1;
        cvar.notify_all();
      }
    });
  }

  rx
}
