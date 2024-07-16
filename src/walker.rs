use bitcoin_hashes::{sha256d, Hash};
use futures::stream::{FuturesOrdered, FuturesUnordered};
use futures::StreamExt;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncSeekExt};
use tokio::sync::{Mutex, Semaphore};

use crate::parser::{decode_block, Block, Hash256};

const ASYNC_MAX_FILES: usize = 32;

type JobRes = (Block, u64);

#[derive(Debug, Clone)]
pub struct BlockInfo {
  pub file: String,
  pub height: u32,
  pub block_hash: [u8; 32],
  pub block_pos: u64,
  pub block_len: u32,
}

fn get_dat_files(datadir: String) -> Vec<String> {
  let mut files: Vec<String> = Vec::new();
  for file in std::fs::read_dir(datadir).unwrap().filter_map(Result::ok) {
    let path = file.path();
    let name = path.file_name().unwrap().to_str().unwrap();
    if name.starts_with("blk") && name.ends_with(".dat") {
      files.push(path.to_str().unwrap().to_string());
    }
  }

  files.sort();
  files
}

pub async fn get_ordered_blocks_info(datadir: String) -> Vec<BlockInfo> {
  let mut futures = FuturesUnordered::new();
  let blocks = Arc::new(Mutex::new(HashMap::<[u8; 32], BlockInfo>::new()));
  let lock = Arc::new(Semaphore::new(ASYNC_MAX_FILES));

  let files = get_dat_files(datadir);
  for filepath in files {
    let blocks = blocks.clone();
    let lock = lock.clone();

    futures.push(tokio::spawn(async move {
      let _permit = lock.acquire().await.unwrap();

      const INFO_SIZE: u64 = 4 + 4 + 80; // magic + block_len + block_hdr
      let file = tokio::fs::File::open(filepath.clone()).await.unwrap();
      let mut buf = tokio::io::BufReader::with_capacity(INFO_SIZE as usize, file);
      let mut pos: u64 = 0;

      loop {
        buf.seek(tokio::io::SeekFrom::Start(pos)).await.unwrap();
        buf.fill_buf().await.unwrap();

        let magic = match buf.read_u32_le().await {
          Ok(m) => m,
          Err(_) => break, // EOF
        };

        let block_len = buf.read_u32_le().await.unwrap();
        if magic == 0 || block_len == 0 {
          break; // block reserved, but not loaded yet
        }

        let block_pos = pos + 4 + 4;
        let mut block_hdr = [0u8; 80];
        buf.read_exact(&mut block_hdr).await.unwrap();

        pos = block_pos + block_len as u64;

        let block_hash = sha256d::Hash::hash(&block_hdr).to_byte_array();
        let prev_block = sha256d::Hash::from_slice(&block_hdr[4..36]).unwrap().to_byte_array();

        blocks.lock().await.insert(
          prev_block,
          BlockInfo { height: 0, file: filepath.clone(), block_hash, block_len, block_pos },
        );
      }
    }));
  }

  while let Some(_) = futures.next().await {}

  let mut height = 0;
  let mut next_hash = [0u8; 32];

  let mut ordered_blocks = Vec::<BlockInfo>::new();
  while let Some(block) = blocks.lock().await.get(&next_hash) {
    ordered_blocks.push(block.clone());
    ordered_blocks.last_mut().unwrap().height = height;

    height += 1;
    next_hash = block.block_hash;
  }

  ordered_blocks
}

async fn read_block(info: &BlockInfo) -> Block {
  let mut file = tokio::fs::File::open(&info.file).await.unwrap();
  let mut data = Vec::with_capacity(info.block_len as usize);

  file.seek(tokio::io::SeekFrom::Start(info.block_pos)).await.unwrap();
  let bytes_read = file.take(info.block_len as u64).read_to_end(&mut data).await.unwrap();

  assert_eq!(
    bytes_read, info.block_len as usize,
    "{} != {} at block {}",
    bytes_read, info.block_len, info.height,
  );

  let mut cur = std::io::Cursor::new(data);
  let mut block = decode_block(&mut cur);

  block.height = info.height;
  block.block_hash = Hash256(info.block_hash);
  block
}

pub fn get_blocks_chan(blocks_info: Arc<Vec<BlockInfo>>) -> tokio::sync::mpsc::Receiver<JobRes> {
  let (tx, mut rx) = tokio::sync::mpsc::channel::<JobRes>(ASYNC_MAX_FILES);

  tokio::spawn(async move {
    let mut tasks = FuturesOrdered::new();

    for info in blocks_info.iter() {
      let info = info.clone();
      tasks.push_back(tokio::spawn(async move {
        let block = read_block(&info).await;
        (block, info.block_len as u64)
      }));

      while tasks.len() > ASYNC_MAX_FILES {
        match tasks.next().await {
          Some(res) => tx.send(res.unwrap()).await.unwrap(),
          None => continue,
        }
      }
    }

    // drain the rest
    while let Some(res) = tasks.next().await {
      tx.send(res.unwrap()).await.unwrap();
    }
  });

  rx
}
