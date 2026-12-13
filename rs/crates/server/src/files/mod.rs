//! A workspace's files. A volume is a named folder of them: this server's own ([`LocalFiles`]), or one of a connection.

mod api;
mod local;
mod media;
mod volumes;

pub use api::{Doc, routes};
pub use local::LocalFiles;
pub use media::{MAX_FILE_BYTES, media_type};
pub use volumes::{VolumeName, VolumeReader};
