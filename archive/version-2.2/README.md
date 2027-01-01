# Mixamo Downloader Sorter

A Windows desktop app that downloads all your Mixamo animations (FBX and animated GIF previews) straight into category folders, like `Weapons/Rifle/Reload` or `Locomotion/Run`. Everything is done in the window: no command line and no batch files.

![Electron](https://img.shields.io/badge/Electron-Desktop-blue) ![Platform](https://img.shields.io/badge/Platform-Windows-lightgrey) ![Release](https://img.shields.io/badge/Release-v2.2.0-blue) ![License](https://img.shields.io/badge/License-MIT-yellow)

![Mixamo Downloader Sorter screenshot](docs/screenshot.png)

> **Credit:** this app is built on [Mixamo Downloader](https://github.com/UnderFusion/mixamo-downloader) by **UnderFusion** (MIT license). The login panel, the Mixamo export and download flow, rig folders, packs and the animation library all come from that project. All credit for the original app goes to UnderFusion.

---

## What's new in 2.2: My library

A **My library** tab next to the Mixamo panel shows what you have downloaded and checks it.

- **Browse** by category folder (Weapons → Rifle → Reload ...) or by pack, with a count for each. **Search** by name, Mixamo name or description.
- **GIF previews** play right in the list. Click an animation for a bigger preview, its Mixamo name, description, file paths and size, plus **Show in folder** and **Open FBX**.
- **Check all files** opens every FBX and GIF and makes sure it really is one: missing, empty, cut-off or damaged files are flagged. A full check of 3,188 animations takes a few seconds.
- **Problems** in one place: a filter for missing files, damaged files or missing previews. **Move them aside** puts damaged files into a `_Damaged files` folder (nothing is deleted), and **Download all animations** then fetches them again.
- Files in the folders that the library doesn't know about (your own copies, leftovers) are listed and left alone.

## What's new in 2.1

Version 2.1 is about long runs finishing on their own and never harming a library you already have.

- **Login runs out mid-run?** The download pauses and asks you to log in again in the Mixamo panel. As soon as you're back in, it carries on by itself. A login that Mixamo refreshes on its own is picked up too.
- **Failed items are tried again** once at the end of the run. Whatever still fails is listed under **Problems**, with the reason.
- **Stop is instant**, even while Mixamo has asked the app to wait. Closing the window during a download asks first, then stops cleanly and saves the library.
- **Your PC won't go to sleep** in the middle of a download, the taskbar button shows progress, and you get a notification when a run ends while the window is in the background.
- **File names never move between animations.** An animation keeps the file name it has in your library, so a new Mixamo animation with the same description can never take over an existing file. A file only counts as "already there" if no other animation's library entry points to it.
- **Wrong folder warning.** If you choose the folder *above* your animations folder, the app tells you which folder to pick instead and changes nothing. (Older versions could move the whole folder into `rig_25`.) Loose `.fbx` files of your own are never moved or deleted.
- **Library safety.** A backup of the library file (`animation-library-65.json.bak`) is made at the start of every run. If the library can't be read, the backup is used, or the run stops without touching anything. Saving retries when antivirus or a sync tool is holding the file.
- **Packs:** motions whose names differ only in upper/lower case get separate files, and pack motions no longer replace the library entry of the same standalone animation.
- **Leftovers** of downloads cut off by a crash or power cut (`.part` files) are cleaned up, and the file is downloaded again.
- **Windows-safe names** (no trailing dots, no reserved names like `CON`), an export that took too long can no longer be saved under the next animation's name, and the Mixamo panel gets no camera, microphone or location access.
- **App icon** and version details in the Windows app.

## What's new in 2.0

- **GUI only.** Download, fix GIF previews, sort a folder and undo sorting are all buttons in the app. The `.bat` files and command-line scripts are gone.
- **Category folders while downloading.** New animations are saved straight into their category folder, and their GIF previews into the same folder under `_GIF`. Packs stay in `_Packs`. Turn off **Save into category folders** to keep everything in one `Animations` folder.
- **Interface scaling.** Pick an **Interface size** from 75% to 200% (or press Ctrl + / Ctrl − / Ctrl 0, or Ctrl and the mouse wheel). The Mixamo panel has its own zoom (− / + above it, or Ctrl Shift + / −). Drag the line between the two panels to resize them. Below a certain width the panels stack. Sizes, zoom and window position are remembered.
- **Faster.** About twice as fast in a test against a simulated Mixamo with real-world delays:
  - Animations already on disk are found first, with no network calls. A full 3,188-animation folder is checked in a few seconds.
  - The next animations' details are fetched while the current one exports.
  - FBX and GIF files download in the background while the next export runs. Exports still go one at a time, which Mixamo needs.
  - Shorter wait between exports and quicker status checks, with an automatic slow-down when Mixamo says "too many requests" (HTTP 429).
- **Lighter.** The library file is saved every few seconds instead of after every file, files are written in the background, and the activity log keeps only the latest lines. Only one copy of the app runs at a time.
- **Safer files.** Downloads are written to a temporary file and renamed when complete, so a stopped download never leaves a broken `.fbx`.
- **Keeps your setup.** Your Mixamo login and chosen folder carry over from Mixamo Downloader 1.x. A folder sorted with the old sort script is recognised as it is.

Fixes carried over from this fork's 1.x version:

- **No more overwritten files.** Mixamo gives some different animations the same description (for example "Rifle Turn" and "Rifle Crouch Turn" are both "135 Degree Left Turn"). Shared descriptions get the short Mixamo name added, like `135 Degree Left Turn (Rifle Crouch Turn).fbx`, plus a number if they still clash.
- **Special characters.** Names with characters such as `…`, curly quotes, long dashes or accents are simplified, both for the file name and for the name sent to Mixamo.
- **Names with commas** (like "Legs Crossed, Reclining") are no longer treated as packs.
- **Complete animation list.** Repeats in Mixamo's paged list are removed, and animations already in your library are added back, so a run never misses any.

---

## Install and run

**Windows app:** build it once with the steps below (`npm run dist`), then double-click `Mixamo-Downloader-Sorter-2.2.0-portable.exe`. Nothing is installed. Windows may warn that the app is from an unknown publisher because it isn't code-signed: click **More info**, then **Run anyway**.

**From source** (needs [Node.js](https://nodejs.org/) 20 or newer):

```bash
git clone https://github.com/nowblank/mixamo-downloader_sorter.git
cd mixamo-downloader_sorter
npm install
npm start
```

To build the Windows app yourself: `npm run dist`. The portable `.exe` and a `.zip` appear in `dist/`.

You need a free [Mixamo](https://www.mixamo.com/) account.

---

## How to use

1. **Log in** to Mixamo in the left panel. The dot at the top turns green.
2. **Pick your character:** click any animation in the Mixamo panel. The app reads the **Character ID** from it. Left empty, your account's main character is used.
3. **Rig type:** pick the one that matches that character, like *Standard Skeleton (65)*. Each rig gets its own `rig_{N}` folder.
4. **Animations folder:** click **Choose** and pick the folder that holds (or should hold) `rig_65` and `_GIF`. Animations already there are skipped.
5. Click **Download all animations**. Progress, time left and counts show under the button. **Stop** keeps everything already downloaded; the next run carries on.
6. **Fix GIF previews** downloads missing previews and re-downloads pack previews, without touching FBX files.
7. **Refresh list** makes the next download fetch Mixamo's list again (it is kept for 24 hours otherwise).

**Folder tools** (open the section in the app):

- **Sort this folder into categories** moves standalone animations and their GIFs in a folder made with the old app, or with category folders turned off, into category folders. Packs are never moved. A backup of the library file is saved first, and running it again only moves what isn't sorted yet.
- **Undo sorting** moves them all back into one `Animations` folder.

The **About** button shows the credits and keyboard shortcuts. **Open full log** opens `download.log`.

### Categories

```
rig_65/Animations/
├── Weapons/   Rifle/ (Shoot and Aim, Reload, Walk, Run, Turn, Strafe, Crouch and Prone, Cover, ...), Pistol/, Bow/, Grenade/
├── Melee/     Sword and Shield, Great Sword, Sword, Axe, Dagger and Knife, Torch, Other
├── Locomotion/ Idle, Walk, Run, Turn, Strafe, Jump, Crouch and Sneak, Prone and Crawl, Roll and Flip, ...
├── Combat/    Boxing, Martial Arts, Punch and Kick, Block and Dodge
├── Reactions/ Hit, Death, Knockdown and Get Up
├── Emotes/    Gestures, Talking, Celebrate
├── Dance/, Sports/, Cover/, Parkour and Climbing/, Sitting and Lying/, Interaction/, Poses/,
└── Fitness/, Magic/, Creatures and Zombies/, Vehicles/, Swimming/, Other/
```

Every standalone Mixamo animation known today (2,446 of them) has a category in `src/data/sort-categories.json`. New ones are placed by the keyword rules in `src/categories.js`. If you move an animation to another folder by hand, the app finds it there next time (it goes by the library's paths) and won't download it again.

### Troubleshooting

**`Export failed: 404` on every animation.** The Character ID does not belong to your Mixamo account. Click any animation in the Mixamo panel so the ID is detected again, or clear the field. After 3 such failures the app stops and says so.

**Your Mixamo login ran out.** A yellow note appears and the download waits. Log in again in the Mixamo panel; the download carries on by itself. If it waits more than 30 minutes, it stops, and the next run carries on where it stopped.

**"has no animation library, but the folder inside it has one".** You chose the folder above your animations folder. Click **Choose** and pick the folder the message names.

**The download stopped after many errors in a row.** If 25 items fail in a row, the app stops (Mixamo is usually down or limiting requests). Check the log and run again later. Finished files are kept.

---

## Output structure

```
[your folder]/
├── animation-library-65.json   ← index of everything downloaded for the 65-bone rig
├── LIBRARY_README.md           ← generated description of the folder
├── rig_65/
│   ├── Animations/             ← standalone FBX files, in category folders
│   │   ├── Weapons/Rifle/Reload/Rifle Reload.fbx
│   │   └── ...
│   └── _Packs/                 ← pack animations, one folder per pack
│       └── [Pack Name]/*.fbx
├── rig_25/                     ← another rig, if you download one
└── _GIF/                       ← animated previews, shared by all rigs
    ├── Weapons/Rifle/Reload/Rifle Reload.gif
    ├── ...
    └── _Packs/[Pack Name]/*.gif
```

> **Why rig folders?** Mixamo exports animations on the skeleton of the character you have loaded. A character without finger bones gives 25-bone animations; the standard rig gives 65 bones with fingers. They are not interchangeable, so each bone count gets its own `rig_{N}` folder. GIF previews are the same for every rig, so they are stored once in `_GIF`.

---

## animation-library-{N}.json

One library file is generated per rig (`animation-library-65.json`, `animation-library-25.json`, …) and updated automatically during download. The `{N}` is the bone count. Each file includes:

| Field | Description |
|---|---|
| `id` | Mixamo product UUID |
| `description` | Full animation name (used as filename) |
| `rig_bones` | Bone count of this rig (e.g. `65`, `25`) |
| `character_id` | Mixamo character UUID used for the download |
| `pack` | Pack name, or `null` for standalone |
| `category` | *(standalone only)* category folder, like `Weapons/Rifle/Reload` |
| `fbx_file` | Relative path to the FBX file (includes the `rig_{N}/` prefix) |
| `gif_file` | Relative path to the GIF preview (shared `_GIF/` folder) |
| `fbx_downloaded` | `true` if the file exists on disk |
| `gif_downloaded` | `true` if the GIF exists on disk |
| `also_in_packs` | *(standalone only)* list of packs that contain this animation |
| `standalone_duplicate` | *(pack only)* reference to the standalone version if it exists |
| `thumbnail_animated` | CDN URL to the animated GIF preview |

### About duplicates

~600 out of ~745 pack animations are identical to standalone animations — same motion, same Mixamo `product_id`, just grouped into a themed pack. The library cross-references these so you can avoid loading duplicate files:

```js
// Load only unique animations (no pack duplicates) for the 65-bone rig
const lib = JSON.parse(fs.readFileSync('animation-library-65.json'));
const unique = lib.animations.filter(a => !a.pack || !a.standalone_duplicate);
```

---

## Notes

- The animation list cache, `download.log` and the window settings are kept in the app's data folder (`%APPDATA%\mixamo-downloader`), not in your animations folder.
- `animation-library-{N}.json.bak` next to the library is the copy from the start of the last run.
- Exports go one at a time, because Mixamo only runs one export per character. The app slows down by itself if Mixamo asks it to.
- `test/` has a simulated Mixamo used to check speed and behaviour without touching the real site (`npm test`): expired logins, failed downloads, Stop during long waits, damaged libraries, wrong folders, name changes and cut-off downloads.

---

## Disclaimer

This is an unofficial, educational tool, not affiliated with, authorized, or
endorsed by Adobe or Mixamo. It automates exports from **your own** Mixamo
account using your own login session. Mixamo animations are free for personal
and commercial use, but automated/bulk access may conflict with Adobe's Terms
of Use — use at your own risk and respect Mixamo's rate limits. You are solely
responsible for how you use this software and the downloaded animations. The
author accepts no liability for account actions or misuse.

---

## License

[MIT](LICENSE). Original app © UnderFusion. Changes in this fork are released under the same license.
