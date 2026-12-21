//! Tests of SE's tools: metadata removal, reverse search, hashing and map routing.

use se::{lens, maps};
use serde_json::json;

fn jpeg_with_exif() -> Vec<u8> {
    let image = image::RgbImage::from_fn(32, 24, |x, y| image::Rgb([x as u8 * 8, y as u8 * 10, 128]));
    let mut plain = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut plain, 90).encode_image(&image).unwrap();
    let mut exif = b"Exif\0\0MM\0*\0\0\0\x08GPSLatitude 41.0082 N".to_vec();
    exif.extend_from_slice(b" secret-camera-serial");
    let length = (exif.len() + 2) as u16;
    let mut out = plain[..2].to_vec();
    out.extend_from_slice(&[0xff, 0xe1]);
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(&exif);
    out.extend_from_slice(&[0xff, 0xfe, 0x00, 0x0a]);
    out.extend_from_slice(b"comment!");
    out.extend_from_slice(&plain[2..]);
    out
}

fn png_with_text() -> Vec<u8> {
    let image = image::RgbaImage::from_fn(8, 8, |x, _| image::Rgba([x as u8 * 30, 0, 0, 255]));
    let mut plain = Vec::new();
    image.write_to(&mut std::io::Cursor::new(&mut plain), image::ImageFormat::Png).unwrap();
    let data = b"Author\0Jane Doe, 12 Hidden Street";
    let mut chunk = Vec::new();
    chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
    chunk.extend_from_slice(b"tEXt");
    chunk.extend_from_slice(data);
    let mut crc = extras::flate::Crc::new();
    crc.update(b"tEXt");
    crc.update(data);
    chunk.extend_from_slice(&crc.sum().to_be_bytes());
    let header_end = 8 + 25;
    let mut out = plain[..header_end].to_vec();
    out.extend_from_slice(&chunk);
    out.extend_from_slice(&plain[header_end..]);
    out
}

#[test]
fn metadata_is_found_structurally_and_removed() {
    let jpeg = jpeg_with_exif();
    let found = lens::detect_metadata(&jpeg);
    assert!(found.iter().any(|f| f.starts_with("EXIF")) && found.iter().any(|f| f.contains("comments")), "{found:?}");
    let clean = lens::strip(&jpeg).unwrap();
    assert_eq!(clean.format, "jpeg");
    assert_eq!((clean.width, clean.height), (32, 24));
    assert!(clean.removed.iter().any(|f| f.starts_with("EXIF")));
    assert!(lens::detect_metadata(&clean.bytes).is_empty());
    assert!(!clean.bytes.windows(11).any(|w| w == b"GPSLatitude"));
    assert!(!clean.bytes.windows(13).any(|w| w == b"secret-camera"));

    let png = png_with_text();
    assert!(lens::detect_metadata(&png).iter().any(|f| f.contains("text")));
    let clean = lens::strip(&png).unwrap();
    assert_eq!(clean.format, "png");
    assert!(lens::detect_metadata(&clean.bytes).is_empty());
    assert!(!clean.bytes.windows(8).any(|w| w == b"Jane Doe"));

    assert!(lens::strip(b"definitely not an image").is_err());
    assert!(
        lens::search_query("A red tram in Lisbon.\nSearch: \"Lisbon tram 28\"").as_deref() == Some("Lisbon tram 28")
    );
    assert!(lens::search_query("no query line").is_none());
}

#[tokio::test]
async fn reverse_search_needs_confirmation_and_obeys_the_policy() {
    let clean = lens::strip(&jpeg_with_exif()).unwrap();
    let policy = netwrd::Policy::default();
    let engines = vec!["google".to_string(), "yandex".to_string(), "bing".to_string()];
    assert!(
        lens::reverse_search(&policy, &clean, &engines, false).await.unwrap_err().to_string().contains("confirmation")
    );
    assert!(lens::reverse_search(&policy, &clean, &["tineye-ish".to_string()], true).await.is_err());
    let results = lens::reverse_search(&policy, &clean, &engines, true).await.unwrap();
    assert_eq!(results.len(), 3);
    for result in results {
        assert!(result.url.is_none());
        assert!(result.error.unwrap().contains("policy denied"));
    }
    let mut dirty = clean.clone();
    dirty.bytes = jpeg_with_exif();
    assert!(lens::reverse_search(&policy, &dirty, &engines, true).await.unwrap_err().to_string().contains("metadata"));
}

