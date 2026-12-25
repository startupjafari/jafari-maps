use super::*;
use crate::definition::{Definition, Detail, NumberClasses, Prop, Raster};
use crate::model::Shape;

fn m(toml: &str) -> Mapping {
    toml::from_str(toml).unwrap()
}

fn ok(format: Format, data: impl AsRef<[u8]>, mapping: &Mapping) -> Read {
    read(format, data.as_ref(), mapping).unwrap()
}

fn code(format: Format, data: impl AsRef<[u8]>, mapping: &Mapping) -> &'static str {
    read(format, data.as_ref(), mapping).unwrap_err().code()
}

fn dropped(r: &Read) -> Vec<(&str, u64)> {
    r.dropped.iter().map(|(k, n)| (k.as_str(), *n)).collect()
}

fn time(s: &str) -> i64 {
    record::parse_time(s, None).unwrap()
}

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/");
const SOURCES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/sources/");

fn sample(file: &str) -> Vec<u8> {
    std::fs::read(format!("{DATA}{file}")).unwrap()
}

fn source(id: &str) -> (Format, Mapping) {
    let text = std::fs::read_to_string(format!("{SOURCES}{id}.toml")).unwrap();
    let d: Definition = toml::from_str(&text).unwrap();
    (d.request.unwrap().format, d.mapping)
}

/// Real answers with the descriptions they are read by.
const REAL: [(&str, &str); 7] = [
    ("usgs-earthquakes", "usgs_earthquakes.geojson"),
    ("emsc-earthquakes", "emsc_earthquakes.geojson"),
    ("firms-viirs", "firms_noaa20.csv"),
    ("firms-viirs", "firms_noaa21.csv"),
    ("firms-viirs", "firms_snpp_empty.csv"),
    ("metar-weather", "metar.geojson"),
    ("sensor-community-air", "sensor_community.json"),
];

#[test]
fn real_answers() {
    let get = |i: usize| {
        let (id, file) = REAL[i];
        let (format, mapping) = source(id);
        ok(format, sample(file), &mapping)
    };
    let usgs = get(0);
    assert_eq!((usgs.read, usgs.records.len()), (5, 5));
    let o = &usgs.records[0].object;
    assert_eq!(o.names["en"], "16 km SE of Aktash, Russia");
    assert_eq!(o.observed, Some(1_797_815_979));
    assert_eq!(o.category.as_deref(), Some("m4"));
    assert_eq!(o.props["magnitude"], 4.4);
    assert!(o.props["depth"].is_number());

    let emsc = get(1);
    assert_eq!((emsc.read, emsc.records.len()), (30, 30));
    let o = &emsc.records[0].object;
    assert_eq!(o.geometry, Shape::Point([46.35, 42.83]));
    assert_eq!(o.observed, Some(time("2026-12-22T13:04:09Z")));

    let fires = get(2);
    assert!(fires.read > 5 && fires.records.len() as u64 == fires.read);
    let o = &fires.records[0].object;
    assert_eq!(o.geometry, Shape::Point([55.89076, 53.41596]));
    assert_eq!(o.observed, Some(time("2026-12-22T00:13:00Z")));
    assert_eq!(o.category.as_deref(), Some("nominal"));
    assert_eq!(o.props["frp"], 4.04);
    assert_eq!(get(4).read, 0); // a head only

    let metar = get(5);
    let o = &metar.records[0].object;
    assert_eq!(o.id, "ZWWW");
    // Not a number: stays a text, and null is nothing.
    assert_eq!(o.props["wind_direction"], "VRB");
    assert_eq!(o.props["visibility_metres"], "10000+");
    assert_eq!(o.props["clouds"], "CAVOK");
    assert_eq!(o.props["wind_speed"], 1.0);
    assert!(!o.props.contains_key("wind_gust"));

    let air = get(6);
    assert!(!air.records.is_empty() && air.dropped["filtered"] > 0);
    let kept = air.records.len() as u64 + air.dropped.values().sum::<u64>();
    assert_eq!(kept, air.read);
    let o = &air.records[0].object;
    assert_eq!(o.id, "89403");
    assert_eq!(
        (&o.props["pm25"], &o.props["pm10"]),
        (&16.8.into(), &21.4.into())
    );
    assert_eq!(o.category.as_deref(), Some("pm15"));
}

const GML: &str = r#"<?xml version="1.0"?>
<wfs:FeatureCollection xmlns:wfs="http://www.opengis.net/wfs/2.0" numberMatched="2">
 <wfs:member><r:road gml:id="road.1"><r:name>A &amp; B</r:name><r:geom>
  <gml:MultiCurve srsName="urn:ogc:def:crs:EPSG::4326"><gml:curveMember><gml:LineString>
   <gml:posList srsDimension="3">43.2 76.9 700 43.3 77.0 710</gml:posList>
  </gml:LineString></gml:curveMember></gml:MultiCurve></r:geom></r:road></wfs:member>
 <wfs:member><r:road gml:id="road.2"><r:geom>
  <gml:Polygon srsName="http://www.opengis.net/def/crs/OGC/1.3/CRS84">
   <gml:exterior><gml:LinearRing><gml:pos>70 50</gml:pos><gml:pos>71 50</gml:pos><gml:pos>71 51</gml:pos><gml:pos>70 50</gml:pos></gml:LinearRing></gml:exterior>
   <gml:interior><gml:LinearRing><gml:posList>70.7 50.2 70.8 50.2 70.8 50.3 70.7 50.2</gml:posList></gml:LinearRing></gml:interior>
  </gml:Polygon></r:geom></r:road></wfs:member>
</wfs:FeatureCollection>"#;

const GML2: &str = r#"<wfs:FeatureCollection><gml:boundedBy><gml:Box srsName="http://www.opengis.net/gml/srs/epsg.xml#4326"><gml:coordinates>1,1 2,2</gml:coordinates></gml:Box></gml:boundedBy>
 <gml:featureMember><r:p fid="p.1"><r:n>x</r:n><r:g><gml:Point><gml:coordinates decimal="," cs=";" ts=" ">76,9;43,2</gml:coordinates></gml:Point></r:g></r:p></gml:featureMember>
 <gml:featureMember><r:p fid="p.2"><r:g><gml:Point><gml:coord><gml:X>76.9</gml:X><gml:Y>43.2</gml:Y></gml:coord></gml:Point></r:g></r:p></gml:featureMember>
</wfs:FeatureCollection>"#;

