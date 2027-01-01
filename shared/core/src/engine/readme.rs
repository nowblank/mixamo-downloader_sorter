//! `LIBRARY_README.md` in the animations folder: a description for whoever opens the folder, or for a program that uses it.

use super::start::different_packs;
use crate::library::{all_in, now, read};
use crate::names::{Anim, Entries, text};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

pub fn write(folder: &Path, all: &[Anim]) {
    // Nothing depends on this file, so one that can't be written is left out.
    let _ = fs::write(folder.join("LIBRARY_README.md"), contents(folder, all));
}

fn contents(folder: &Path, all: &[Anim]) -> String {
    let rigs: Vec<(u32, Entries)> = all_in(folder).into_iter().rev().map(|(rig, f)| (rig, read(&f).unwrap_or_default())).collect();
    let has = |e: &Entries, key: &str| e.values().filter(|e| e[key] == true).count();
    let rig_rows: Vec<String> = rigs
        .iter()
        .map(|(rig, e)| {
            let label = if *rig <= 26 { "No fingers (simplified)" } else { "Full rig (with fingers)" };
            format!("| {rig:>6} | {label:<30} | {:>6} | animation-library-{rig}.json |", has(e, "fbx_downloaded"))
        })
        .collect();
    let tree: Vec<String> = rigs
        .iter()
        .map(|(rig, e)| {
            let label = if *rig <= 26 { "no fingers" } else { "full rig" };
            format!("├── rig_{rig}/                   ← {} FBX files ({rig} bones, {label})\n│   ├── Animations/   (category folders)\n│   └── _Packs/", has(e, "fbx_downloaded"))
        })
        .collect();
    let entries: Entries = rigs.into_iter().flat_map(|(_, e)| e).collect();
    let singles: HashSet<&str> = all.iter().filter(|a| !a.is_pack()).map(|a| a.id.as_str()).collect();
    let (mut dup, mut in_packs, mut pack_rows) = (0, 0, vec![]);
    for p in different_packs(all) {
        let motions = p.motions.as_deref().unwrap_or_default();
        let both = motions.iter().filter(|m| m.product_id.as_deref().is_some_and(|id| singles.contains(id))).count();
        dup += both;
        in_packs += motions.len();
        pack_rows.push(format!("| {:<38} | {:>3} | {both:>3} dup + {:>3} unique |", p.name, motions.len(), motions.len() - both));
    }
    pack_rows.sort();
    let (rig_rows, tree, pack_rows, now) = (rig_rows.join("\n"), tree.join("\n│\n"), pack_rows.join("\n"), now());
    let (total, unique, fbx, gif) = (entries.len(), in_packs - dup, has(&entries, "fbx_downloaded"), has(&entries, "gif_downloaded"));
    let standalone = entries.values().filter(|e| text(e, "pack").is_none()).count();
    format!(
        r#"# Mixamo Animation Library

Generated: {now}
Source: Mixamo (mixamo.com)

---

## Rig Variants

This library contains animations downloaded for multiple character rigs.
Each rig gets its own subfolder and library file.

| Bones | Description                    | FBX files | Library file |
|-------|--------------------------------|-----------|--------------|
{rig_rows}

---

## Folder Structure

All paths are relative to this file's location (the animations root folder).

```
[this folder]/
│
├── LIBRARY_README.md
│
{tree}
│
└── _GIF/                       ← shared animated preview GIFs (all rigs)
    ├── [Category]/*.gif        ← standalone animation previews
    └── _Packs/
        └── [Pack Name]/*.gif
```

---

## Statistics (all rigs combined)

| Category                   | Count  |
|----------------------------|--------|
| Total animations           | {total:>6} |
| Standalone                 | {standalone:>6} |
| Pack animations            | {in_packs:>6} |
| — duplicates of standalone | {dup:>6} |
| — unique to packs only     | {unique:>6} |
| FBX files on disk          | {fbx:>6} |
| GIF files on disk          | {gif:>6} |

---

## Duplicate Animations Explained

**{dup} animations appear BOTH as standalone AND inside a pack.**

Mixamo packs are themed bundles — most of their content is a curated selection
of animations that also exist individually in the catalog.
They share the **same Mixamo product_id** — it is literally the same file.

---

## Library JSON Fields

| Field                  | Type        | Description |
|------------------------|-------------|-------------|
| `id`                   | string      | Mixamo product UUID (primary key) |
| `motion_id`            | string      | Mixamo motion UUID |
| `source`               | string      | Always `"mixamo"` |
| `type`                 | string      | Always `"Motion"` |
| `name`                 | string      | Short display name |
| `description`          | string      | Full name used as filename |
| `character_type`       | string      | Rig type, e.g. `"human"` |
| `rig_bones`            | number      | Number of bones in the downloaded rig |
| `character_id`         | string      | Mixamo character UUID used for download |
| `pack`                 | string/null | Pack name, or `null` for standalone |
| `pack_description`     | string/null | All motion names in the pack, comma-separated |
| `fbx_file`             | string      | Relative path to .fbx from this file |
| `gif_file`             | string      | Relative path to .gif preview from this file |
| `fbx_downloaded`       | boolean     | `true` if .fbx exists on disk |
| `gif_downloaded`       | boolean     | `true` if .gif exists on disk |
| `also_in_packs`        | string[]    | *(standalone only)* pack names that include this animation |
| `standalone_duplicate` | object/null | *(pack only)* reference to standalone version if exists |
| `thumbnail`            | string      | CDN URL to static PNG preview |
| `thumbnail_animated`   | string      | CDN URL to animated GIF preview |
| `updated_at`           | string      | ISO 8601 timestamp |

---

## Packs

| Pack Name                              | Motions | Content |
|----------------------------------------|---------|---------|
{pack_rows}

---

## Using This Library

### Load all standalone animations for a specific rig
```js
const lib = JSON.parse(fs.readFileSync('animation-library-65.json'));
const standalone = lib.animations.filter(a => !a.pack && a.fbx_downloaded);
```

### Find animations from a specific pack
```js
const pack = lib.animations.filter(a => a.pack === 'Breakdance Pack');
```

### Avoid loading duplicate files
```js
const unique = lib.animations.filter(a => !a.pack || !a.standalone_duplicate);
```
"#
    )
}
