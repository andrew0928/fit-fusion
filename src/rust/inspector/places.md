# Find visited places

Run `fit-inspector places ride.fit --definitions places.json`. Use `--definitions -` to read the same JSON on stdin. Each circle needs a unique ID, latitude and longitude in degrees, and a positive radius in metres.

```json
{"places":[{"id":"summit","latitude":25.17,"longitude":121.52,"radius_m":100}]}
```

One valid record sample inside or on a circle counts as a visit. The JSON result lists matched_ids once per place and valid_gps_points. Zero valid samples means the route could not be evaluated. Inputs are read-only. Exit 0 on success, 2 for invalid syntax, 1 for invalid definitions, FIT integrity or I/O errors.
