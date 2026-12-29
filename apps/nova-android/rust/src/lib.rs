//! Platform-independent computations for Nova Android, with narrow JNI adapters.
#![deny(unsafe_op_in_unsafe_fn)]

mod discovery;
mod lrc;
mod lyric_gaps;
mod lyrics;
mod playlist_order;
mod queue;
mod ranking;
mod version_map;
