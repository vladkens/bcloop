use bcloop::{get_blocks_info, WithError};
use rayon::prelude::*;

fn main() -> WithError<()> {
  // when one core doing I/O, the other core can do the processing
  let cpu_count = std::thread::available_parallelism()?.get();
  rayon::ThreadPoolBuilder::new().num_threads(cpu_count * 2).build_global()?;

  let bc_dir = std::env::args().nth(1).unwrap_or("/data/volumes/btc/blocks".to_string());
  println!("Reading blocks from: {}", bc_dir);

  let stime = std::time::Instant::now();
  let blocks_info = get_blocks_info(&bc_dir)?;
  println!("Elapsed: {:?} ~ {}", stime.elapsed(), blocks_info.len());

  Ok(())
}
