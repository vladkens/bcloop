use std::process::CommandArgs;
use std::sync::Arc;

use bcloop::{BlockInfo, WithError, get_blocks_chan, get_blocks_info};
use clap::{Parser, Subcommand};

mod cmds;

#[derive(Subcommand)]
enum Commands {
  /// Dump UTXO data
  Utxodump {
    /// Path to the blockchain data
    blocks_dir: String,
    /// Output file for the UTXO dump
    outfile: String,
  },
  /// Print all 160-bit addresses
  Print160 {
    /// Path to the UTXO file
    utxofile: String,
  },
}

/// Blockchain utility tool
#[derive(Parser)]
#[command(name = "bcloop", version = "1.0")]
struct Cli {
  #[command(subcommand)]
  command: Commands,
}

fn main() -> WithError {
  // when one core doing I/O, the other core can do the processing
  let cpu_count = std::thread::available_parallelism()?.get();
  rayon::ThreadPoolBuilder::new().num_threads(cpu_count * 2).build_global()?;

  let cli = Cli::parse();

  match cli.command {
    Commands::Utxodump { blocks_dir, outfile } => cmds::utxodump(&blocks_dir, &outfile)?,
    Commands::Print160 { utxofile } => cmds::print_160(&utxofile)?,
  }

  Ok(())
}
