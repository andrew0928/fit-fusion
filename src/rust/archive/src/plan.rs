use crate::{
    Result, fail,
    provider::{self, Activity},
    settings::{Counters, Settings},
    visits::History,
};
use jiff::civil::Date;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
};

#[derive(Clone, Serialize)]
pub struct Visit {
    pub id: String,
    pub name: String,
    pub place_name: String,
    pub date: Date,
    pub count: Option<u64>,
}
#[derive(Serialize)]
pub struct Match {
    pub source: &'static str,
    pub candidates: Vec<Activity>,
    pub selected: Option<Activity>,
}
#[derive(Serialize)]
pub struct Plan {
    pub bryton: Activity,
    pub date: String,
    pub sources: Vec<Match>,
    pub valid_gps_points: u64,
    pub places: Vec<Visit>,
    pub suggested_name: Option<String>,
    pub issues: Vec<String>,
    pub proposal: Option<String>,
}

pub fn prompt(message: &str) -> Result<Option<String>> {
    eprint!("{message}");
    io::stderr().flush()?;
    let mut answer = String::new();
    if io::stdin().read_line(&mut answer)? == 0 {
        return Ok(None);
    }
    Ok(Some(answer.trim().to_string()))
}

pub fn prepare(
    cfg: &Settings,
    counters: &Counters,
    history: &History,
    ride: Activity,
    offline: bool,
    interactive: bool,
) -> Result<Plan> {
    let date = ride
        .start_utc
        .to_zoned_datetime(cfg.zone.clone())
        .date()
        .to_string();
    let path = ride.path.as_deref().ok_or("query omitted Bryton path")?;
    let mut defs = counters.definitions();
    defs["timezone"] = json!(
        cfg.zone
            .iana_name()
            .ok_or("archive timezone needs an IANA name")?
    );
    let gps = provider::invoke(
        "fit-inspector",
        &["places", provider::path_str(path)?, "--definitions", "-"],
        Some(&defs),
    )?;
    let valid_gps_points = gps["valid_gps_points"]
        .as_u64()
        .ok_or("inspector omitted GPS sample count")?;
    let dates: BTreeMap<String, BTreeSet<Date>> =
        serde_json::from_value(gps["visit_dates"].clone())
            .map_err(|e| format!("fit-inspector places must return visit_dates: {e}"))?;
    let mut issues = vec![];
    let mut places = vec![];
    for p in &counters.places {
        let Some(days) = dates.get(&p.id) else {
            continue;
        };
        let mut high = p.count;
        if high.is_none() {
            issues.push(format!("set historical count for {}", p.name));
        }
        for &day in days {
            let count = high
                .as_mut()
                .map(|n| history.number(&p.id, day, n))
                .transpose()?;
            places.push(Visit {
                id: p.id.clone(),
                name: p.name.clone(),
                place_name: p.display_name.as_ref().unwrap_or(&p.name).clone(),
                date: day,
                count,
            });
        }
    }
    if dates
        .keys()
        .any(|id| !counters.places.iter().any(|p| &p.id == id))
    {
        return fail("inspector returned an unknown place ID");
    }
    let mut suggested_name = None;
    if let Some(p) = places.first()
        && let Some(n) = p.count
    {
        let stem = format!("{date}-{}-{n}", p.name);
        let year = cfg.root.join(&date[..4]);
        let mut candidate = stem.clone();
        let mut suffix = 2;
        while history.reserved.contains(&year.join(&candidate))
            || year.join(&candidate).try_exists()?
        {
            candidate = format!("{stem}-{suffix}");
            suffix += 1;
        }
        suggested_name = Some(format!("{candidate}.fit"));
    }
    let mut sources = vec![];
    for spec in &cfg.sources {
        let kind = spec.kind();
        let candidates = match provider::candidates(cfg, spec, &ride, offline) {
            Ok(rows) => rows,
            Err(e) => {
                issues.push(format!("{kind}: {e}"));
                vec![]
            }
        };
        let mut selected = match candidates.as_slice() {
            [one] => Some(one.clone()),
            [] => {
                issues.push(format!("missing {kind} activity"));
                None
            }
            many => {
                let mut chosen = None;
                if interactive {
                    eprintln!("{kind} candidates for {}:", ride.id);
                    for (i, a) in many.iter().enumerate() {
                        eprintln!("  {}  {}  {} .. {}", i + 1, a.id, a.start_utc, a.end_utc);
                    }
                    if let Some(answer) = prompt("Choose a number, or Enter to skip: ")? {
                        chosen = answer
                            .parse::<usize>()
                            .ok()
                            .and_then(|i| i.checked_sub(1))
                            .and_then(|i| many.get(i))
                            .cloned();
                    }
                }
                if chosen.is_none() {
                    issues.push(format!("ambiguous {kind} activities"));
                }
                chosen
            }
        };
        if let Some(activity) = &mut selected {
            match provider::revision(spec, activity, offline) {
                Ok(hash) => activity.sha256 = Some(hash),
                Err(e) => issues.push(format!("{kind}: {e}")),
            }
        }
        sources.push(Match {
            source: kind,
            candidates,
            selected,
        });
    }
    let mut plan = Plan {
        bryton: ride,
        date,
        sources,
        valid_gps_points,
        places,
        suggested_name,
        issues,
        proposal: None,
    };
    if plan.issues.is_empty() {
        let ids: Vec<_> = plan
            .sources
            .iter()
            .map(|m| m.selected.as_ref().map(|a| (&a.id, &a.sha256)))
            .collect();
        let basis = json!([
            cfg.root,
            cfg.sources,
            cfg.apple_zip,
            plan.bryton.id,
            plan.date,
            ids,
            plan.places,
            plan.suggested_name
        ]);
        plan.proposal = Some(format!(
            "{}.{}",
            plan.bryton.id,
            digest(&serde_json::to_vec(&basis)?)
        ));
    }
    Ok(plan)
}
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn apply_counts(data: &mut Counters, visits: &[Visit]) {
    for p in &mut data.places {
        if let Some(n) = visits
            .iter()
            .filter(|v| v.id == p.id)
            .filter_map(|v| v.count)
            .max()
        {
            p.count = Some(p.count.unwrap_or(0).max(n));
        }
    }
}
pub fn describe(plan: &Plan, mut out: impl Write) -> io::Result<()> {
    writeln!(
        out,
        "{}  {}  {}",
        plan.date,
        plan.bryton.id,
        plan.suggested_name.as_deref().unwrap_or("(choose a name)")
    )?;
    if plan.valid_gps_points == 0 {
        writeln!(
            out,
            "  No valid GPS samples; visits could not be determined."
        )?;
    } else if plan.places.is_empty() {
        writeln!(out, "  No places matched.")?;
    }
    for v in &plan.places {
        let number = v.count.map(|n| n.to_string()).unwrap_or_else(|| "?".into());
        writeln!(out, "  {} {} #{number}", v.date, v.name)?;
    }
    for m in &plan.sources {
        if let Some(a) = &m.selected {
            writeln!(
                out,
                "  {}: {} ({} .. {})",
                m.source, a.id, a.start_utc, a.end_utc
            )?;
        } else {
            for a in &m.candidates {
                writeln!(
                    out,
                    "  {} candidate: {} ({} .. {})",
                    m.source, a.id, a.start_utc, a.end_utc
                )?;
            }
        }
    }
    for issue in &plan.issues {
        writeln!(out, "  {issue}")?;
    }
    Ok(())
}
