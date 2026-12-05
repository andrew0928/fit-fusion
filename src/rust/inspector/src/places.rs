//! Evaluate geographic circles against native, paired record coordinates.
use fit_inspector::wire::{self, Record};
use serde_json::{Value, json};
use std::{collections::HashSet, fs::File, io, path::Path};

struct Place {
    id: String,
    latitude: f64,
    longitude: f64,
    radius_m: f64,
    visited: bool,
}

fn definitions(input: Value) -> io::Result<Vec<Place>> {
    let items = input["places"]
        .as_array()
        .ok_or_else(|| wire::invalid("expected a places array"))?;
    let mut ids = HashSet::new();
    items
        .iter()
        .map(|item| {
            let id = item["id"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| wire::invalid("each place needs an id"))?;
            if !ids.insert(id) {
                return Err(wire::invalid(format!("duplicate place id: {id}")));
            }
            let number = |key: &str| {
                item[key]
                    .as_f64()
                    .ok_or_else(|| wire::invalid(format!("{id}: invalid {key}")))
            };
            let (lat, lon, radius_m) = (
                number("latitude")?,
                number("longitude")?,
                number("radius_m")?,
            );
            if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) || radius_m <= 0.0
            {
                return Err(wire::invalid(format!("{id}: invalid center or radius")));
            }
            Ok(Place {
                id: id.into(),
                latitude: lat.to_radians(),
                longitude: lon.to_radians(),
                radius_m,
                visited: false,
            })
        })
        .collect()
}

pub fn inspect(bytes: &[u8], path: &Path) -> io::Result<Value> {
    let input = if path == Path::new("-") {
        serde_json::from_reader(io::stdin().lock())?
    } else {
        serde_json::from_reader(File::open(path)?)?
    };
    let mut places = definitions(input)?;
    let mut valid = 0_u64;
    wire::walk(bytes, |frame| {
        if let Record::Data { layout, values, .. } = frame.record
            && layout.number == 20
        {
            let coordinate = |id| {
                let (_, raw) = layout.fields.iter().zip(&values).find(|(f, _)| {
                    f.developer.is_none() && f.id == id && f.base == Some(0x85) && f.size == 4
                })?;
                let n = wire::unsigned(raw, layout.big) as i32;
                (n != i32::MAX).then(|| f64::from(n) * std::f64::consts::PI / 2147483648.0)
            };
            if let (Some(lat), Some(lon)) = (coordinate(0), coordinate(1))
                && lat.abs() <= std::f64::consts::FRAC_PI_2
            {
                valid += 1;
                for p in places.iter_mut().filter(|p| !p.visited) {
                    let a = ((lat - p.latitude) / 2.0).sin().powi(2)
                        + lat.cos() * p.latitude.cos() * ((lon - p.longitude) / 2.0).sin().powi(2);
                    let distance_m = 2.0 * 6_371_008.8 * a.clamp(0.0, 1.0).sqrt().asin();
                    p.visited = distance_m <= p.radius_m;
                }
            }
        }
        Ok(())
    })?;
    let matched: Vec<_> = places
        .into_iter()
        .filter(|p| p.visited)
        .map(|p| p.id)
        .collect();
    Ok(json!({"status":"ok","valid_gps_points":valid,"matched_ids":matched}))
}
