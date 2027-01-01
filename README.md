# Mixamo Downloader Sorter

An app for Windows, Linux and Mac that downloads all your Mixamo animations (FBX files and moving GIF previews) straight into category folders, like `Weapons/Rifle/Reload` or `Locomotion/Run`. Version 3 is written entirely in Rust.

![My library, with the folders on the left and a picked animation below](docs/library.png)

> **Credit:** this app is built on [Mixamo Downloader](https://github.com/UnderFusion/mixamo-downloader) by **UnderFusion** (MIT license). The way it exports and downloads from Mixamo, the rig folders, the packs and the animation library all come from that project. All credit for the original app goes to UnderFusion.

Version 2.2, made with Electron, is kept in [archive/version-2.2](archive/version-2.2).

## How to use it

1. **Log in:** press **Log in to Mixamo**. A browser window opens. Log in there as usual, and the app sees it by itself.
2. **Pick your character:** click any animation in that window, and the app finds your **Character ID**. Left empty, the main character of your account is used. Choose the **Rig type** that fits it.
3. **Choose your animations folder:** the one that holds `rig_65` and `_GIF`, if you already have animations. Those are found and skipped.
4. **Press Download all animations.** You can stop at any time. The next run carries on where it stopped.

A folder made by version 2 or by the original app just works: nothing in it is downloaded again or renamed.

## What it does

- **Category folders:** 2,446 animations have a fixed folder, and new ones are sorted by their name. Packs stay together in `_Packs`.
- **My library:** browse by folder or pack, search, and watch the previews. **Check all files** opens every file and finds what is missing, empty or damaged. **Move them aside** puts damaged files into `_Damaged files`, and the next download fetches them again.
- **Long runs that finish by themselves:** if your login runs out, the download waits for you to log in again and then carries on. What failed is tried once more at the end, and what still fails is listed with the reason.
- **Careful with your files:** nothing is ever deleted or replaced. The library file is backed up at the start of every run. An animation keeps its file name for good.
- **Fix GIF previews:** downloads missing previews and gives every animation in a pack its own.
- **Folder tools:** sort a folder that was downloaded without category folders, or undo it.
- **Interface size:** from 75% to 200%, also with Ctrl + and Ctrl -.

## The login

The app has no web page inside. It opens Mixamo in a browser you already have: Chrome, Edge, Brave, Vivaldi, Opera or Chromium. Firefox and Safari can't be used for this. It is a separate window with its own profile, so your usual browser isn't touched.

- **What the app reads:** the login token that Mixamo's own page keeps, and the character you have open. It connects only to pages of mixamo.com, never to the Adobe page where you type your password.
- **How it reads it:** over a private connection between the app and the browser window it opened. No network port is opened, so other programs and websites can't use it.
- **Where the login stays:** in the browser profile in the app's own folder on your computer, like in any browser. The app itself never writes the token to a file or the log. **Forget this login** removes the profile.

Some login pages, such as Google's, can refuse a browser that an app is connected to. Then press **Doesn't the login page let you in?** That opens an ordinary window without any connection. When you've logged in, press **I've logged in**, and the app looks for the login afterwards.

## Install

There is nothing to install: unpack the file for your system and open the app.

- **Windows:** Windows may warn about an unknown publisher, because the app isn't signed. Click **More info**, then **Run anyway**.
- **Mac:** the first time, a Mac refuses an app that isn't signed by a paid Apple account. Open **System Settings > Privacy & Security** and press **Open Anyway**.
- **Linux:** it needs a desktop with Vulkan graphics, or the package `mesa-vulkan-drivers`. Most desktops have everything else. If the app doesn't open, install `libxkbcommon-x11-0` too. Browsers from Flatpak can't be used for the login.

To build it yourself, get [Rust](https://rustup.rs/) and run `cargo run --release -p mds-windows` (or `mds-linux`, `mds-mac`).

## What has been tested

Everything is tested on Windows, Linux and Mac with a made-up Mixamo that runs on the same computer: whole downloads with the finished program, logins through real Chrome and Edge, logins that run out, failed downloads, damaged libraries and stopping halfway. The results were compared with version 2.2 file by file, and they are the same.

**Not tested yet:** the real Mixamo site. No one has logged in to a real account with version 3 so far. Try it with a new empty folder first.

## What is in the folder

```
[your folder]/
├── animation-library-65.json   what was downloaded for the 65-bone rig
├── LIBRARY_README.md           a description of the folder, for you or for a program
├── rig_65/
│   ├── Animations/             single animations, in category folders
│   └── _Packs/                 packs, one folder each
├── rig_25/                     another rig, if you download one
└── _GIF/                       previews, shared by all rigs
```

Mixamo exports animations for the skeleton of the character you have open. A character without fingers gives 25 bones, the standard one 65. They can't be swapped, so each has its own folder.

Settings, the log and the login are in the app's own folder: `%LOCALAPPDATA%\Mixamo Downloader Sorter` on Windows, `~/.local/share/mixamo-downloader-sorter` on Linux and `~/Library/Application Support/Mixamo Downloader Sorter` on a Mac.

## If something goes wrong

- **"Mixamo doesn't know the character":** the Character ID belongs to another account. Click any animation in the Mixamo window, or empty the field.
- **"has no animation library, but the folder inside it has one":** you chose the folder above the right one. Choose the one the message names.
- **It stopped after many errors in a row:** Mixamo is usually down or limiting downloads. Try again later. What is finished is kept.
- **The window stays black:** start the app with `--simple-graphics`.

## The code

| Folder | What is in it |
|---|---|
| `shared/core` | the login, downloads, sorting and the library, without a window |
| `shared/window` | the window, the same on every system |
| `shared/testing` | the made-up Mixamo for the tests |
| `windows`, `linux`, `mac` | what is special about each system, and how it is packed |
| `archive` | version 2.2 |

`cargo test --workspace` runs the tests. None of them use the real site.

## Disclaimer

This is an unofficial tool, not affiliated with, authorized or endorsed by Adobe or Mixamo. It downloads from **your own** Mixamo account with your own login. Automated downloads may conflict with Adobe's Terms of Use. Use it at your own risk and respect Mixamo's limits. You are responsible for how you use it and the animations. The author accepts no liability.

## License

[MIT](LICENSE). Original app © UnderFusion. Changes in this project are released under the same license. The parts by others are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
