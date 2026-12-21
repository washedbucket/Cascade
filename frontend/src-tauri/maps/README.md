# Bundled maps

Files here ship inside the installer and are ready in Maps on first launch, without an import.

- `name.cascademap` with its `name.json`: a map Cascade already built (copy both from `.cascade/maps/local/` after an import). These load instantly.
- `name.osm.pbf`: an OpenStreetMap extract. Cascade imports it on first launch, in the background.

Each file is added once. A map the user removes is not brought back.
