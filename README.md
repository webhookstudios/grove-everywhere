# Grove for Windows and Mac

*Part of the Sedge family of webhookstudios apps.*

One library for every webhookstudios app that runs on your computer. Browse them, then install, update and remove them from one window. On Windows it lists only apps with a Windows installer; on a Mac only apps with a Mac disk image. The Linux version of Grove lives in the `grove` repository.

## Installing

Get the latest version from the [releases page](https://github.com/webhookstudios/grove-everywhere/releases/latest):

| System | File |
| --- | --- |
| Windows 10 and 11 | `Grove-<version>-windows-x64-setup.exe` |
| Mac | `Grove-<version>-macos-universal.dmg` |

## Building

```bash
cargo run
```

`GROVE_SYSTEM=windows` or `GROVE_SYSTEM=mac` shows the list for that computer (for testing on Linux).
`GROVE_DATA_DIR` keeps Grove's saved list and settings somewhere else.

Screenshots without opening a window:

```bash
GROVE_SYSTEM=mac cargo run --example shot -- out.png [installed|updates] [details=quill] [search=pdf] [1060x1500]
```

The Discover list (groups, Coming later, Spotlight order) is the website's `grove/shelf.json`, shared with the Linux Grove; `app/assets/shelf.json` is the built-in copy for when the site can't be reached. Add an app there (and a 640x400 picture in `grove/pictures/`), deploy the site, and every Grove shows it. `GROVE_SHELF_URL` points Grove at another copy, for testing.

## License

GPL-2.0. The Sedge kit in `crates/sedge-kit` is MIT. Public Sans and Young Serif are under the SIL Open Font License.
