//! Audio fingerprints, music provider decoding and release matching. No network I/O.
use serde::{Deserialize, Serialize};
#[cfg(feature = "fingerprint")]
pub mod fingerprint;
pub mod matching;
#[cfg(feature = "musicbrainz")]
pub mod provider;

pub const MAX_TRACKS: usize = 256;
pub const MAX_RELEASES: usize = 128;
pub const MAX_RECORDINGS_PER_TRACK: usize = 16;
pub const MAX_LABELS_PER_RELEASE: usize = 64;
pub const MAX_RELATIONS_PER_ENTITY: usize = 256;
pub const MAX_URLS_PER_RELEASE: usize = 64;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Music matching cancelled")]
    Cancelled,
    #[error("Invalid music matching input: {0}")]
    Invalid(String),
}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseLabel {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_id: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArtistRelation {
    /// MusicBrainz relationship type UUID (preferred over `relation_type` for role mapping).
    pub type_id: String,
    pub relation_type: String,
    pub direction: String,
    pub artist_id: String,
    pub artist_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist_sort_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credited_as: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct UrlRelation {
    pub type_id: String,
    pub relation_type: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Release {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artist_ids: Vec<String>,
    pub release_group_id: Option<String>,
    pub disambiguation: Option<String>,
    pub language: Option<String>,
    pub script: Option<String>,
    pub date: Option<String>,
    pub country: Option<String>,
    pub barcode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_release_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_group_primary_type: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub release_group_secondary_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<ReleaseLabel>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<ArtistRelation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub urls: Vec<UrlRelation>,
    pub media: Vec<Medium>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Medium {
    pub position: Option<u16>,
    pub format: Option<String>,
    pub track_count: u32,
    pub disc_ids: Vec<String>,
    pub tracks: Vec<Track>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Track {
    pub position: u16,
    pub title: String,
    pub artist: String,
    pub recording_id: Option<String>,
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recording_relations: Vec<ArtistRelation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub work_relations: Vec<ArtistRelation>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RecordingMatch {
    pub recording_id: String,
    /// Provider score, not an album-match probability.
    pub score: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LocalTrack {
    /// Consumer-owned opaque file/source identity. No paths are sent to providers.
    pub key: String,
    pub duration_ms: u64,
    pub disc: Option<u16>,
    pub position: Option<u16>,
    pub recordings: Vec<RecordingMatch>,
}

pub(crate) fn text(value: &str) -> bool {
    value.len() <= 4096 && !value.chars().any(|c| c.is_control() && !c.is_whitespace())
}
pub fn valid_mbid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
