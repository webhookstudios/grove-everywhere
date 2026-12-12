# Grove for Windows and Mac

*Part of the Sedge family of webhookstudios apps.*

One library for every webhookstudios app that runs on your computer. Browse them, get them, and (soon) install, update and remove them from one window. On Windows it lists only apps with a Windows installer; on a Mac only apps with a Mac disk image. The Linux version of Grove lives in the `grove` repository.

## Status

Phase 1 of 4 (see `planning/grove-everywhere-plan.md` in the Design folder):

- [x] Reads the app list from GitHub and keeps only the apps with a download for this computer
- [x] Discover page: Spotlight, picture cards by group, "Coming later" apps, details window
- [x] Twelve themes, light and dark
- [ ] Install, update and remove on Windows (quiet per-user installers, no admin prompt)
- [ ] Install, update and remove on a Mac (copy from the .dmg into Applications)
- [ ] Grove updates itself; releases for Windows and Mac

For now **Get** opens the app's download from GitHub.

## Building

```bash
cargo run
```

`GROVE_SYSTEM=windows` or `GROVE_SYSTEM=mac` shows the list for that computer (for testing on Linux).
`GROVE_DATA_DIR` keeps Grove's saved list and settings somewhere else.

Screenshots without opening a window:

```bash
GROVE_SYSTEM=mac cargo run --example shot -- out.png [installed|updates] [details=folio] [search=pdf] [1060x1500]
```

The Discover list (groups, Coming later, Spotlight order) is the website's `grove/shelf.json`, shared with the Linux Grove; `app/assets/shelf.json` is the built-in copy for when the site can't be reached. Add an app there (and a 640x400 picture in `grove/pictures/`), deploy the site, and every Grove shows it. `GROVE_SHELF_URL` points Grove at another copy, for testing.

## License

GPL-2.0. The Sedge kit in `crates/sedge-kit` is MIT. Public Sans and Young Serif are under the SIL Open Font License.
