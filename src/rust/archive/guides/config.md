# Personal config

Use the same ~/.fit-fusion/config.yaml as the query tools. If the Bryton input is already configured under tools.fit-query-files.dir, add just root to the fit-archive section. For example, a complete Bryton-only configuration is:

```yaml
version: 1
tools:
  fit-query-files:
    dir: /Volumes/BRYTON/Activities
  fit-archive:
    root: ~/Cycling/archive
```

Relative paths start at the configuration directory. The archive root must exist and contain counters.yaml. Keep this file with the archived rides when moving or restoring the archive. To include other sources, extend the same settings file. Example:

```yaml
version: 1
common:
  timezone: Asia/Taipei
tools:
  fit-query-files:
    dir: ~/Cycling/inbox/bryton
  fit-query-apple:
    archive: ~/Downloads/export.zip
  fit-archive:
    root: ~/Cycling/archive
    bryton_device: "267/2205"
    min_overlap: 0.90
    sources:
      - kind: garmin
        dir: ~/Cycling/inbox/garmin
        streams: [record.heart_rate]
      - kind: apple
        source_name: "My Watch"
        streams: [record.speed]
```

Each required source is used in the given order. Use the exact source_name from fit-query-apple list. With no sources, the final file is a verified copy of the Bryton original. For online Garmin omit dir and set the normal fit-query-garmin credentials. For a known cached Garmin activity, set activity_id as a quoted string instead of dir. Offline mode never lists Garmin Connect. Each selected activity must overlap both recordings by the configured fraction (0 < min_overlap <= 1).

Example counters.yaml:
```yaml
places:
  - id: summit
    name: Summit
    display_name: Summit Visitor Center
    latitude: 25.17
    longitude: 121.52
    radius_m: 100
    count: null
```

Replace null with your confirmed historical baseline, including 0 for a first visit. The first visited place in this list supplies the suggested filename. The optional display_name is saved as place_name in place-visits.jsonl and defaults to name. Visit numbers are shared by all rides reaching the same place on one local calendar date. Use fit-archive plan --offline to verify.

Set tools.fit-archive.backup to an existing directory to enable per-ride original backup. See `fit-archive --skill backup` for paths and deletion authorization.
