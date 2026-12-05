# fit-merge

## Choose the tools for a ride

- `fit-query-files` finds rides in a local directory and exports copies of the original FIT files. See `fit-query-files --skill index`.
- `fit-query-garmin` lists rides from Garmin Connect and exports their original FIT files. See `fit-query-garmin --skill index`.
- `fit-query-apple` finds cycling workouts in an Apple Health export ZIP and converts each selected workout to a FIT file. See `fit-query-apple --skill index`.
- `fit-inspector` reads one FIT at a time to check its fields, sample coverage and gaps. See `fit-inspector --skill index`.
- `fit-merge` takes two local FIT files from the same ride and writes a new FIT, replacing the selected streams on the primary timeline with the overlay's values.
- `fit-archive` orchestrates queries, place checks, merge passes and a local ride archive. See `fit-archive --skill workflow` when it is installed.

Use the query tool for each source to list rides and export the matching activities. If you already have both FIT files, start with those paths. Inspect both inputs, choose the primary, overlay and streams with the rider, then merge. Run `fit-inspector inspect merged.fit` on the output to check the selected streams.

## Merge guides

Start with `fit-merge --skill preflight` to compare the primary and overlay with `fit-inspector`. It explains how to warn the rider about low coverage, frozen heart rate or conflicting ride totals before choosing streams.

Use `fit-merge --skill merge` to look up stream names for replacing a ride calorie total, handling missing or stale heart rate, or adding measured power. The guide includes commands and read-back checks. Use `fit-merge --help` for flag syntax. Guides are available offline.

Before merging, stderr lists the effective keys, values and CLI sources. --json sends the summary to stderr and the merge result to stdout.

Find the author’s contact details with `fit-merge --skill author`.