const KML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><kml xmlns="http://www.opengis.net/kml/2.2"><Document><name>D</name><Folder>
 <Placemark><name>Точка</name><TimeStamp><when>2026-12-23T10:00:00Z</when></TimeStamp>
  <ExtendedData><Data name="speed"><value>12,5</value></Data><SchemaData><SimpleData name="code">K7</SimpleData></SchemaData></ExtendedData>
  <Point><coordinates> 76.9,43.2,700 </coordinates></Point></Placemark>
 <Placemark><name>Area</name><MultiGeometry><Polygon><outerBoundaryIs><LinearRing><coordinates>70,50 71,50 71,51 70,50</coordinates></LinearRing></outerBoundaryIs>
  <innerBoundaryIs><LinearRing><coordinates>70.7,50.2 70.8,50.2 70.8,50.3 70.7,50.2</coordinates></LinearRing></innerBoundaryIs></Polygon></MultiGeometry></Placemark>
 <Placemark><name>None</name></Placemark></Folder></Document></kml>"#;

const GPX: &str = r#"<gpx version="1.1"><wpt lat="43.2" lon="76.9"><ele>700</ele><time>2026-12-23T10:00:00Z</time><name>W</name></wpt>
 <trk><name>T</name><trkseg><trkpt lat="43" lon="76"/><trkpt lat="43.1" lon="76.1"/></trkseg><trkseg><trkpt lat="44" lon="77"/><trkpt lat="44.1" lon="77.1"/></trkseg><trkseg><trkpt lat="1" lon="1"/></trkseg></trk>
 <rte><name>R</name><rtept lat="43" lon="76"/><rtept lat="43.1" lon="76.1"/></rte></gpx>"#;

const RSS: &str = r#"<rss xmlns:geo="g" xmlns:georss="r"><channel><title>All</title>
 <item><title>Flood &#8212; KZ</title><geo:Point><geo:lat>50.1</geo:lat><geo:long>70.2</geo:long></geo:Point><georss:point>50.1 70.2</georss:point><guid isPermaLink="false">F1</guid><pubDate>Wed, 23 Dec 2026 10:00:00 GMT</pubDate></item>
 <item><title><![CDATA[<b>two</b>]]></title><guid isPermaLink="false">F2</guid></item></channel></rss>"#;

