# Back up one committed device original

Set tools.fit-archive.backup in ~/.fit-fusion/config.yaml to an existing backup directory, separate from the archive and the configured device directory. For example:

```yaml
tools:
  fit-query-files:
    dir: /Volumes/BRYTON/Activities
  fit-archive:
    root: ~/Documents/Bike/Records
    backup: ~/Documents/Bike/Backup
```

Run `fit-archive run` to archive one ride at a time and back up each committed original under its recording device name and original filename. The tool hashes the archived original and reopens the final backup to verify its SHA-256. Existing matching bytes can be reused. Use `fit-archive run --no-backup` to skip backup and cleanup for this run.

On an ordinary local disk or a mounted SMB share, the terminal asks for deletion confirmation. Press Enter to retain the device file. With explicit rider authorization, a script can pass `--delete-source "/absolute/path/to/Bike/Backup"` for a local disk or `--delete-source '//server/share'` for SMB. Use the exact configured local destination after path expansion. The mounted source, file identity and source SHA-256 are checked again before removal. CloudStorage paths retain the original. A verified local copy does not confirm that a sync service uploaded it.

To back up a single committed ride later, run `fit-archive backup --id "$bryton_id" --json`. This reuses the receipt, including releases from 0.3.0, and preserves the counts. Add the same deletion authorization if needed. A disconnected device can be reconnected for cleanup later. A matching mounted device with an already removed file reports source_absent after authorized verification.

Inspect each ride's backup.status, backup.cleanup, destination and any error. local_verified or nas_verified describes the copy, deleted confirms removal. A copy or cleanup failure reports its stage and a manual retry command. Exit 3 signals an operational failure, including a partial batch. A later ordinary run leaves completed rides alone. Exit 2 signals a syntax error.
