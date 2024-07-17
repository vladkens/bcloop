use core::task;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::sync::{mpsc, Mutex};
use std::sync::{Arc, Condvar};

use bitcoin_hashes::{sha256d, Hash};
use rayon::prelude::*;

use crate::parser::{decode_block, Block};
use crate::WithError;

#[derive(Debug, Clone)]
pub struct BlockInfo {
  pub file: Arc<String>,
  pub height: u32,
  pub block_hash: [u8; 32],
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

pub fn get_blocks_info(datadir: &str) -> WithError<Arc<Vec<BlockInfo>>> {
  let files = get_dat_files(datadir)?;

  let items = files.into_par_iter().map(|file| -> WithError<Vec<([u8; 32], BlockInfo)>> {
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

      let block_hash = sha256d::Hash::hash(&block_hdr).to_byte_array();
      let prev_block = sha256d::Hash::from_slice(&block_hdr[4..36]).unwrap().to_byte_array();

      let info = BlockInfo { file: file.clone(), height: 0, block_hash, block_pos, block_len };
      blocks.push((prev_block, info));
    }

    Ok(blocks)
  });

  let items = items.map(|x| x.unwrap_or(Vec::new())).flatten().collect::<Vec<_>>();
  let items: HashMap<[u8; 32], BlockInfo> = HashMap::from_iter(items.into_iter());

  let mut height = 0;
  let mut next_hash = [0u8; 32];
  let mut ordered_items = Vec::<BlockInfo>::with_capacity(items.len());

  while let Some(block) = items.get(&next_hash) {
    ordered_items.push(block.clone());
    ordered_items.last_mut().unwrap().height = height;

    height += 1;
    next_hash = block.block_hash;
  }

  let ordered_items = Arc::new(ordered_items);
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

  std::thread::spawn(move || {
    let blocks_info = blocks_info.clone();
    let cur_idx = Arc::new(Mutex::new(0));
    let res_idx = Arc::new((Mutex::new(0), Condvar::new()));

    let mut handles = vec![];
    for _ in 0..cpu_count {
      let blocks_info = blocks_info.clone();
      let cur_idx = cur_idx.clone();
      let res_idx = res_idx.clone();
      let tx = tx.clone();

      let handle = std::thread::spawn(move || loop {
        let mut cur_idx_lock = cur_idx.lock().unwrap();
        let idx = *cur_idx_lock;
        *cur_idx_lock += 1;
        drop(cur_idx_lock);

        if idx >= blocks_info.len() {
          break;
        }

        let info = &blocks_info[idx];
        let block = read_block(info).unwrap();

        let (res_idx_lock, cvar) = &*res_idx;
        let mut start = cvar.wait_while(res_idx_lock.lock().unwrap(), |x| idx != *x).unwrap();

        tx.send((block, info.block_len)).unwrap();
        *start += 1;
        cvar.notify_all();
      });

      handles.push(handle);
    }

    for handle in handles {
      handle.join().unwrap();
    }
  });

  rx
}