#[test]
fn wfs_with_gml() {
    let map = m(r#"id = "@id"
        name = { ru = "name" }"#);
    let r = ok(Format::Wfs, GML, &map);
    assert_eq!(r.records.len(), 2, "{:?}", r.dropped);
    // Latitude came first and there were heights.
    let line = Shape::LineString(vec![[76.9, 43.2], [77.0, 43.3]]);
    assert_eq!(r.records[0].object.geometry, line);
    assert_eq!(r.records[0].object.id, "road.1");
    assert_eq!(r.records[0].object.names["ru"], "A & B");
    let Shape::Polygon(rings) = &r.records[1].object.geometry else {
        panic!()
    };
    assert_eq!((rings.len(), rings[0][1]), (2, [71.0, 50.0]));

    let r = ok(Format::Wfs, GML2, &m(r#"id = "@fid""#));
    assert_eq!(r.records.len(), 2, "{:?}", r.dropped);
    for o in &r.records {
        assert_eq!(o.object.geometry, Shape::Point([76.9, 43.2]));
    }
    // The order of the axes follows the name of the system.
    let point = |srs: &str| {
        let body = format!(
            "<c:FeatureCollection><c:member><p><g><gml:Point{srs}><gml:pos>43 77</gml:pos></gml:Point></g></p></c:member></c:FeatureCollection>"
        );
        read(Format::Wfs, body.as_bytes(), &Mapping::default())
            .map(|r| r.records[0].object.geometry.clone())
    };
    let at = |srs| point(srs).unwrap();
    let right = Shape::Point([77.0, 43.0]);
    assert_eq!(at(r#" srsName="urn:ogc:def:crs:EPSG:6.9:4326""#), right);
    let uri = r#" srsName="http://www.opengis.net/def/crs/EPSG/0/4326""#;
    assert_eq!(at(uri), right);
    assert_eq!(at(r#" srsName="EPSG:4326""#), right);
    let old = r#" srsName="http://www.opengis.net/gml/srs/epsg.xml#4326""#;
    assert_eq!(at(old), Shape::Point([43.0, 77.0]));
    for unknown in ["", r#" srsName="EPSG:3857""#, r#" srsName="EPSG:32642""#] {
        assert_eq!(point(unknown).unwrap_err().code(), "bad_crs", "{unknown}");
    }
    let empty = r#"<wfs:FeatureCollection numberReturned="0"/>"#;
    assert_eq!(ok(Format::Wfs, empty, &map).read, 0);
    let error = r#"<ows:ExceptionReport><ows:Exception exceptionCode="InvalidParameterValue"><ows:ExceptionText>key=s3cret</ows:ExceptionText></ows:Exception></ows:ExceptionReport>"#;
    let e = read(Format::Wfs, error.as_bytes(), &map).unwrap_err();
    assert!(matches!(&e, FormatError::Service(c) if c == "InvalidParameterValue"));
    assert!(!e.to_string().contains("s3cret"));
    let json = sample("usgs_earthquakes.geojson");
    assert_eq!(ok(Format::Wfs, json, &Mapping::default()).records.len(), 5);
}

#[test]
fn kml_gpx_and_feeds() {
    let map = m(r#"name = { ru = "name" }
        props = [{ id = "v", path = "speed", unit = "m/s", names = {} }, { id = "c", path = "code", names = {} }]"#);
    let r = ok(Format::Kml, KML, &map);
    assert_eq!((r.read, dropped(&r)), (3, vec![("no_geometry", 1)]));
    let o = &r.records[0].object;
    assert_eq!(o.geometry, Shape::Point([76.9, 43.2]));
    assert_eq!(o.observed, Some(time("2026-12-23T10:00:00Z")));
    assert_eq!((&o.props["v"], &o.props["c"]), (&12.5.into(), &"K7".into()));
    assert!(matches!(&r.records[1].object.geometry, Shape::Polygon(p) if p.len() == 2));

    let r = ok(Format::Gpx, GPX, &Mapping::default());
    assert_eq!(r.records.len(), 3);
    assert_eq!(r.records[0].object.names["und"], "W");
    assert_eq!(
        r.records[0].object.observed,
        Some(time("2026-12-23T10:00Z"))
    );
    assert!(matches!(&r.records[1].object.geometry, Shape::MultiLineString(l) if l.len() == 2));
    assert!(matches!(&r.records[2].object.geometry, Shape::LineString(l) if l.len() == 2));

    let map = m(r#"records = "channel.item"
        id = "guid"
        lon = "Point.long"
        lat = "geo:Point.geo:lat"
        observed = ["pubDate"]
        observed_format = "rfc2822"
        name = { en = "title" }"#);
    let r = ok(Format::Xml, RSS, &map);
    assert_eq!(dropped(&r), [("no_geometry", 1)]);
    let o = &r.records[0].object;
    assert_eq!(
        (o.id.as_str(), o.names["en"].as_str()),
        ("F1", "Flood — KZ")
    );
    assert_eq!(o.observed, Some(time("2026-12-23T10:00Z")));
    let map = m(r#"geometry = "georss:point""#);
    let r = ok(Format::Xml, RSS, &map);
    assert_eq!(r.records[0].object.geometry, Shape::Point([70.2, 50.1]));
    assert_eq!(code(Format::Xml, "<a><b/></a>", &map), "no_records");
    assert_eq!(
        code(Format::Kml, "<html><body/></html>", &map),
        "no_records"
    );
}

#[test]
fn xml_defines_and_loads_nothing() {
    let map = m(r#"records = "r"
        id = "id"
        lon = "@x"
        lat = "@y""#);
    let bomb = r#"<!DOCTYPE d [<!ENTITY a "xxxxxxxxxx"><!ENTITY b "&a;&a;&a;">]><d><r x="1" y="2"><id>&b;</id></r></d>"#;
    assert_eq!(code(Format::Xml, bomb, &map), "bad_format");
    let file = r#"<!DOCTYPE d [<!ENTITY f SYSTEM "file:///etc/passwd">]><d><r x="1" y="2"><id>&f;</id></r></d>"#;
    assert_eq!(code(Format::Xml, file, &map), "bad_format");
    let plain = r#"<!DOCTYPE d SYSTEM "http://169.254.169.254/x.dtd"><d><r x="1" y="2"><id>a&nbsp;&#x41;</id></r></d>"#;
    let r = ok(Format::Xml, plain, &map);
    assert_eq!(r.records[0].object.id, "a&nbsp;A");
    let deep = "<a>".repeat(100_000);
    assert_eq!(code(Format::Xml, &deep, &map), "too_large");
    let deep = format!("<d><r>{deep}");
    assert_eq!(code(Format::Xml, deep, &map), "too_large");
    assert_eq!(code(Format::Xml, "<d><r></d>", &map), "bad_format");
    assert_eq!(code(Format::Xml, "Invalid key.", &map), "bad_format");
}

#[test]
fn json_lists_anywhere() {
    let map = m(r#"records = "data.items"
        id = "id"
        lon = "p.0"
        lat = "p.1""#);
    let body = r#"{"meta":{"items":[1]},"data":{"n":1,"items":[{"id":7,"p":["76,9","43.2"]},{"id":8,"p":["x",1]},{"id":9}, 5]}}"#;
    let r = ok(Format::Json, body, &map);
    assert_eq!(r.records[0].object.id, "7");
    assert_eq!(r.records[0].object.geometry, Shape::Point([76.9, 43.2]));
    assert_eq!(dropped(&r), [("bad_coordinates", 1), ("no_geometry", 2)]);
    for empty in [r#"{"data":{"items":[]}}"#, r#"{"data":{"items":null}}"#] {
        assert_eq!(ok(Format::Json, empty, &map).read, 0);
    }
    for none in [r#"{"error":"bad key"}"#, "[]", r#"{"data":"no"}"#, "3"] {
        assert_eq!(code(Format::Json, none, &map), "no_records", "{none}");
    }
    for broken in [
        "",
        "{",
        r#"{"data":{"items":[{"id":1"#,
        "<html>",
        r#"{"data":1} x"#,
    ] {
        assert_eq!(code(Format::Json, broken, &map), "bad_format", "{broken}");
    }
    // A value on every line.
    let flat = m(r#"id = "id"
        lon = "x"
        lat = "y""#);
    let lines = "{\"id\":1,\"x\":1,\"y\":2}\n{\"id\":2,\"x\":1,\"y\":2}\n";
    assert_eq!(ok(Format::Json, lines, &flat).records.len(), 2);
    let deep = "[".repeat(100_000);
    assert_eq!(code(Format::Json, deep, &flat), "bad_format");
}

#[test]
fn geojson_shapes() {
    let one = |g: &str| {
        let body = format!(r#"{{"type":"Feature","properties":null,"geometry":{g}}}"#);
        let r = ok(Format::Geojson, body, &Mapping::default());
        match r.records.into_iter().next() {
            Some(o) => Ok(o.object.geometry),
            None => Err(r.dropped.into_keys().next().unwrap()),
        }
    };
    let open = r#"{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1]]]}"#;
    let ring = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0]];
    assert_eq!(one(open), Ok(Shape::Polygon(vec![ring])));
    let single = r#"{"type":"MultiPoint","coordinates":[[1,2,300]]}"#;
    assert_eq!(one(single), Ok(Shape::Point([1.0, 2.0])));
    for (g, why) in [
        ("null", "no_geometry"),
        (r#"{"type":"Point","coordinates":[]}"#, "no_geometry"),
        (r#"{"type":"Point","coordinates":[1]}"#, "bad_geometry"),
        (
            r#"{"type":"Point","coordinates":["a",1]}"#,
            "bad_coordinates",
        ),
        (
            r#"{"type":"Point","coordinates":[43,776]}"#,
            "bad_coordinates",
        ),
        (
            r#"{"type":"LineString","coordinates":[[1,1]]}"#,
            "bad_geometry",
        ),
        (
            r#"{"type":"Polygon","coordinates":[[[0,0],[1,1]]]}"#,
            "bad_geometry",
        ),
        (r#"{"type":"Polygon","coordinates":[[]]}"#, "bad_geometry"),
        (
            r#"{"type":"MultiPoint","coordinates":[[1,1],[2,2]]}"#,
            "multipoint",
        ),
        (
            r#"{"type":"GeometryCollection","geometries":[{"type":"GeometryCollection","geometries":[]}]}"#,
            "geometry_collection",
        ),
        (r#"{"type":"Circle","coordinates":[1,1]}"#, "bad_geometry"),
    ] {
        assert_eq!(one(g), Err(why.into()), "{g}");
    }
    let map = Mapping::default();
    let crs = |name: &str| {
        format!(
            r#"{{"type":"FeatureCollection","features":[{{"type":"Feature","geometry":{{"type":"Point","coordinates":[1,2]}}}}],"crs":{{"type":"name","properties":{{"name":"{name}"}}}}}}"#
        )
    };
    let good = crs("urn:ogc:def:crs:OGC:1.3:CRS84");
    assert_eq!(ok(Format::Geojson, good, &map).records.len(), 1);
    let foreign = crs("urn:ogc:def:crs:EPSG::3857");
    assert_eq!(code(Format::Geojson, foreign, &map), "bad_crs");
    for none in ["{}", r#"{"type":"FeatureCollection"}"#] {
        assert_eq!(code(Format::Geojson, none, &map), "no_records");
    }
    let e = r#"{"version":"2.0.0","exceptions":[{"code":"NoApplicableCode","text":"x"}]}"#;
    assert_eq!(code(Format::Geojson, e, &map), "service_error");
    // `type` of a feature is not a property, `id` is found in both places.
    let map = m(r#"id = "id"
        category = "type""#);
    let body = r#"[{"type":"Feature","id":5,"geometry":{"type":"Point","coordinates":[1,2]},"properties":{"type":"school"}}]"#;
    let r = ok(Format::Geojson, body, &map);
    assert_eq!(r.records[0].object.id, "5");
    assert_eq!(r.records[0].object.category.as_deref(), Some("school"));
}

#[test]
fn csv_as_it_comes() {
    let map = m(r#"lon = "Долгота"
        lat = "широта"
        name = { ru = "Название" }
        props = [{ id = "n", path = "Кол-во, шт.", scale = 2.0, names = {} }]"#);
    let text = "Название;Широта;Долгота;Кол-во, шт.\r\n\"Школа; №1\";43,238949;76,889709;1 500\r\n;;;\r\nБез места;;;3\r\nКороткая;43.2\r\n";
    let check = |data: &[u8]| {
        let r = ok(Format::Csv, data, &map);
        assert_eq!(r.records.len(), 1);
        let o = &r.records[0].object;
        assert_eq!(o.names["ru"], "Школа; №1");
        assert_eq!(o.geometry, Shape::Point([76.889709, 43.238949]));
        assert_eq!(o.props["n"], 3000.0);
        assert_eq!(dropped(&r), [("bad_coordinates", 1), ("no_geometry", 1)]);
    };
    check(text.as_bytes());
    check(format!("\u{feff}{text}").as_bytes());
    let cp1251: Vec<u8> = text
        .chars()
        .map(|c| (0..=255).find(|b| windows_1251(*b) == c).unwrap())
        .collect();
    assert!(std::str::from_utf8(&cp1251).is_err());
    check(&cp1251);
    let mut utf16 = vec![0xff, 0xfe];
    text.encode_utf16()
        .for_each(|u| utf16.extend(u.to_le_bytes()));
    check(&utf16);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut gz, text.as_bytes()).unwrap();
    check(&gz.finish().unwrap());
    // One damaged byte does not turn the text into another encoding.
    let mut damaged = "имя\tlon\tlat\nСтанция\t1\t2\nЕщё\t1\t2\n"
        .as_bytes()
        .to_vec();
    let at = damaged.len() - 7;
    damaged[at] = 0xff;
    assert!(to_utf8(&damaged).contains("Станция"));
    // An answer that is a message and not a table.
    assert_eq!(code(Format::Csv, "Invalid MAP_KEY.", &map), "bad_mapping");
    assert_eq!(code(Format::Csv, "", &map), "no_records");
    // Without a mapping the usual columns are used.
    let r = ok(Format::Csv, "Name,LAT,Lng\nA,43,77\n", &Mapping::default());
    assert_eq!(r.records[0].object.geometry, Shape::Point([77.0, 43.0]));
    assert_eq!(r.records[0].object.names["und"], "A");
}

/// Tables write -99 where they know nothing.
#[test]
fn what_is_not_known_is_not_shown() {
    let map = m(r#"lon = "x"
        lat = "y"
        missing = ["-99", "-"]
        [[props]]
        id = "h"
        path = "h"
        unit = "m"
        names = { en = "Height" }
        [[props]]
        id = "t"
        path = "t"
        names = { en = "Till" }"#);
    let body = r#"[{"x":1,"y":2,"h":-99,"t":"-"},{"x":1,"y":3,"h":"-99","t":"1990"},
        {"x":1,"y":4,"h":-99.0,"t":-9}]"#;
    let r = ok(Format::Json, body, &map);
    let props: Vec<_> = r
        .records
        .iter()
        .map(|r| serde_json::json!(r.object.props))
        .collect();
    assert_eq!(
        props,
        [
            serde_json::json!({}),
            serde_json::json!({"t": "1990"}),
            serde_json::json!({"t": -9})
        ]
    );
}

#[test]
fn mapping_of_values() {
    let mut map = m(r#"lat_lon = "at"
        address = ["city", "street"]
        category = "kind"
        category_values = { "Больница" = "hospital" }
        latest_by = "s"
        observed = ["t"]
        observed_format = "unix""#);
    map.only = [("closed".into(), vec!["false".into(), String::new()])].into();
    map.props = vec![Prop {
        id: "v".into(),
        path: "v".into(),
        names: Default::default(),
        unit: None,
        scale: Some(0.1),
        code: None,
    }];
    let body = r#"[
      {"at":"51.117469,71.428171","s":"a","t":1700000000,"kind":"больница","v":"3","closed":false},
      {"at":"51.2,71.5","s":"a","t":1700000500,"kind":"new","v":3},
      {"at":"51.3,71.6","s":"a","t":1700000400},
      {"at":"51.3,71.6","s":"b","closed":true},
      {"at":null,"city":"Алматы","street":"Абая 1","s":"c"},
      {"at":"nowhere","s":"d"},
      {"at":"51,71","s":"e","t":"soon"},
      {"at":"51,71","s":"f","t":99999999999}]"#;
    let r = ok(Format::Json, body, &map);
    assert_eq!(
        dropped(&r),
        [
            ("bad_coordinates", 1),
            ("bad_time", 2),
            ("filtered", 1),
            ("superseded", 2)
        ]
    );
    let first = &r.records[0];
    assert_eq!(first.object.observed, Some(1_700_000_500));
    assert_eq!(first.object.category.as_deref(), Some("other"));
    assert_eq!(first.object.props["v"], 0.3); // not 0.30000000000000004
    assert_eq!(first.latest.as_deref(), Some("a"));
    let far = &r.records[1];
    assert_eq!(far.address.as_deref(), Some("Алматы, Абая 1"));
    assert!(matches!(far.object.geometry, Shape::Point([x, _]) if x.is_nan()));
    // The id is the same next time and another for another record.
    let again = ok(Format::Json, body, &map);
    assert_eq!(again.records[1].object.id, far.object.id);
    assert_ne!(first.object.id, far.object.id);

    let mut map = m("lon = \"x\"\nlat = \"y\"\ncategory = \"c\"");
    map.classes = Some(NumberClasses {
        path: "m".into(),
        steps: vec![
            (0.0, "low".into()),
            (3.0, "mid".into()),
            (5.0, "high".into()),
        ],
    });
    let body = r#"[{"x":1,"y":1,"m":"2.9"},{"x":1,"y":1,"m":3},{"x":1,"y":1,"m":99},{"x":1,"y":1,"m":-1},{"x":1,"y":1,"c":"own"}]"#;
    let r = ok(Format::Json, body, &map);
    let classes: Vec<_> = r
        .records
        .iter()
        .map(|o| o.object.category.as_deref())
        .collect();
    assert_eq!(
        classes,
        [Some("low"), Some("mid"), Some("high"), None, Some("own")]
    );
    for bad in ["", "a[", "a[]", "a..b", "a.[=x]"] {
        let map = Mapping {
            lon: Some(bad.into()),
            ..Mapping::default()
        };
        assert_eq!(code(Format::Json, "[]", &map), "bad_mapping", "{bad}");
    }
}

#[test]
fn times() {
    let t = record::parse_time;
    let noon = 1_798_027_200;
    for (s, f) in [
        ("2026-12-23T12:00:00Z", None),
        ("2026-12-23T17:00:00+05:00", Some("rfc3339")),
        ("2026-12-23T17:00+0500", Some("rfc3339")),
        ("2026-12-23 12:00", Some("rfc3339")),
        ("1798027200", None),
        ("1798027200000", None),
        ("1798027200.9", Some("unix")),
        ("1798027200000", Some("unix_ms")),
        ("23.12.2026 12:00", Some("%d.%m.%Y %H:%M")),
        ("Wed, 23 Dec 2026 12:00:00 +0000", Some("rfc2822")),
    ] {
        assert_eq!(t(s, f), Some(noon), "{s} {f:?}");
    }
    assert_eq!(t("23.12.2026", Some("%d.%m.%Y")), Some(noon - 43_200));
    for (s, f) in [
        ("", None),
        ("yesterday", None),
        ("2026-13-01", None),
        ("1e30", Some("unix")),
        ("NaN", Some("unix")),
        ("0001-01-01T00:00:00Z", None),
        ("2026", Some("%Q%")),
    ] {
        assert_eq!(t(s, f), None, "{s} {f:?}");
    }
    // FIRMS without the zeros in front.
    let map = m(r#"lon = "x"
        lat = "y"
        observed = ["d", "t"]
        observed_format = "%Y-%m-%d %H%M""#);
    let csv = "x,y,d,t\n1,1,2026-12-23,13\n1,1,2026-12-23,0\n1,1,2026-12-23,945\n1,1,2026-12-23,\n";
    let r = ok(Format::Csv, csv, &map);
    let midnight = noon - 43_200;
    let times: Vec<_> = r
        .records
        .iter()
        .map(|o| o.object.observed.unwrap() - midnight)
        .collect();
    assert_eq!(times, [13 * 60, 0, 9 * 3600 + 45 * 60]);
    assert_eq!(dropped(&r), [("bad_time", 1)]);
}

#[test]
fn wkt_and_wkb_in_a_field() {
    let map = m(r#"geometry = "g""#);
    let one = |g: &str| {
        let r = ok(
            Format::Json,
            serde_json::json!([{ "g": g }]).to_string(),
            &map,
        );
        match r.records.into_iter().next() {
            Some(o) => Ok(o.object.geometry),
            None => Err(r.dropped.into_keys().next().unwrap()),
        }
    };
    let at = || Ok(Shape::Point([76.9, 43.2]));
    assert_eq!(one("POINT(76.9 43.2)"), at());
    assert_eq!(one("SRID=4326; Point Z (76.9 43.2 700)"), at());
    assert_eq!(one("MULTIPOINT((76.9 43.2))"), at());
    assert_eq!(one(r#"{"type":"Point","coordinates":[76.9,43.2]}"#), at());
    let mut wkb = vec![1, 1, 0, 0, 0];
    wkb.extend(76.9f64.to_le_bytes());
    wkb.extend(43.2f64.to_le_bytes());
    let hex: String = wkb.iter().map(|b| format!("{b:02X}")).collect();
    assert_eq!(one(&hex), at());
    let area = one(
        "MULTIPOLYGON (((0 0, 1 0, 1 1, 0 0), (0.5 0.2, 0.6 0.2, 0.6 0.3, 0.5 0.2)), ((5 5, 6 5, 6 6, 5 5)))",
    );
    assert!(matches!(area, Ok(Shape::MultiPolygon(p)) if p.len() == 2 && p[0].len() == 2));
    let lines = one("MULTILINESTRING((0 0,1 1),(2 2,3 3))");
    assert!(matches!(lines, Ok(Shape::MultiLineString(l)) if l.len() == 2));
    for (g, why) in [
        ("POINT(8560000 5340000)", "bad_coordinates"),
        ("POINT(nan 1)", "bad_coordinates"),
        ("POINT EMPTY", "bad_geometry"),
        ("POINT(1 2", "bad_geometry"),
        ("POINT(1 2) x", "bad_geometry"),
        ("POINT(1)", "bad_geometry"),
        ("LINESTRING(1 1)", "bad_geometry"),
        ("GEOMETRYCOLLECTION(POINT(1 2))", "geometry_collection"),
        ("Алматы", "bad_geometry"),
        ("(((((((", "bad_geometry"),
    ] {
        assert_eq!(one(g), Err(why.into()), "{g}");
    }
}

#[test]
fn another_system_everywhere_is_an_error() {
    let map = m(r#"geometry = "g""#);
    let foreign = r#"{"g":"SRID=3857;POINT(1 2)"}"#;
    assert_eq!(code(Format::Json, foreign, &map), "bad_crs");
    let mixed = format!(r#"[{foreign},{{"g":"POINT(1 2)"}}]"#);
    assert_eq!(dropped(&ok(Format::Json, mixed, &map)), [("bad_crs", 1)]);
}

/// `(id, lon, lat)` with the given metadata and compression.
fn geoparquet(geo: Option<&str>, rows: &[(&str, f64, f64)]) -> Vec<u8> {
    use ::parquet::basic::Compression;
    use ::parquet::data_type::{ByteArray, ByteArrayType, Int64Type};
    use ::parquet::file::metadata::KeyValue;
    use ::parquet::file::{properties::WriterProperties, writer::SerializedFileWriter};
    let schema = "message s { REQUIRED BYTE_ARRAY id (STRING); REQUIRED BYTE_ARRAY geometry; REQUIRED INT64 t (TIMESTAMP(MILLIS,true)); }";
    let schema = ::parquet::schema::parser::parse_message_type(schema).unwrap();
    let meta = geo.map(|g| vec![KeyValue::new("geo".into(), g.to_owned())]);
    let props = WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .set_key_value_metadata(meta)
        .build();
    let mut out = Vec::new();
    let mut w = SerializedFileWriter::new(&mut out, schema.into(), props.into()).unwrap();
    let mut g = w.next_row_group().unwrap();
    let texts: Vec<_> = rows.iter().map(|r| ByteArray::from(r.0)).collect();
    let points = rows.iter().map(|(_, x, y)| {
        let mut p = vec![1, 1, 0, 0, 0];
        p.extend(x.to_le_bytes());
        p.extend(y.to_le_bytes());
        ByteArray::from(p)
    });
    for column in [texts, points.collect()] {
        let mut c = g.next_column().unwrap().unwrap();
        let typed = c.typed::<ByteArrayType>();
        typed.write_batch(&column, None, None).unwrap();
        c.close().unwrap();
    }
    let mut c = g.next_column().unwrap().unwrap();
    let times = vec![1_798_027_200_000; rows.len()];
    c.typed::<Int64Type>()
        .write_batch(&times, None, None)
        .unwrap();
    c.close().unwrap();
    g.close().unwrap();
    w.close().unwrap();
    out
}

const GEO: &str = r#"{"version":"1.1.0","primary_column":"geometry","columns":{"geometry":{"encoding":"WKB","geometry_types":["Point"]}}}"#;

#[test]
fn geoparquet_files() {
    let rows = [("a", 76.9, 43.2), ("b", 500.0, 1.0)];
    let map = m(r#"id = "id"
        observed = ["t"]"#);
    let r = ok(Format::Geoparquet, geoparquet(Some(GEO), &rows), &map);
    assert_eq!((r.read, dropped(&r)), (2, vec![("bad_geometry", 1)]));
    let o = &r.records[0].object;
    assert_eq!(
        (o.id.as_str(), &o.geometry),
        ("a", &Shape::Point([76.9, 43.2]))
    );
    assert_eq!(o.observed, Some(1_798_027_200));
    let crs = |id: &str| GEO.replace(r#""encoding""#, &format!(r#""crs":{id},"encoding""#));
    for good in [
        r#"{"id":{"authority":"OGC","code":"CRS84"}}"#,
        r#"{"id":{"authority":"EPSG","code":4326}}"#,
    ] {
        let file = geoparquet(Some(&crs(good)), &rows);
        assert_eq!(ok(Format::Geoparquet, file, &map).records.len(), 1);
    }
    for bad in ["null", r#"{"id":{"authority":"EPSG","code":3857}}"#, "{}"] {
        let file = geoparquet(Some(&crs(bad)), &rows);
        assert_eq!(code(Format::Geoparquet, file, &map), "bad_crs");
    }
    // Without the metadata the mapping has to name the column.
    let plain = geoparquet(None, &rows);
    let r = ok(Format::Geoparquet, &plain, &m(r#"geometry = "geometry""#));
    assert_eq!(r.records.len(), 1);
    let wrong = m(r#"geometry = "shape""#);
    assert_eq!(code(Format::Geoparquet, &plain, &wrong), "bad_mapping");
}

#[test]
fn limits() {
    let map = Mapping::default();
    let small = Limits {
        records: 4,
        vertices: 3,
        ..Limits::default()
    };
    let body = sample("usgs_earthquakes.geojson");
    let e = read_within(Format::Geojson, &body, &map, &small).unwrap_err();
    assert_eq!(e.code(), "too_many_records");
    let line = r#"{"type":"LineString","coordinates":[[1,1],[2,2],[3,3],[4,4]]}"#;
    let r = read_within(Format::Geojson, line.as_bytes(), &map, &small).unwrap();
    assert_eq!(dropped(&r), [("too_many_vertices", 1)]);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    std::io::Write::write_all(&mut gz, &vec![b' '; 3_000_000]).unwrap();
    let bomb = gz.finish().unwrap();
    let tight = Limits {
        bytes: 1_000_000,
        ..Limits::default()
    };
    let e = read_within(Format::Csv, &bomb, &map, &tight).unwrap_err();
    assert_eq!(e.code(), "too_large");
}

/// Small answers that would take gigabytes or hours.
#[test]
fn hostile_answers_are_refused_early() {
    let map = Mapping::default();
    let refused = |f, d: &[u8]| {
        assert_eq!(read(f, d, &map).unwrap_err().code(), "too_large");
        inspect(f, d, &map);
    };
    // Lists and objects of a few bytes each.
    let many = |one: &str, n: usize| vec![one; n].join(",");
    let list = format!(r#"[{{"lat":1,"lon":1,"x":[{}]}}]"#, many("0", 9_000_000));
    refused(Format::Json, list.as_bytes());
    let maps = format!(r#"{{"x":[{}]}}"#, many(r#"{"":0}"#, 500_000));
    refused(Format::Json, maps.as_bytes());
    refused(Format::Geojson, maps.as_bytes());
    let xml = format!("<r><item>{}</item></r>", "<a/>".repeat(3_000_000));
    refused(Format::Xml, xml.as_bytes());
    // Names that are copied for every record.
    let long = "n".repeat(200_000);
    refused(Format::Csv, format!("lat,lon,{long}\n1,1,1\n").as_bytes());
    refused(Format::Xml, format!("<{long}><item/></{long}>").as_bytes());
}

/// Ordinary records of the largest size stay.
#[test]
fn large_records_are_read() {
    let points: Vec<_> = (0..200_000)
        .map(|i| format!("[{}.123456,50.1]", i % 170))
        .collect();
    let line = format!(
        r#"{{"type":"Feature","geometry":{{"type":"LineString","coordinates":[{}]}}}}"#,
        points.join(",")
    );
    let r = ok(Format::Geojson, line, &Mapping::default());
    assert_eq!(r.records.len(), 1);
    let point =
        r#"<trkpt lat="50.1" lon="70.2"><ele>1</ele><time>2026-01-01T00:00:00Z</time></trkpt>"#;
    let gpx = format!(
        "<gpx><trk><trkseg>{}</trkseg></trk></gpx>",
        point.repeat(200_000)
    );
    let r = ok(Format::Gpx, gpx, &Mapping::default());
    assert_eq!(r.records.len(), 1);
}

#[test]
fn geoparquet_with_false_sizes() {
    let map = m(r#"id = "id""#);
    let file = geoparquet(Some(GEO), &[("a", 76.9, 43.2)]);
    // The first page: its type, the size, the packed size; each a field of
    // Thrift with a number of one byte here.
    let head = &file[4..9];
    assert_eq!((head[0], head[2], head[4]), (0x15, 0x15, 0x15), "{head:?}");
    // Almost 2 GB. Only this header matters, so the offsets may be wrong.
    let bad = [&file[..7], &[0xfe, 0xff, 0xff, 0xff, 0x0f], &file[8..]].concat();
    let e = read(Format::Geoparquet, &bad, &map).unwrap_err();
    assert_eq!(e.code(), "too_large");
    // One long text of the dictionary in very many rows.
    let long = "я".repeat(500_000);
    let rows = vec![(long.as_str(), 1.0, 2.0); 1000];
    let file = geoparquet(Some(GEO), &rows);
    assert!(file.len() < 3_000_000);
    assert_eq!(code(Format::Geoparquet, file, &map), "too_large");
}

/// One row with a list: the same text `n` times.
fn parquet_list(text: &str, n: usize) -> Vec<u8> {
    use ::parquet::data_type::{ByteArray, ByteArrayType};
    use ::parquet::file::writer::SerializedFileWriter;
    let schema = "message s { REPEATED BYTE_ARRAY tags (STRING); }";
    let schema = ::parquet::schema::parser::parse_message_type(schema).unwrap();
    let mut out = Vec::new();
    let mut w = SerializedFileWriter::new(&mut out, schema.into(), Default::default()).unwrap();
    let mut g = w.next_row_group().unwrap();
    let mut c = g.next_column().unwrap().unwrap();
    let rep: Vec<i16> = (0..n).map(|i| i16::from(i > 0)).collect();
    let values = vec![ByteArray::from(text); n];
    c.typed::<ByteArrayType>()
        .write_batch(&values, Some(&vec![1; n]), Some(&rep))
        .unwrap();
    c.close().unwrap();
    g.close().unwrap();
    w.close().unwrap();
    out
}

#[test]
fn a_list_in_one_row_has_the_same_limit() {
    let map = Mapping::default();
    let mut rows = 0;
    let file = parquet_list("short", 1000);
    super::parquet::records(&file, None, &Limits::default(), &mut |r, _| {
        rows += r["tags"].as_array().unwrap().len();
        Ok(true)
    })
    .unwrap();
    assert_eq!(rows, 1000);
    // 5 GB in a file of a few megabytes.
    let file = parquet_list(&"a".repeat(1_000_000), 5000);
    assert!(file.len() < 5_000_000, "{}", file.len());
    assert_eq!(code(Format::Geoparquet, file, &map), "too_large");
}

/// The size in the directory of the archive is enough to refuse.
#[test]
fn a_large_kmz_is_not_unpacked() {
    let mut z = b"PK\x03\x04".to_vec();
    z.resize(30, 0);
    let at = z.len() as u32;
    let mut head = b"PK\x01\x02".to_vec();
    head.resize(46, 0);
    head[10] = 8;
    head[24..28].copy_from_slice(&200_000_000u32.to_le_bytes());
    head[28] = 5;
    head.extend(b"a.kml");
    z.extend(head);
    let mut end = b"PK\x05\x06".to_vec();
    end.resize(22, 0);
    end[10] = 1;
    end[16..20].copy_from_slice(&at.to_le_bytes());
    z.extend(end);
    assert_eq!(code(Format::Kml, z, &Mapping::default()), "too_large");
}

#[test]
fn paths_for_the_form() {
    let look = |f, d: &[u8], map: &Mapping| inspect(f, d, map);
    let field = |i: &Inspect, path: &str| {
        let f = i.fields.iter().find(|f| f.path == path);
        f.unwrap_or_else(|| panic!("{path}: {:?}", i.fields))
            .sample
            .clone()
    };
    let empty = Mapping::default();
    let i = look(Format::Geojson, &sample("usgs_earthquakes.geojson"), &empty);
    assert_eq!(field(&i, "properties.mag"), "4.4");
    field(&i, "geometry.coordinates.2");
    assert!(i.records.is_empty());
    let i = look(Format::Json, &sample("sensor_community.json"), &empty);
    assert_eq!(field(&i, "location.longitude"), "73.21");
    assert_eq!(field(&i, "sensordatavalues.0.value"), "-13.73");
    let i = look(Format::Csv, &sample("firms_modis.csv"), &empty);
    assert_eq!(field(&i, "acq_time"), "0109");
    let nested = br#"{"meta":[{"k":1}],"data":{"rows":[{"a":{"b":1},"l":[{},{},{}]},{"a":2}]}}"#;
    let wrong = m(r#"records = "nothing.here""#);
    let i = look(Format::Json, nested, &wrong);
    assert_eq!(i.records, ["data.rows", "meta"]);
    assert_eq!(field(&i, "a.b"), "1");
    let i = look(Format::Json, nested, &m(r#"records = "meta""#));
    assert_eq!(field(&i, "k"), "1");
    let i = look(Format::Xml, RSS.as_bytes(), &empty);
    assert_eq!(i.records, ["rss.channel.item"]);
    assert_eq!(field(&i, "geo:Point.geo:lat"), "50.1");
    assert_eq!(field(&i, "guid.@isPermaLink"), "false");
    // What is shown can be used as it is.
    let map = Mapping {
        records: Some(i.records[0].clone()),
        lat: Some("geo:Point.geo:lat".into()),
        lon: Some("geo:Point.geo:long".into()),
        ..Mapping::default()
    };
    assert_eq!(ok(Format::Xml, RSS, &map).records.len(), 1);
    assert_eq!(look(Format::Json, b"<html>", &empty), Inspect::default());
}

#[test]
fn damaged_answers_do_not_panic() {
    let all = [
        Format::Json,
        Format::Geojson,
        Format::Csv,
        Format::Xml,
        Format::Kml,
        Format::Gpx,
        Format::Geoparquet,
        Format::Wfs,
        Format::Wms,
    ];
    let mut files: Vec<(Format, Vec<u8>, Mapping)> = REAL
        .iter()
        .map(|(id, file)| {
            let (format, mapping) = source(id);
            let mut data = sample(file);
            data.truncate(6000);
            (format, data, mapping)
        })
        .collect();
    let none = Mapping::default;
    files.extend([
        (Format::Wfs, GML.into(), none()),
        (Format::Wfs, GML2.into(), none()),
        (Format::Kml, KML.into(), none()),
        (Format::Gpx, GPX.into(), none()),
        (Format::Xml, RSS.into(), m(r#"geometry = "georss:point""#)),
    ]);
    let parquet = geoparquet(Some(GEO), &[("a", 1.0, 2.0), ("b", 3.0, 4.0)]);
    files.push((Format::Geoparquet, parquet, none()));
    // The decoder of Parquet panics inside, which is caught; no need to see it.
    let (hook, here) = (std::panic::take_hook(), std::thread::current().id());
    std::panic::set_hook(Box::new(move |p| {
        let decoder = p.location().is_some_and(|l| l.file().contains("/parquet-"));
        if std::thread::current().id() != here || !decoder {
            hook(p);
        }
    }));
    let mut seed = 1u32;
    let mut random = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        for (format, data, mapping) in &files {
            for other in all {
                let _ = read(other, data, mapping);
                let _ = inspect(other, data, mapping);
            }
            for _ in 0..150 {
                let cut = &data[..random() % (data.len() + 1)];
                let _ = read(*format, cut, mapping);
                let mut bad = data.clone();
                for _ in 0..1 + random() % 4 {
                    let at = random() % bad.len();
                    bad[at] = random() as u8;
                }
                let _ = read(*format, &bad, mapping);
                let _ = inspect(*format, &bad, mapping);
                let _ = wms::check_tile(&bad);
            }
        }
    }));
    drop(std::panic::take_hook());
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    out.extend(w.to_be_bytes());
    out.extend(h.to_be_bytes());
    out.extend(b"\x08\x06\0\0\0....\0\0\0\0IEND\xae\x42\x60\x82");
    out
}

#[test]
fn wms_tiles() {
    let raster = Raster {
        layer: "Flood 1,b".into(),
        min_zoom: 3,
        max_zoom: 6,
        ..crate::testing::raster("r").raster.unwrap()
    };
    let url = wms::tile_url(
        "https://e.org/ows?TIME=2026-12-22&layers=x",
        &raster,
        1,
        1,
        0,
    );
    assert_eq!(
        url,
        "https://e.org/ows?TIME=2026-12-22&service=WMS&request=GetMap&version=1.3.0&layers=Flood%201,b&styles=&crs=EPSG:3857&bbox=0.0000,0.0000,20037508.3428,20037508.3428&width=256&height=256&format=image/png&transparent=true"
    );
    let old = wms::tile_url(
        "https://e.org/ows?VERSION=1.1.1&format=image/jpeg",
        &raster,
        0,
        0,
        0,
    );
    assert!(old.contains("version=1.1.1") && old.contains("srs=EPSG:3857"));
    assert!(old.contains("format=image/jpeg") && !old.contains("image/png"));
    let xyz = wms::tile_url("https://e.org/{z}/{y}/{x}.png", &raster, 3, 5, 2);
    assert_eq!(xyz, "https://e.org/3/2/5.png");

    let list = wms::tiles(&raster, [46.0, 40.0, 88.0, 56.0]).unwrap();
    assert!((10..=400).contains(&list.len()), "{}", list.len());
    assert!(list.contains(&(3, 5, 2)) && list.contains(&(6, 45, 23)));
    assert_eq!(
        wms::tiles(
            &Raster {
                min_zoom: 0,
                max_zoom: 0,
                ..raster.clone()
            },
            [-180.0, -90.0, 180.0, 90.0]
        )
        .unwrap(),
        [(0, 0, 0)]
    );
    let deep = Raster {
        max_zoom: 12,
        ..raster.clone()
    };
    assert!(wms::tiles(&deep, [46.0, 40.0, 88.0, 56.0]).is_err());
    assert!(wms::tiles(&raster, [f64::NAN, 0.0, 1.0, 1.0]).is_err());

    let world = [-180.0, -90.0, 180.0, 90.0];
    let with = |bbox, max_zoom| Raster {
        min_zoom: 0,
        max_zoom: 4,
        detail: Some(Detail { bbox, max_zoom }),
        ..raster.clone()
    };
    let r = with([46.0, 40.0, 88.0, 56.0], 7);
    let list = wms::tiles(&r, world).unwrap();
    assert!(
        list.len() < 600 && list.contains(&(7, 91, 47)),
        "{}",
        list.len()
    );
    assert!(
        list.iter()
            .all(|t| t.0 < 5 || (18..=24).contains(&(t.1 >> (t.0 - 5))))
    );
    assert_eq!(wms::detail(&r, world).unwrap().max_zoom, 7);
    // There is no place for the seventh zoom of half a world, nor for the fifth.
    let r = with([0.0, 0.0, 180.0, 80.0], 7);
    assert_eq!(wms::detail(&r, world).unwrap().max_zoom, 5);
    assert_eq!(wms::detail(&with(world, 7), world), None);
    assert_eq!(wms::tiles(&with(world, 7), world).unwrap().len(), 341);
    assert!(wms::tiles(&with(world, 4), world).is_err());

    assert_eq!(wms::check_tile(&png(256, 256)).unwrap(), "image/png");
    assert_eq!(wms::picture(&png(640, 480)).unwrap().1, (640, 480));
    let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xc4, 0, 3, 9];
    jpeg.extend([0xff, 0xc0, 0, 8, 8, 1, 0, 1, 0, 3, 0xff, 0xd9]);
    assert_eq!(wms::check_tile(&jpeg).unwrap(), "image/jpeg");
    let refused = |d: &[u8]| wms::check_tile(d).unwrap_err().code();
    assert_eq!(refused(&png(255, 256)), "bad_picture");
    assert_eq!(refused(&png(256, 256)[..40]), "bad_picture"); // cut
    assert_eq!(refused(&jpeg[..jpeg.len() - 2]), "bad_picture");
    assert_eq!(refused(b"<html><body>404</body></html>"), "bad_picture");
    assert_eq!(
        refused(b"<svg width=\"256\" height=\"256\"/>"),
        "bad_picture"
    );
    assert_eq!(refused(b""), "bad_picture");
    let error = br#"<?xml version="1.0"?><!DOCTYPE ServiceExceptionReport SYSTEM "http://x/e.dtd"><ServiceExceptionReport version="1.1.1"><ServiceException code="LayerNotDefined">no</ServiceException></ServiceExceptionReport>"#;
    match wms::check_tile(error) {
        Err(FormatError::Service(code)) => assert_eq!(code, "LayerNotDefined"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn addresses_of_pages() {
    let paging = Paging {
        param: "startIndex".into(),
        first: 0,
        step: 100,
        max_pages: 5,
    };
    let url = "https://e.org/x?STARTINDEX=0&f=%7B1%7D#top";
    assert_eq!(
        page_url(url, &paging, 2),
        "https://e.org/x?f=%7B1%7D&startIndex=200"
    );
    let f = wfs::GetFeature {
        version: "2.0.0",
        layer: "r:road",
        bbox: Some([46.0, 40.0, 88.0, 56.0]),
        start: 100,
        count: 50,
        geojson: false,
    };
    let url = wfs::feature_url("https://e.org/wfs", &f);
    assert!(
        url.contains("typeNames=r:road&srsName=urn:ogc:def:crs:EPSG::4326&startIndex=100&count=50")
    );
    assert!(url.ends_with("bbox=40,46,56,88,urn:ogc:def:crs:EPSG::4326"));
    let old = wfs::feature_url(
        "https://e.org/wfs?",
        &wfs::GetFeature {
            version: "1.0.0",
            ..f
        },
    );
    assert!(old.contains("typeName=r:road&srsName=EPSG:4326") && old.ends_with("bbox=46,40,88,56"));
}

#[test]
fn a_point_of_a_picture_is_clear_or_not() {
    // Noisy colors, so that every filter has something to do.
    let seen = |x: usize, y: usize| (x * 7 + y * 13) % 11 > 4;
    let data = crate::testing::picture_of(|x, y| {
        let v = (x * x + 3 * y * y) as u8;
        [
            v,
            v ^ 0x5a,
            v.wrapping_mul(3),
            if seen(x, y) { 255 } else { 0 },
        ]
    });
    for y in 0..256 {
        for x in (y % 9..256).step_by(9) {
            assert_eq!(wms::is_clear_at(&data, x, y), !seen(x, y), "{x} {y}");
        }
    }
    assert!(!wms::is_clear_at(b"not a picture", 0, 0));
}
