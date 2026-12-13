use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct SlotPatch {
    pub data_offset: u64,
    pub checksum: u64,
    pub chunk: Vec<u8>,
    pub original: Vec<u8>,
}

#[derive(Debug, Default)]
pub struct WadAlignPatch {
    pub key: u64,
    pub wads: HashMap<PathBuf, Vec<SlotPatch>>,
}

impl WadAlignPatch {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.wads.values().all(|v| v.is_empty())
    }

    #[must_use]
    pub fn slot_count(&self) -> usize {
        self.wads.values().map(|v| v.len()).sum()
    }
}
