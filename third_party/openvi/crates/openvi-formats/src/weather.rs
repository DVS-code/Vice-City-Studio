//! The game's weathers and how each lights the world through the day: the time cycle of `common.rpf`, XML documents
//! holding some hundreds of variables for thirteen hours of the day. Only those a plain renderer can use are read.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::Value;
use sixng_core::classify::Kind;
use sixng_core::scan::Entry;
use sixng_core::timecycle;

/// The archive holding the time cycle.
pub const WEATHER_ARCHIVE: &str = "common.rpf";

/// The region of a cycle read: the whole world's (the other one is the city's).
const REGION: &str = "GLOBAL";

/// One hour of a weather.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Key {
    pub hour: f32,
    /// Whether one leaves this key slowly and reaches the next slowly.
    pub eased: bool,
    /// Colour and strength of the light of the sun or the moon.
    pub light: [f32; 3],
    pub light_strength: f32,
    /// Colour and strength of the sun as the sky scatters it.
    pub sun: [f32; 3],
    pub sun_strength: f32,
    /// Colour the sky is multiplied by.
    pub sky: [f32; 3],
    /// Colour and strength of the light of the sky.
    pub ambient: [f32; 3],
    pub ambient_strength: f32,
    /// Haze of the air: 1 is the usual.
    pub haze: f32,
    /// Fog, a metre.
    pub fog: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Weather {
    pub name: String,
    /// How much of the sky clouds cover, from 0 to 1, when the weather says.
    pub clouds: Option<f32>,
    /// By hour.
    pub keys: Vec<Key>,
}

/// Weathers of the game's list that are no weather.
fn is_test(name: &str) -> bool {
    name.eq_ignore_ascii_case("calibration")
}

fn number(value: &Value, at: usize) -> Option<f32> {
    let found = match value {
        // A variable that does not change through the day may be written once.
        Value::Array(list) => list.get(at).or_else(|| list.first())?.as_f64()?,
        other => other.as_f64()?,
    };
    let found = found as f32;
    found.is_finite().then_some(found)
}

/// The weathers of the decoded documents, in the order of the game's list.
fn read(decoded: &timecycle::Decoded) -> Vec<Weather> {
    let samples: Vec<(f32, bool)> = decoded.time["samples"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|sample| {
            let hour = sample["hour"].as_f64()? as f32;
            let eased = sample["interpolation_type"]
                .as_str()
                .is_some_and(|kind| kind.ends_with("INOUT"));
            Some((hour, eased))
        })
        .collect();
    let listed: Vec<String> = decoded
        .weather
        .get("WeatherTypeDatas")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|weather| weather["Name"].as_str().map(str::to_ascii_lowercase))
        .collect();
    let mut weathers: Vec<(usize, Weather)> = decoded
        .cycles
        .iter()
        .filter_map(|cycle| {
            let name = cycle["name"].as_str()?;
            let variables = cycle["regions"].get(REGION)?;
            let rank = listed
                .iter()
                .position(|known| *known == name.to_ascii_lowercase())
                .unwrap_or(usize::MAX);
            let keys: Vec<Key> = samples
                .iter()
                .enumerate()
                .map(|(at, (hour, eased))| {
                    let one = |variable: &str, rest: f32| number(&variables[variable], at).unwrap_or(rest);
                    let colour = |variable: &str| ["r", "g", "b"].map(|part| one(&format!("{variable}_{part}"), 1.0));
                    Key {
                        hour: *hour,
                        eased: *eased,
                        light: colour("light_dir_col"),
                        light_strength: one("light_dir_mult", 1.0),
                        sun: colour("sky_scattering_sun_col"),
                        sun_strength: one("sky_scattering_sun_intensity_multiplier", 1.0),
                        sky: colour("sky_scattering_sky_col"),
                        ambient: colour("ambient_sky_color_mult"),
                        ambient_strength: one("ambient_sky_intensity", 0.3),
                        haze: one("sky_scattering_aerosol_density_scale", 1.0),
                        fog: one("local_atmosphere_fog_density", 0.0003),
                    }
                })
                .collect();
            let clouds = number(&cycle["high_level_vars"]["cloud_cover"], 0);
            (!keys.is_empty() && !is_test(name)).then(|| {
                (
                    rank,
                    Weather {
                        name: name.to_owned(),
                        clouds: clouds.map(|cover| cover.clamp(0.0, 1.0)),
                        keys,
                    },
                )
            })
        })
        .collect();
    weathers.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
    // Cycles no weather is made of (underwater, sleet…) come after the game's list: they are left out when there is one.
    if !listed.is_empty() {
        weathers.retain(|(rank, _)| *rank != usize::MAX);
    }
    weathers.into_iter().map(|(_, weather)| weather).collect()
}

