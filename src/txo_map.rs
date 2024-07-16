type TxId = [u8; 32];
type TxoId = (TxId, u32); // TxId + Output Index in Tx

pub struct TxoMap {
  // Txo can have multiple outputs, store TxId once and all indexes as a list
  pub buckets: Vec<Vec<(TxId, Vec<u32>)>>,
  pub max_per_bucket: usize,
  pub max_per_bucket_idx: usize,
}

impl TxoMap {
  pub fn with_capacity(capacity: usize) -> Self {
    let mut buckets = Vec::with_capacity(capacity);
    for _ in 0..capacity {
      buckets.push(Vec::new());
    }
    Self { buckets, max_per_bucket: 0, max_per_bucket_idx: 0 }
  }

  pub fn insert(&mut self, txo_id: TxoId) -> bool {
    let key = usize::from_le_bytes(txo_id.0[0..8].try_into().unwrap());
    let key = key % self.buckets.len();

    let bucket = &mut self.buckets[key];
    for item in bucket.iter_mut() {
      if item.0 != txo_id.0 {
        continue;
      }

      let has_item = item.1.iter().any(|idx| *idx == txo_id.1);
      if has_item {
        return false;
      }

      item.1.push(txo_id.1);
      self.max_per_bucket_idx = self.max_per_bucket_idx.max(item.1.len());
      return true;
    }

    bucket.push((txo_id.0, vec![txo_id.1]));
    self.max_per_bucket = self.max_per_bucket.max(bucket.len());
    true
  }

  pub fn contains(&self, txo_id: TxoId) -> bool {
    let key = usize::from_le_bytes(txo_id.0[0..8].try_into().unwrap());
    let key = key % self.buckets.len();

    let bucket = &self.buckets[key];
    for item in bucket.iter() {
      if item.0 != txo_id.0 {
        continue;
      }

      for idx in item.1.iter() {
        if *idx == txo_id.1 {
          return true;
        }
      }
    }

    false
  }

  pub fn remove(&mut self, txo_id: TxoId) {
    let key = usize::from_le_bytes(txo_id.0[0..8].try_into().unwrap());
    let key = key % self.buckets.len();

    let bucket = &mut self.buckets[key];
    for (item_idx, item) in bucket.iter_mut().enumerate() {
      if item.0 != txo_id.0 {
        continue;
      }

      item.1.retain(|idx| *idx != txo_id.1);
      item.1.shrink_to_fit();

      if item.1.is_empty() {
        bucket.swap_remove(item_idx);
        bucket.shrink_to_fit();
      }

      break;
    }
  }

  pub fn len(&self) -> usize {
    let mut len = 0;
    for bucket in self.buckets.iter() {
      for item in bucket.iter() {
        len += item.1.len();
      }
    }

    len
  }

  // pub fn iter(&self) -> impl Iterator<Item = TxoId> {
  //   self.buckets.iter().flat_map(|bucket| {
  //     bucket.iter().flat_map(|(txid, txos)| txos.iter().map(move |idx| (txid.clone(), *idx)))
  //   })
  // }
}

// #[cfg(test)]
// mod tests {
//   use super::*;

//   #[test]
//   fn test_txo_map() {
//     let data = 0;
//     let txid1 = [0u8; 32];
//     let txid2 = [1u8; 32];

//     let mut txos = TxoMap::with_capacity(2usize.pow(4));
//     assert_eq!(txos.buckets.len(), 16);

//     assert_eq!(txos.insert((txid1.clone(), 0), data), true);
//     assert_eq!(txos.insert((txid1.clone(), 1), data), true);
//     assert_eq!(txos.insert((txid1.clone(), 0), data), false);
//     assert_eq!(txos.insert((txid1.clone(), 1), data), false);
//     assert_eq!(txos.insert((txid2.clone(), 0), data), true);
//     assert_eq!(txos.len(), 3);

//     assert_eq!(txos.contains((txid1.clone(), 0)), true);
//     assert_eq!(txos.contains((txid1.clone(), 1)), true);
//     assert_eq!(txos.contains((txid1.clone(), 2)), false);
//     assert_eq!(txos.contains((txid1.clone(), 3)), false);
//     assert_eq!(txos.contains((txid2.clone(), 0)), true);
//     assert_eq!(txos.contains((txid2.clone(), 1)), false);
//     assert_eq!(txos.len(), 3);

//     txos.remove((txid1.clone(), 0));
//     assert_eq!(txos.contains((txid1.clone(), 0)), false);
//     assert_eq!(txos.contains((txid1.clone(), 1)), true);
//     assert_eq!(txos.len(), 2);
//     assert_eq!(txos.buckets.iter().map(|b| b.len()).sum::<usize>(), 2);

//     txos.remove((txid2.clone(), 0));
//     assert_eq!(txos.contains((txid2.clone(), 0)), false);
//     assert_eq!(txos.len(), 1);
//     assert_eq!(txos.buckets.iter().map(|b| b.len()).sum::<usize>(), 1);
//   }
// }
