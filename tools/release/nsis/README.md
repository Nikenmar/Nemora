# NSIS template of Tauri's bundler

`installer.nsi`, `utils.nsh`, `FileAssociation.nsh` and `English.nsh` are the files Tauri's CLI 2.12.3 (`@tauri-apps/cli`) renders the web build's installer from, copied byte for byte out of the CLI. They are under Tauri's licence, MIT or Apache-2.0; `FileAssociation.nsh` names its own authors in its header.

`../installer.py` renders `installer.nsi` with the values tauri-bundler would take from `apps/desktop/src-tauri/tauri.conf.json`, so the native build installs as the web build does (docs/gpui/06-platform-release.md, section 3). The files are not edited here: a change to the installer goes into the values, so that comparing these files with a newer CLI's shows what Tauri changed.
