//! Community-owned MusicBrainz entity schemas, small tolerant result envelopes,
//! parameter-safe URLs and bounded AcoustID interpretation. No network I/O.
use crate::*;
use musicbrainz_rs::entity::relations::{Relation, RelationContent};
use musicbrainz_rs::entity::release::Release as MbRelease;
use musicbrainz_rs::entity::release_group::{ReleaseGroupPrimaryType, ReleaseGroupSecondaryType};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

pub const MUSICBRAINZ_RELEASE_INC: &str = "artist-credits+recordings+release-groups+discids+labels+artist-rels+recording-level-rels+work-rels+work-level-rels+url-rels";

pub fn release_url(id: &str) -> Result<url::Url> {
    if !valid_mbid(id) {
        return Err(Error::Invalid("release MBID".into()));
    }
    let mut url = url::Url::parse(&format!("https://musicbrainz.org/ws/2/release/{id}"))
        .expect("fixed origin");
    url.query_pairs_mut()
        .append_pair("fmt", "json")
        .append_pair("inc", MUSICBRAINZ_RELEASE_INC);
    Ok(url)
}
pub fn release_group_releases_url(release_group: &str, offset: u32) -> Result<url::Url> {
    if !valid_mbid(release_group) || offset > 10000 {
        return Err(Error::Invalid("release group browse input".into()));
    }
    let mut url = url::Url::parse("https://musicbrainz.org/ws/2/release").expect("fixed origin");
    url.query_pairs_mut()
        .append_pair("fmt", "json")
        .append_pair("release-group", release_group)
        .append_pair("inc", "artist-credits+release-groups+media+labels")
        .append_pair("limit", "100")
        .append_pair("offset", &offset.to_string());
    Ok(url)
}
pub fn recording_releases_url(recording: &str, offset: u32) -> Result<url::Url> {
    if !valid_mbid(recording) || offset > 10000 {
        return Err(Error::Invalid("recording browse input".into()));
    }
    let mut url = url::Url::parse("https://musicbrainz.org/ws/2/release").expect("fixed origin");
    url.query_pairs_mut()
        .append_pair("fmt", "json")
        .append_pair("recording", recording)
        .append_pair("limit", "100")
        .append_pair("offset", &offset.to_string());
    Ok(url)
}
pub fn search_url(query: &str, offset: u32) -> Result<url::Url> {
    if query.trim().is_empty() || query.len() > 1024 || !text(query) || offset > 10000 {
        return Err(Error::Invalid("search input".into()));
    }
    let mut url = url::Url::parse("https://musicbrainz.org/ws/2/release/").expect("fixed origin");
    url.query_pairs_mut()
        .append_pair("fmt", "json")
        .append_pair("query", query)
        .append_pair("limit", "25")
        .append_pair("offset", &offset.to_string());
    Ok(url)
}
#[derive(Deserialize)]
struct Envelope {
    releases: Vec<MbRelease>,
    #[serde(default, rename = "release-count", alias = "count")]
    count: Option<u32>,
    #[serde(default, rename = "release-offset", alias = "offset")]
    offset: u32,
}
#[derive(Clone, Debug)]
pub struct ReleasePage {
    pub releases: Vec<Release>,
    pub total: Option<u32>,
    pub offset: u32,
}
pub fn parse_releases(bytes: &[u8], single: bool) -> Result<ReleasePage> {
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(Error::Invalid("MusicBrainz response exceeds 8 MiB".into()));
    }
    let (values, total, offset) = if single {
        (
            vec![serde_json::from_slice::<MbRelease>(bytes).map_err(json_error)?],
            Some(1),
            0,
        )
    } else {
        let e: Envelope = serde_json::from_slice(bytes).map_err(json_error)?;
        (e.releases, e.count, e.offset)
    };
    if values.len() > MAX_RELEASES {
        return Err(Error::Invalid("too many releases".into()));
    }
    Ok(ReleasePage {
        releases: values.into_iter().map(convert).collect::<Result<_>>()?,
        total,
        offset,
    })
}
fn json_error(e: serde_json::Error) -> Error {
    Error::Invalid(format!("music provider JSON: {e}"))
}
fn credit(values: Option<&[musicbrainz_rs::entity::artist_credit::ArtistCredit]>) -> String {
    values
        .unwrap_or_default()
        .iter()
        .map(|c| format!("{}{}", c.name, c.joinphrase.as_deref().unwrap_or("")))
        .collect()
}
fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|s| !s.trim().is_empty())
}

