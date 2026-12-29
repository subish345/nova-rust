//! Platform-independent computations for Nova Android, with narrow JNI adapters.
#![deny(unsafe_op_in_unsafe_fn)]

mod discovery;
mod flac_tagger;
mod lrc;
mod lyric_gaps;
mod lyrics;
mod mp4_boxes;
mod mp4_sidx;
mod playlist_order;
mod queue;
mod ranking;
mod version_map;
mod webm_tagger;
