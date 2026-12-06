// Copyright (c) vladkens | MIT License | https://github.com/vladkens/bcloop
//! Hashes and the hash an output script pays to.

use sha2::Digest;

// MARK: Hashing Functions

pub fn sha256(data: &[u8]) -> [u8; 32] {
  let mut hasher = sha2::Sha256::new();
  hasher.update(data);
  hasher.finalize().into()
}

pub fn sha256d(data: &[u8]) -> [u8; 32] {
  sha256(&sha256(data))
}

pub fn rmd160(data: &[u8]) -> [u8; 20] {
  let mut hasher = ripemd::Ripemd160::new();
  hasher.update(data);
  hasher.finalize().into()
}

pub fn hash160(data: &[u8]) -> [u8; 20] {
  rmd160(&sha256(data))
}

// MARK: Address

// https://bitcoin.stackexchange.com/a/91091
// https://learnmeabitcoin.com/technical/script/
pub enum AddrType {
  P2PKH([u8; 20]),  // DUP HASH160 0x14 <hash160> EQUALVERIFY CHECKSIG
  P2SH([u8; 20]),   // HASH160 0x14 <hash160> EQUAL
  P2PK([u8; 20]),   // 0x41 <pubkey> CHECKSIG or 0x21 <compressed pubkey> CHECKSIG
  P2WPKH([u8; 20]), // 0x00 0x14 <hash160>
  P2WSH([u8; 20]),  // 0x00 0x20 <hash256>
  Unknown,
}

impl AddrType {
  pub fn hex(&self) -> String {
    match self {
      AddrType::P2PKH(h) => hex::encode(h),
      AddrType::P2SH(h) => hex::encode(h),
      AddrType::P2PK(h) => hex::encode(h),
      AddrType::P2WPKH(h) => hex::encode(h),
      AddrType::P2WSH(h) => hex::encode(h),
      AddrType::Unknown => "".to_string(),
    }
  }

  pub fn load(s: &[u8]) -> AddrType {
    // https://bitcoin.stackexchange.com/a/91091
    // https://learnmeabitcoin.com/technical/script/
    match s {
      s if s.len() == 25 && s[0] == 0x76 && s[1] == 0xA9 && s[2] == 0x14 && s[24] == 0xAC => {
        AddrType::P2PKH(s[3..23].try_into().unwrap())
      }

      s if s.len() == 23 && s[0] == 0xA9 && s[1] == 0x14 && s[22] == 0x87 => {
        AddrType::P2SH(s[2..22].try_into().unwrap())
      }

      s if s.len() == 67 && s[0] == 0x41 && s[66] == 0xAC => {
        AddrType::P2PK(hash160(s[1..66].as_ref()))
      }

      s if s.len() == 35 && s[0] == 0x21 && s[34] == 0xAC => {
        AddrType::P2PK(hash160(s[1..34].as_ref()))
      }

      s if s.len() == 22 && s[0] == 0x00 && s[1] == 0x14 => {
        AddrType::P2WPKH(s[2..22].try_into().unwrap())
      }

      s if s.len() == 34 && s[0] == 0x00 && s[1] == 0x20 => AddrType::P2WSH(rmd160(&s[2..34])),

      _ => AddrType::Unknown,
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn addr_types() {
    // hash160 of the genesis pubkey and of the compressed generator point (BIP-173's example)
    let genesis = "62e907b15cbf27d5425399ebf6f0fb50ebb88f18";
    let gen_pt = "751e76e8199196d454941c45d1b3a323f1433bd6";
    let genesis_pk = "04678afdb0fe5548271967f1a67130b7105cd6a828e03909a67962e0ea1f61deb649f6bc3f4cef38c4f35504e51ec112de5c384df7ba0b8d578a4c702b6bf11d5f";
    let gen_pk = "0279be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798";
    let wsh = "1863143c14c5166804bd19203356da136c985678cd4d27a1b8c6329604903262";
    let wsh_rmd = hex::encode(rmd160(&hex::decode(wsh).unwrap()));

    let cases = [
      (format!("76a914{genesis}88ac"), genesis),
      (format!("a914{genesis}87"), genesis),
      (format!("41{genesis_pk}ac"), genesis),
      (format!("21{gen_pk}ac"), gen_pt),
      (format!("0014{gen_pt}"), gen_pt),
      (format!("0020{wsh}"), &wsh_rmd),
      (format!("5120{wsh}"), ""),
      ("6a0548656c6c6f".to_string(), ""),
      (String::new(), ""),
    ];

    for (script, hash) in cases {
      assert_eq!(AddrType::load(&hex::decode(&script).unwrap()).hex(), hash, "{script}");
    }
  }
}