#[test]
fn files_are_hashed_without_being_interpreted() {
    let dir = extras::tmp::tempdir().unwrap();
    let path = dir.path().join("setup.exe");
    std::fs::write(&path, b"MZ this would be a program").unwrap();
    let (hash, bytes) = lens::hash_file(&path).unwrap();
    assert_eq!(bytes, 26);
    assert_eq!(hash.len(), 64);
    assert!(lens::hash_file(dir.path()).is_err());
}

fn grid() -> serde_json::Value {
    let mut elements = Vec::new();
    for row in 0..5 {
        for col in 0..5 {
            elements.push(json!({ "type": "node", "id": row * 10 + col, "lat": 41.0 + row as f64 * 0.001, "lon": 29.0 + col as f64 * 0.001 }));
        }
    }
    for row in 0..5 {
        elements.push(json!({ "type": "way", "id": 1000 + row, "nodes": (0..5).map(|c| row * 10 + c).collect::<Vec<_>>(), "tags": { "highway": "residential" } }));
    }
    elements
        .push(json!({ "type": "way", "id": 2000, "nodes": [0, 10, 20, 30, 40], "tags": { "highway": "residential" } }));
    // Motorways are one-way: this one runs north to south, against the trip, so a car may not take it.
    elements
        .push(json!({ "type": "way", "id": 2001, "nodes": [44, 34, 24, 14, 4], "tags": { "highway": "motorway" } }));
    elements.push(json!({ "type": "way", "id": 2002, "nodes": [2, 12, 22, 32, 42], "tags": { "highway": "footway" } }));
    elements.push(json!({ "type": "way", "id": 2003, "nodes": [3, 13], "tags": { "highway": "residential", "access": "private" } }));
    json!({ "elements": elements })
}

#[test]
fn offline_routing_finds_the_shortest_allowed_path() {
    let data = grid();
    let car = maps::Graph::from_overpass(&data, maps::Profile::Car).unwrap();
    let foot = maps::Graph::from_overpass(&data, maps::Profile::Foot).unwrap();
    assert_eq!(car.len(), 25);
    let start = maps::Point::new(41.0, 29.002).unwrap();
    let end = maps::Point::new(41.004, 29.002).unwrap();
    let walking = foot.route(&[start, end], maps::Profile::Foot).unwrap();
    assert!((walking.meters - 444.8).abs() < 5.0, "{}", walking.meters);
    let driving = car.route(&[start, end], maps::Profile::Car).unwrap();
    assert!(driving.meters > walking.meters + 300.0, "{}", driving.meters);
    assert!(driving.points.iter().all(|p| p.lon <= 29.0031));
    assert!(driving.seconds < walking.seconds);

    let drawn = maps::drawn(&[start, maps::Point::new(41.001, 29.002).unwrap(), end], maps::Profile::Foot).unwrap();
    assert!((drawn.meters - walking.meters).abs() < 5.0);
    let gpx = maps::gpx(&drawn, "My <walk>");
    assert!(gpx.contains("<name>My &lt;walk&gt;</name>") && gpx.matches("<trkpt").count() == 3);

    assert!(maps::Point::new(91.0, 0.0).is_err());
    assert!(maps::bounding_box(&[start, maps::Point::new(42.0, 30.0).unwrap()], 0.0).is_err());
    assert!(
        (maps::distance(maps::Point::new(0.0, 0.0).unwrap(), maps::Point::new(0.0, 1.0).unwrap()) - 111_195.0).abs()
            < 50.0
    );
    assert!(car.route(&[start], maps::Profile::Car).is_err());
}

#[tokio::test]
async fn online_map_services_follow_the_policy() {
    let policy = netwrd::Policy::default();
    let a = maps::Point::new(41.0, 29.0).unwrap();
    let b = maps::Point::new(41.01, 29.01).unwrap();
    assert!(
        maps::route_online(&policy, &[a, b], maps::Profile::Bike)
            .await
            .unwrap_err()
            .to_string()
            .contains("policy denied")
    );
    assert!(
        maps::route_offline(&policy, &[a, b], maps::Profile::Foot)
            .await
            .unwrap_err()
            .to_string()
            .contains("policy denied")
    );
}