fn serialize_enum_str<T: serde::Serialize>(value: &T) -> Result<Option<String>> {
    Ok(serde_json::to_value(value)
        .map_err(json_error)?
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned))
}

fn extract_artist_relations(relations: Option<&[Relation]>) -> Result<Vec<ArtistRelation>> {
    let mut out = Vec::new();
    for rel in relations.unwrap_or_default() {
        let RelationContent::Artist(artist) = &rel.content else {
            continue;
        };
        if out.len() >= MAX_RELATIONS_PER_ENTITY {
            break;
        }
        if !valid_mbid(&rel.type_id)
            || !valid_mbid(&artist.id)
            || !text(&rel.relation_type)
            || !text(&rel.direction)
            || !text(&artist.name)
            || !text(&artist.sort_name)
        {
            return Err(Error::Invalid("artist relation identity/text".into()));
        }
        let credited_as = non_empty(rel.target_credit.clone());
        if credited_as.as_deref().is_some_and(|v| !text(v)) {
            return Err(Error::Invalid("artist relation credit text".into()));
        }
        let mut attributes = Vec::new();
        for attr in rel.attributes.as_deref().unwrap_or_default() {
            if !text(attr) {
                return Err(Error::Invalid("artist relation attribute text".into()));
            }
            if !attr.trim().is_empty() && !attributes.contains(attr) {
                attributes.push(attr.clone());
            }
        }
        let entry = ArtistRelation {
            type_id: rel.type_id.clone(),
            relation_type: rel.relation_type.clone(),
            direction: rel.direction.clone(),
            artist_id: artist.id.clone(),
            artist_name: artist.name.clone(),
            artist_sort_name: non_empty(Some(artist.sort_name.clone())),
            credited_as,
            attributes,
        };
        if !out.contains(&entry) {
            out.push(entry);
        }
    }
    Ok(out)
}

fn extract_work_artist_relations(relations: Option<&[Relation]>) -> Result<Vec<ArtistRelation>> {
    let mut out = Vec::new();
    for rel in relations.unwrap_or_default() {
        let RelationContent::Work(work) = &rel.content else {
            continue;
        };
        for entry in extract_artist_relations(work.relations.as_deref())? {
            if out.len() >= MAX_RELATIONS_PER_ENTITY {
                return Ok(out);
            }
            if !out.contains(&entry) {
                out.push(entry);
            }
        }
    }
    Ok(out)
}

fn extract_url_relations(relations: Option<&[Relation]>) -> Result<Vec<UrlRelation>> {
    let mut out = Vec::new();
    for rel in relations.unwrap_or_default() {
        let RelationContent::Url(url) = &rel.content else {
            continue;
        };
        if out.len() >= MAX_URLS_PER_RELEASE {
            break;
        }
        if !valid_mbid(&rel.type_id) || !text(&rel.relation_type) || !text(&url.resource) {
            return Err(Error::Invalid("url relation identity/text".into()));
        }
        if url.resource.trim().is_empty() {
            continue;
        }
        let entry = UrlRelation {
            type_id: rel.type_id.clone(),
            relation_type: rel.relation_type.clone(),
            url: url.resource.clone(),
        };
        if !out.contains(&entry) {
            out.push(entry);
        }
    }
    Ok(out)
}

fn extract_labels(
    label_info: Option<&[musicbrainz_rs::entity::label::LabelInfo]>,
) -> Result<Vec<ReleaseLabel>> {
    let mut out = Vec::new();
    for info in label_info.unwrap_or_default() {
        if out.len() >= MAX_LABELS_PER_RELEASE {
            break;
        }
        let catalog_number = non_empty(info.catalog_number.clone());
        if catalog_number.as_deref().is_some_and(|v| !text(v)) {
            return Err(Error::Invalid("label catalog number text".into()));
        }
        let (name, label_id) = match &info.label {
            Some(label) => {
                if !valid_mbid(&label.id) || !text(&label.name) {
                    return Err(Error::Invalid("label identity/text".into()));
                }
                (label.name.clone(), Some(label.id.clone()))
            }
            None => (String::new(), None),
        };
        if name.trim().is_empty() && catalog_number.is_none() {
            continue;
        }
        let entry = ReleaseLabel {
            name,
            catalog_number,
            label_id,
        };
        if !out.contains(&entry) {
            out.push(entry);
        }
    }
    Ok(out)
}

