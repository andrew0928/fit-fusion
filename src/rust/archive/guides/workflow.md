# Archive a ride

Run `fit-archive plan --date 2026-12-05 --offline --json`. The configured Bryton directory and counters.yaml must be present. All requested overlay sources must be available. Omit --offline to allow fit-query-garmin to contact Garmin Connect when configured. Each ready row contains plan.bryton.id, sources, places, suggested_name and proposal. This preview does not update counts. A null historical count on a visited place blocks that ride.

For terminal use, run `fit-archive run --date 2026-12-05 --offline` and accept, edit, or enter /skip for each ride. For agent use, show the paired activities, proposed visits and filename to the user. After explicit approval for one ride, pass its token to `fit-archive run --confirm "$proposal" --offline --json`. Add --name NAME.fit to set a filename. With no place match or no GPS, a filename is required. A stale token requires a new preview. Successful output contains the archive path and assigned counts. Same Bryton bytes recover the original archive path on repeat.

Exit 0 for completed commands, 2 for syntax errors and 3 for blocked rides or runtime errors. Inspect each row when processing multiple rides. Run --skill recovery for retry instructions.

Each newly committed ride can back up its device original before the next ride. Review `fit-archive --skill backup` before authorizing device cleanup.

A successful run appends one UTF-8 JSON line to place-visits.jsonl per place, actual local GPS date and Bryton ID. Same-day visits reuse their number. A second ride using the same suggested filename gets a numeric suffix starting at -2. Overnight rides can have two numbers for one place. For example, from the archive root run `jq -c 'select(.place_id == "lengshuikeng")' place-visits.jsonl`. Use source and activity_id to identify the original activity, and ride_path to open a local receipt.
