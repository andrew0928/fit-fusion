use crate::{Result, fail};
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Deserialize, Serialize)]
pub struct Place {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
    pub radius_m: f64,
    pub count: Option<u64>,
    #[serde(flatten)]
    extra: BTreeMap<String, serde_yaml_ng::Value>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Counters {
    pub places: Vec<Place>,
    #[serde(flatten)]
    extra: BTreeMap<String, serde_yaml_ng::Value>,
}
impl Counters {
    pub fn read(root: &Path) -> Result<Self> {
        let path = root.join("counters.yaml");
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let data: Self = serde_yaml_ng::from_str(&text)?;
        let mut ids = HashSet::new();
        for place in &data.places {
            if place.id.trim().is_empty()
                || !ids.insert(&place.id)
                || !safe_component(&place.name)
                || place
                    .display_name
                    .as_ref()
                    .is_some_and(|s| s.trim().is_empty())
                || !place.radius_m.is_finite()
                || place.radius_m <= 0.0
                || !(-90.0..=90.0).contains(&place.latitude)
                || !(-180.0..=180.0).contains(&place.longitude)
            {
                return fail(format!(
                    "invalid or duplicate place in {}: {}",
                    path.display(),
                    place.id
                ));
            }
        }
        Ok(data)
    }

    pub fn definitions(&self) -> Value {
        json!({"places":self.places.iter().map(|p| json!({
            "id":p.id,"latitude":p.latitude,"longitude":p.longitude,"radius_m":p.radius_m
        })).collect::<Vec<_>>()})
    }
}

pub fn safe_component(s: &str) -> bool {
    !s.trim().is_empty()
        && !s.starts_with('.')
        && !s.contains(['/', '\\'])
        && !s.chars().any(char::is_control)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Source {
    Garmin {
        #[serde(default)]
        dir: Option<PathBuf>,
        #[serde(default)]
        activity_id: Option<String>,
        streams: Vec<String>,
    },
    Apple {
        source_name: String,
        streams: Vec<String>,
    },
}
impl Source {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Garmin { .. } => "garmin",
            Self::Apple { .. } => "apple",
        }
    }
    pub fn streams(&self) -> &[String] {
        match self {
            Self::Garmin { streams, .. } | Self::Apple { streams, .. } => streams,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    root: PathBuf,
    backup: Option<PathBuf>,
    #[serde(default)]
    sources: Vec<Source>,
    #[serde(default = "default_overlap")]
    min_overlap: f64,
    #[serde(default = "default_device")]
    bryton_device: String,
}
fn default_overlap() -> f64 {
    0.90
}
fn default_device() -> String {
    "267/2205".into()
}

pub struct Settings {
    pub root: PathBuf,
    pub backup: Option<PathBuf>,
    pub device_dir: Option<PathBuf>,
    pub zone: TimeZone,
    pub bryton_device: String,
    pub apple_zip: Option<PathBuf>,
    pub sources: Vec<Source>,
    pub min_overlap: f64,
}
impl Settings {
    pub fn load() -> Result<Self> {
        let home = PathBuf::from(env::var_os("HOME").ok_or("HOME is required for config.yaml")?);
        let base = home.join(".fit-fusion");
        let resolve = |p: &Path| {
            if let Ok(rest) = p.strip_prefix("~") {
                home.join(rest)
            } else {
                base.join(p)
            }
        };
        let path = base.join("config.yaml");
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let doc: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text)?;
        if doc["version"].as_u64() != Some(1) {
            return fail("expected config version: 1");
        }
        let tools = &doc["tools"];
        let mut opts: Options = serde_yaml_ng::from_value(tools["fit-archive"].clone())
            .map_err(|e| format!("tools.fit-archive: {e}"))?;
        if opts
            .backup
            .as_deref()
            .is_some_and(|p| p.as_os_str().is_empty())
        {
            return fail("backup must name an existing directory");
        }
        if opts.root.as_os_str().is_empty() || !(0.0 < opts.min_overlap && opts.min_overlap <= 1.0)
        {
            return fail("expected a root and 0 < min_overlap <= 1");
        }
        let mut seen = HashSet::new();
        for source in &mut opts.sources {
            if !seen.insert(source.kind())
                || source.streams().is_empty()
                || source.streams().iter().any(|s| s.trim().is_empty())
            {
                return fail(
                    "each source kind must occur once and specify its replacement streams",
                );
            }
            match source {
                Source::Garmin {
                    dir, activity_id, ..
                } => {
                    if let Some(p) = dir {
                        *p = resolve(p);
                    }
                    if dir.is_some() && activity_id.is_some() {
                        return fail("choose a Garmin dir or activity_id");
                    }
                }
                Source::Apple { source_name, .. } if source_name.trim().is_empty() => {
                    return fail("set the exact Watch source_name");
                }
                _ => {}
            }
        }
        let zone = match doc["common"].get("timezone") {
            Some(v) => TimeZone::get(v.as_str().ok_or("common.timezone must be a string")?)?,
            None => TimeZone::get("Asia/Taipei")?,
        };
        Ok(Self {
            root: resolve(&opts.root)
                .canonicalize()
                .map_err(|e| format!("archive root {}: {e}", opts.root.display()))?,
            backup: opts.backup.as_deref().map(&resolve),
            device_dir: tools["fit-query-files"]["dir"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(|s| resolve(Path::new(s))),
            zone,
            sources: opts.sources,
            min_overlap: opts.min_overlap,
            bryton_device: opts.bryton_device,
            apple_zip: tools["fit-query-apple"]["archive"]
                .as_str()
                .map(|s| resolve(Path::new(s))),
        })
    }
}
