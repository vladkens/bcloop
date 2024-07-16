use bitcoin_hashes::{ripemd160, sha256, Hash};

pub fn hash_160(data: &[u8]) -> [u8; 20] {
  ripemd160::Hash::hash(&sha256::Hash::hash(data).to_byte_array()).to_byte_array()
}

pub fn parse_addr(s: Vec<u8>) -> Option<[u8; 20]> {
  // https://bitcoin.stackexchange.com/a/91091
  // https://learnmeabitcoin.com/technical/script/

  match s {
    // p2pkh: OP_DUP OP_HASH160 0x14 <hash160> OP_EQUALVERIFY OP_CHECKSIG
    s if s.len() == 25 && s[0] == 0x76 && s[1] == 0xA9 && s[2] == 0x14 && s[24] == 0xAC => {
      Some(s[3..23].try_into().unwrap())
    }

    // p2sh: OP_HASH160 0x14 <hash160> OP_EQUAL
    s if s.len() == 23 && s[0] == 0xA9 && s[1] == 0x14 && s[22] == 0x87 => {
      Some(s[2..22].try_into().unwrap())
    }

    // p2pk: 0x41 <pubkey> OP_CHECKSIG
    s if s.len() == 67 && s[0] == 0x41 && s[66] == 0xAC => {
      Some(hash_160(s[1..66].try_into().unwrap()))
    }

    // p2wpkh: 0x00 0x14 <hash160>
    s if s.len() == 22 && s[0] == 0x00 && s[1] == 0x14 => Some(s[2..22].try_into().unwrap()),

    // p2wsh: 0x00 0x20 <hash256>
    s if s.len() == 34 && s[0] == 0x00 && s[1] == 0x20 => {
      Some(hash_160(s[2..34].try_into().unwrap()))
    }

    _ => None,
  }
}