/// The game's weathers (`common.rpf` must have been scanned).
pub fn weathers(game_root: &Path, work_dir: &Path) -> Result<Vec<Weather>> {
    let archive = game_root.join(WEATHER_ARCHIVE);
    ensure!(archive.is_file(), "{} has no {WEATHER_ARCHIVE}", game_root.display());
    let scan = crate::index_cache::load(&work_dir.join("index"), WEATHER_ARCHIVE)?;
    let entries: Vec<&Entry> = scan.entries.iter().filter(|entry| entry.kind == Kind::Xml).collect();
    let decoded = timecycle::decode(&archive, &entries).context("reading the time cycle")?;
    let weathers = read(&decoded);
    ensure!(!weathers.is_empty(), "no weather was found in {WEATHER_ARCHIVE}");
    Ok(weathers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn decoded() -> timecycle::Decoded {
        let cycle = |name: &str, fog: Value| {
            json!({ "name": name, "high_level_vars": { "cloud_cover": 0.2 }, "regions": { "GLOBAL": {
                "light_dir_col_r": [0.5, 1.0], "light_dir_mult": [3.0], "local_atmosphere_fog_density": fog,
            }}})
        };
        timecycle::Decoded {
            cycles: vec![
                cycle("Fog", json!([0.01, 0.02])),
                cycle("calibration", json!([0.0, 0.0])),
                cycle("underwater_deep", json!([0.0, 0.0])),
                cycle("Sunny", json!([0.0003, 0.0005])),
            ],
            time: json!({ "samples": [
                { "hour": 0, "interpolation_type": "EASE_LINEAR_IN" },
                { "hour": 4, "interpolation_type": "EASE_QUARTIC_INOUT" },
            ]}),
            weather: json!({ "WeatherTypeDatas": [{ "Name": "SUNNY" }, { "Name": "Fog" }, { "Name": "calibration" }] }),
            ..Default::default()
        }
    }

    #[test]
    fn weathers_come_in_the_order_of_the_list() {
        let found = read(&decoded());
        let names: Vec<&str> = found.iter().map(|weather| weather.name.as_str()).collect();
        assert_eq!(names, ["Sunny", "Fog"]);
        let sunny = &found[0];
        assert_eq!(sunny.clouds, Some(0.2));
        assert_eq!(sunny.keys.len(), 2);
        assert_eq!((sunny.keys[1].hour, sunny.keys[1].eased), (4.0, true));
        assert_eq!(sunny.keys[0].light, [0.5, 1.0, 1.0]);
        // Written once for the whole day.
        assert_eq!(sunny.keys[1].light_strength, 3.0);
        assert_eq!(found[1].keys[1].fog, 0.02);
        // Left out of the document: at rest.
        assert_eq!(sunny.keys[0].haze, 1.0);
    }

    #[test]
    fn needs_the_archive() {
        let root = std::env::temp_dir().join(format!("openvi-weather-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let found = weathers(&root, &root.join("work"));
        std::fs::remove_dir_all(&root).unwrap();
        assert!(found.unwrap_err().to_string().contains(WEATHER_ARCHIVE));
    }
}
