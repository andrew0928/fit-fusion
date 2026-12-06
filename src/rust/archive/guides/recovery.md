# Recover an archive

Use fit-archive plan --offline --json to inspect missing inputs, null counts and paired candidates. Supply the missing source, adjust the baseline, or use interactive run to select an ambiguous candidate. If the proposal or filename conflicts, preview again or choose another name. Resolve a missing child command by installing or building the indicated fit-* tool. A compiler is unnecessary at runtime.

An interrupted commit keeps .pending-ride.json in the archive root. Run fit-archive run --offline to finish it under the archive lock. Preserve the staged files. If the counters file was edited during that commit, restore your matching backup before retrying. A completed ride returns already_archived. Use fit-merge directly for later supplemental merges so the original counters remain intact.

For an already committed ride, `fit-archive backup --id "$bryton_id" --json` makes one backup attempt. Preserve any reported .fit-archive-cleanup-*/original file if a device was disconnected during cleanup. See `fit-archive --skill backup`.

During a pending commit, recovery verifies the existing JSONL prefix and finishes any partially appended lines. A conflicting edit stops recovery. Preserve your edited copy, restore the expected prefix, then run again. On upgrade, an existing single-day ride.json can identify a previously assigned number. An old overnight receipt has no dated samples in its place list. If its dates overlap a new visit, first confirm that day's number in the JSONL using the original track. Historical Strava rows can be prepared once using the same JSONL fields.