fn convert(r: MbRelease) -> Result<Release> {
    let language = r
        .text_representation
        .as_ref()
        .and_then(|t| t.language.as_ref())
        .map(serialize_enum_str)
        .transpose()?
        .flatten();
    let script = r
        .text_representation
        .as_ref()
        .and_then(|t| t.script.as_ref())
        .map(serialize_enum_str)
        .transpose()?
        .flatten();
    let status = r
        .status
        .as_ref()
        .map(serialize_enum_str)
        .transpose()?
        .flatten();
    let labels = extract_labels(r.label_info.as_deref())?;
    let relations = extract_artist_relations(r.relations.as_deref())?;
    let urls = extract_url_relations(r.relations.as_deref())?;
    let (
        release_group_id,
        first_release_date,
        release_group_primary_type,
        release_group_secondary_types,
    ) = match r.release_group {
        Some(group) => {
            let first_release_date = non_empty(group.first_release_date.map(|v| v.to_string()));
            if first_release_date.as_deref().is_some_and(|v| !text(v)) {
                return Err(Error::Invalid("release group date text".into()));
            }
            let primary = match &group.primary_type {
                Some(ReleaseGroupPrimaryType::UnrecognizedReleaseGroupPrimaryType) | None => None,
                Some(other) => serialize_enum_str(other)?,
            };
            let mut secondary = Vec::new();
            for item in &group.secondary_types {
                if matches!(
                    item,
                    ReleaseGroupSecondaryType::UnrecognizedReleaseGroupSecondaryType
                ) {
                    continue;
                }
                if let Some(value) = serialize_enum_str(item)?
                    && !secondary.contains(&value)
                {
                    secondary.push(value);
                }
            }
            (Some(group.id), first_release_date, primary, secondary)
        }
        None => (None, None, None, Vec::new()),
    };
    let mut count = 0usize;
    let mut media = Vec::new();
    let mut media_positions = BTreeSet::new();
    for m in r.media.unwrap_or_default() {
        if m.position
            .is_some_and(|position| position == 0 || !media_positions.insert(position))
        {
            return Err(Error::Invalid("duplicate/zero medium position".into()));
        }
        let mut track_positions = BTreeSet::new();
        let mut tracks = Vec::new();
        for t in m.tracks.unwrap_or_default() {
            count += 1;
            if count > 32_768 {
                return Err(Error::Invalid(
                    "provider release exceeds 32768 tracks".into(),
                ));
            }
            let title = if t.title.trim().is_empty() {
                t.recording
                    .as_ref()
                    .map(|r| r.title.clone())
                    .unwrap_or_default()
            } else {
                t.title
            };
            if t.position == 0
                || !track_positions.insert(t.position)
                || !text(&title)
                || t.recording
                    .as_ref()
                    .is_some_and(|recording| !valid_mbid(&recording.id))
            {
                return Err(Error::Invalid("track identity/position/text".into()));
            }
            let artist = credit(
                t.artist_credit
                    .as_deref()
                    .filter(|credits| !credits.is_empty())
                    .or_else(|| {
                        t.recording
                            .as_ref()
                            .and_then(|r| r.artist_credit.as_deref())
                    }),
            );
            if !text(&artist) {
                return Err(Error::Invalid("track artist text".into()));
            }
            let recording_relations = extract_artist_relations(
                t.recording.as_ref().and_then(|r| r.relations.as_deref()),
            )?;
            let work_relations = extract_work_artist_relations(
                t.recording.as_ref().and_then(|r| r.relations.as_deref()),
            )?;
            tracks.push(Track {
                position: u16::try_from(t.position)
                    .map_err(|_| Error::Invalid("track position".into()))?,
                title,
                artist,
                recording_id: t.recording.as_ref().map(|r| r.id.clone()),
                duration_ms: t
                    .length
                    .or_else(|| t.recording.as_ref().and_then(|r| r.length))
                    .map(u64::from),
                recording_relations,
                work_relations,
            });
        }
        media.push(Medium {
            position: m
                .position
                .map(u16::try_from)
                .transpose()
                .map_err(|_| Error::Invalid("medium position".into()))?,
            format: m.format,
            track_count: m.track_count,
            disc_ids: m
                .discs
                .unwrap_or_default()
                .into_iter()
                .map(|d| d.id)
                .collect(),
            tracks,
        });
        if media.len() > 128 {
            return Err(Error::Invalid("too many media".into()));
        }
    }
    let value = Release {
        id: r.id,
        title: r.title,
        artist: credit(r.artist_credit.as_deref()),
        artist_ids: r
            .artist_credit
            .unwrap_or_default()
            .into_iter()
            .map(|c| c.artist.id)
            .collect(),
        release_group_id,
        disambiguation: r.disambiguation,
        language,
        script,
        date: non_empty(r.date.map(|v| v.to_string())),
        country: non_empty(r.country),
        barcode: non_empty(r.barcode),
        status,
        first_release_date,
        release_group_primary_type,
        release_group_secondary_types,
        labels,
        relations,
        urls,
        media,
    };
    if !valid_mbid(&value.id)
        || !text(&value.title)
        || !text(&value.artist)
        || value.date.as_deref().is_some_and(|v| !text(v))
        || value.country.as_deref().is_some_and(|v| !text(v))
        || value.barcode.as_deref().is_some_and(|v| !text(v))
    {
        return Err(Error::Invalid("release identity/text".into()));
    }
    Ok(value)
}
#[derive(Deserialize)]
struct AcoustId {
    status: String,
    results: Vec<AcoustResult>,
}
#[derive(Deserialize)]
struct AcoustResult {
    score: f64,
    #[serde(default)]
    recordings: Vec<AcoustRecording>,
}
#[derive(Deserialize)]
struct AcoustRecording {
    id: String,
}
pub fn parse_acoustid(bytes: &[u8]) -> Result<Vec<RecordingMatch>> {
    if bytes.len() > 1024 * 1024 {
        return Err(Error::Invalid("AcoustID response exceeds 1 MiB".into()));
    }
    let response: AcoustId = serde_json::from_slice(bytes).map_err(json_error)?;
    if response.status != "ok" || response.results.len() > 128 {
        return Err(Error::Invalid(
            "AcoustID refused or oversized response".into(),
        ));
    }
    let mut values = BTreeMap::<String, f64>::new();
    for result in response.results {
        if !result.score.is_finite()
            || !(0.0..=1.0).contains(&result.score)
            || result.recordings.len() > 256
        {
            return Err(Error::Invalid("AcoustID result envelope".into()));
        }
        for recording in result.recordings {
            if !valid_mbid(&recording.id) {
                return Err(Error::Invalid("AcoustID recording ID".into()));
            }
            values
                .entry(recording.id)
                .and_modify(|s| *s = s.max(result.score))
                .or_insert(result.score);
        }
    }
    let mut values: Vec<_> = values
        .into_iter()
        .map(|(recording_id, score)| RecordingMatch {
            recording_id,
            score,
        })
        .collect();
    values.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(a.recording_id.cmp(&b.recording_id))
    });
    values.truncate(MAX_RECORDINGS_PER_TRACK);
    Ok(values)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_text_is_one_parameter() {
        let query = "release:\"A & B + C\" AND artist:\"X/Y\"";
        let u = search_url(query, 25).unwrap();
        assert_eq!(
            u.query_pairs().find(|(k, _)| k == "query").unwrap().1,
            query
        );
    }
    #[test]
    fn refused_and_inconsistent_acoustid_fail() {
        for b in [
            br#"{"status":"error","results":[]}"#.as_slice(),
            br#"{"status":"ok","results":[{"score":2,"recordings":[]}]}"#,
        ] {
            assert!(parse_acoustid(b).is_err());
        }
    }
    #[test]
    fn recordings_without_links_are_inconclusive() {
        assert!(
            parse_acoustid(br#"{"status":"ok","results":[{"score":0.99}]}"#)
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn full_release_keeps_recording_artist_fallback_disc_identity_and_lengths() {
        let page = parse_releases(br#"{"id":"00000000-0000-4000-8000-000000000001","title":"A & B","artist-credit":[{"name":"Album artist","artist":{"id":"00000000-0000-4000-8000-000000000002","name":"Album artist"}}],"media":[{"id":"00000000-0000-4000-8000-000000000006","position":1,"track-count":1,"discs":[{"id":"disc","offset-count":1,"offsets":[150],"sectors":1050}],"tracks":[{"id":"00000000-0000-4000-8000-000000000003","position":1,"number":"1","title":"Track","artist-credit":[],"recording":{"id":"00000000-0000-4000-8000-000000000004","title":"Track","length":12000,"artist-credit":[{"name":"Track artist","artist":{"id":"00000000-0000-4000-8000-000000000005","name":"Track artist"}}]}}]}]}"#, true).unwrap();
        let medium = &page.releases[0].media[0];
        assert_eq!(medium.disc_ids, ["disc"]);
        assert_eq!(medium.tracks[0].artist, "Track artist");
        assert_eq!(medium.tracks[0].duration_ms, Some(12000));
    }
    #[test]
    fn malformed_success_and_track_entities_fail_closed() {
        assert!(parse_acoustid(br#"{"status":"ok"}"#).is_err());
        let base = serde_json::json!({"id":"00000000-0000-4000-8000-000000000001","title":"Album","media":[{"id":"00000000-0000-4000-8000-000000000002","position":1,"track-count":1,"tracks":[{"id":"00000000-0000-4000-8000-000000000003","number":"1","position":1,"title":"Track","recording":{"id":"bad","title":"Track"}}]}]});
        assert!(parse_releases(&serde_json::to_vec(&base).unwrap(), true).is_err());
        let mut value = base.clone();
        value["media"][0]["tracks"][0]["recording"]["id"] =
            serde_json::json!("00000000-0000-4000-8000-000000000004");
        value["media"][0]["tracks"][0]["title"] = serde_json::json!("x".repeat(4097));
        assert!(parse_releases(&serde_json::to_vec(&value).unwrap(), true).is_err());
        value["media"][0]["tracks"][0]["title"] = serde_json::json!("Track");
        let duplicate = value["media"][0].clone();
        value["media"].as_array_mut().unwrap().push(duplicate);
        assert!(parse_releases(&serde_json::to_vec(&value).unwrap(), true).is_err());
    }
    #[test]
    fn unknown_envelope_fields_survive_entity_parsing() {
        let page=parse_releases(br#"{"releases":[{"id":"00000000-0000-4000-8000-000000000001","title":"Album"}],"release-count":1,"release-offset":0,"future":true}"#,false).unwrap();
        assert_eq!(page.total, Some(1));
        assert_eq!(page.releases.len(), 1);
    }
    #[test]
    fn release_url_requests_discids_labels_and_relations() {
        let u = release_url("00000000-0000-4000-8000-000000000001").unwrap();
        let inc = u.query_pairs().find(|(k, _)| k == "inc").unwrap().1;
        for part in [
            "artist-credits",
            "recordings",
            "release-groups",
            "discids",
            "labels",
            "artist-rels",
            "recording-level-rels",
            "work-rels",
            "work-level-rels",
            "url-rels",
        ] {
            assert!(inc.split('+').any(|p| p == part), "missing inc part {part}");
        }
        let rg = release_group_releases_url("00000000-0000-4000-8000-000000000002", 0).unwrap();
        let rg_inc = rg.query_pairs().find(|(k, _)| k == "inc").unwrap().1;
        assert!(rg_inc.split('+').any(|p| p == "labels"));
    }
    #[test]
    fn v5_release_extracts_dates_labels_urls_and_release_recording_work_relations() {
        let payload = br#"{
            "id": "00000000-0000-4000-8000-000000000001",
            "title": "Low",
            "status": "Official",
            "date": "2017-09-29",
            "country": "XE",
            "barcode": "0190295842901",
            "artist-credit": [{
                "name": "David Bowie",
                "artist": {
                    "id": "00000000-0000-4000-8000-000000000010",
                    "name": "David Bowie",
                    "sort-name": "Bowie, David"
                }
            }],
            "release-group": {
                "id": "00000000-0000-4000-8000-000000000020",
                "title": "Low",
                "first-release-date": "1977-01-14",
                "primary-type": "Album",
                "secondary-types": ["Compilation"]
            },
            "label-info": [
                {
                    "catalog-number": "DBXL 2",
                    "label": {
                        "id": "00000000-0000-4000-8000-000000000030",
                        "name": "Parlophone"
                    }
                },
                {
                    "catalog-number": "",
                    "label": null
                }
            ],
            "relations": [
                {
                    "type": "producer",
                    "type-id": "8bf377ba-8d71-4ecc-97f2-7bb2d8a2a75f",
                    "direction": "backward",
                    "target-credit": "Tony Visconti",
                    "attributes": ["co"],
                    "artist": {
                        "id": "00000000-0000-4000-8000-000000000040",
                        "name": "Tony Visconti",
                        "sort-name": "Visconti, Tony"
                    }
                },
                {
                    "type": "discogs",
                    "type-id": "4a78823c-1c53-4176-a5f3-58026c76f2bc",
                    "direction": "forward",
                    "url": {
                        "id": "00000000-0000-4000-8000-000000000050",
                        "resource": "https://www.discogs.com/release/10927966"
                    }
                }
            ],
            "media": [{
                "id": "00000000-0000-4000-8000-000000000060",
                "position": 1,
                "format": "CD",
                "track-count": 1,
                "tracks": [{
                    "id": "00000000-0000-4000-8000-000000000061",
                    "position": 1,
                    "number": "1",
                    "title": "Warszawa",
                    "recording": {
                        "id": "00000000-0000-4000-8000-000000000062",
                        "title": "Warszawa",
                        "length": 383000,
                        "relations": [
                            {
                                "type": "producer",
                                "type-id": "5c0ceac3-feb4-41f0-868d-dc06f6e27fc0",
                                "direction": "backward",
                                "attributes": ["co"],
                                "artist": {
                                    "id": "00000000-0000-4000-8000-000000000040",
                                    "name": "Tony Visconti",
                                    "sort-name": "Visconti, Tony"
                                }
                            },
                            {
                                "type": "performance",
                                "type-id": "a3005666-a872-32c3-ad06-98af558e99b0",
                                "direction": "forward",
                                "work": {
                                    "id": "00000000-0000-4000-8000-000000000070",
                                    "title": "Warszawa",
                                    "relations": [
                                        {
                                            "type": "composer",
                                            "type-id": "d59d99ea-23d4-4a80-b066-edca32ee158f",
                                            "direction": "backward",
                                            "artist": {
                                                "id": "00000000-0000-4000-8000-000000000080",
                                                "name": "Brian Eno",
                                                "sort-name": "Eno, Brian"
                                            }
                                        }
                                    ]
                                }
                            }
                        ]
                    }
                }]
            }]
        }"#;
        let page = parse_releases(payload, true).unwrap();
        let rel = &page.releases[0];
        assert_eq!(rel.status.as_deref(), Some("Official"));
        assert_eq!(rel.date.as_deref(), Some("2017-09-29"));
        assert_eq!(rel.first_release_date.as_deref(), Some("1977-01-14"));
        assert_eq!(rel.release_group_primary_type.as_deref(), Some("Album"));
        assert_eq!(rel.release_group_secondary_types, vec!["Compilation"]);
        assert_eq!(rel.labels.len(), 1);
        assert_eq!(rel.labels[0].name, "Parlophone");
        assert_eq!(rel.labels[0].catalog_number.as_deref(), Some("DBXL 2"));
        assert_eq!(rel.relations.len(), 1);
        assert_eq!(rel.relations[0].artist_name, "Tony Visconti");
        assert_eq!(rel.relations[0].attributes, vec!["co"]);
        assert_eq!(rel.urls.len(), 1);
        assert_eq!(rel.urls[0].url, "https://www.discogs.com/release/10927966");
        let track = &rel.media[0].tracks[0];
        assert_eq!(track.recording_relations.len(), 1);
        assert_eq!(track.recording_relations[0].artist_name, "Tony Visconti");
        assert_eq!(track.work_relations.len(), 1);
        assert_eq!(track.work_relations[0].relation_type, "composer");
        assert_eq!(track.work_relations[0].artist_name, "Brian Eno");
    }
    #[test]
    fn malformed_relation_or_label_ids_fail_closed() {
        let bad_label = serde_json::json!({
            "id": "00000000-0000-4000-8000-000000000001",
            "title": "Album",
            "label-info": [{"label": {"id": "not-an-mbid", "name": "Label"}}]
        });
        assert!(parse_releases(&serde_json::to_vec(&bad_label).unwrap(), true).is_err());
        let bad_rel = serde_json::json!({
            "id": "00000000-0000-4000-8000-000000000001",
            "title": "Album",
            "relations": [{
                "type": "producer",
                "type-id": "bad-type-id",
                "direction": "backward",
                "artist": {
                    "id": "00000000-0000-4000-8000-000000000040",
                    "name": "Producer",
                    "sort-name": "Producer"
                }
            }]
        });
        assert!(parse_releases(&serde_json::to_vec(&bad_rel).unwrap(), true).is_err());
    }
}
