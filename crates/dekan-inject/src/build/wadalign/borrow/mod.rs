mod freed;
mod index;
mod place;
pub mod pool;
mod rewrite;

pub use freed::{freed_slots, reachable};
pub use index::{
    BinRefIndex, WadScan, index_wad, prop_file_references, scan_decoded, scan_wad, scan_wads,
};
pub use place::{
    BorrowOutcome, BorrowTarget, Redirects, file_remap, host_overflow, links_borrowed_files,
    string_remap, warn_unplaced,
};
pub use pool::{BorrowSlot, CandidatePool, HostNeed, UNLOADED_DONOR_PATHS, unloaded_donors};
pub use rewrite::{BorrowPass, repoint_mod_bins, run};
