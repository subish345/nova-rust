//! Platform-independent computations for Nova Android, with narrow JNI adapters.
#![deny(unsafe_op_in_unsafe_fn)]

mod background_vocals;
mod bucket_math;
mod discovery;
mod enhanced_lrc;
mod eq_curve;
mod flac_tagger;
mod local_groups;
mod loop_mix;
mod lrc;
mod lyric_alignments;
mod lyric_gaps;
mod lyrics;
mod manifest_file;
mod mp4_boxes;
mod mp4_sidx;
mod mp4_tagger;
mod offline_dash;
mod playlist_order;
mod queue;
mod queue_builder;
mod queue_timeline;
mod ranking;
mod syllable_runs;
mod transition_planner;
mod transition_policy;
mod version_map;
mod webm_tagger;
