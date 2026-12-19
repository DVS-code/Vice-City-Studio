//! OpenVI's own reader of GTA VI files. It replaces `sixng-core` module by module: each module is adopted once it
//! gives the same results on real files, faster. What is known of the formats comes from SixNG
//! (<https://github.com/holdmysocks/SixNG>, GPL-3.0-only); see `THIRD_PARTY_NOTICES.md`.
//!
//! Only unencrypted data is read.

pub mod links;
pub mod map;
pub mod meta;
pub mod read;
pub mod resource;
