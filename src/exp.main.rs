use std::str::FromStr;

use bitcoin::absolute::LockTime;
use bitcoin::hex::DisplayHex;
use bitcoin::sighash::SighashCache;
use bitcoin::transaction::{Transaction, Version};
use bitcoin::{consensus::serialize, script::Builder, OutPoint, TxIn, TxOut};
use bitcoin::{script, Amount, EcdsaSighashType, ScriptBuf, Sequence, WPubkeyHash, Witness};

fn main() -> Result<(), Box<dyn std::error::Error>> {
  let script_pub = format!("0014{}", "975425e403b5c2c0c8305ab6dcad690bb82f74d6"); // p2wpkh
  let script_pub = format!("76a914{}88ac", "975425e403b5c2c0c8305ab6dcad690bb82f74d6"); // p2pkh

  let script_sig = "030e0020"; // from a3.py
  let prevtx = "ee87b6314ea97efd7075a2102897ffcc3183f7bc20047b7b1febacfba31603d0:1";
  let amount = 10000 - 2000;

  let mut raw_tx = Transaction {
    version: Version::TWO,
    lock_time: LockTime::ZERO,
    input: vec![TxIn {
      previous_output: OutPoint::from_str(prevtx)?,
      script_sig: ScriptBuf::from_hex(&script_sig)?,
      sequence: Sequence::default(),
      witness: Witness::default(),
    }],
    output: vec![TxOut {
      value: Amount::from_sat(amount),
      script_pubkey: ScriptBuf::from_hex(&script_pub)?,
    }],
  };

  println!("{:?}", serialize(&raw_tx).as_hex());

  Ok(())
}
