//! Category folders, like `Weapons/Rifle/Reload`.
//!
//! `data/sort-categories.json` has a folder for every single animation Mixamo had when it was made. The word rules below
//! are for animations that came later. They are the same rules as in version 2.2, so a folder sorted by it stays right.
//!
//! The layout is weapon first: everything for one weapon is together, and then split by what the character does.

use crate::names::Anim;
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

// What the character does, inside each weapon folder. The first line that fits counts.
const WEAPON_ACTIONS: &[(&str, &str)] = &[
    ("Reload", r"reload"),
    ("Equip", r"equip|disarm|draw(?:ing)? |pull(?:ing)? out|put(?:ting)? (?:\w+ )?away|put back|grab|holster|lower"),
    ("Hit and Death", r"death|dying|dies|hit reaction|react|getting hit|shot\b"),
    ("Cover", r"cover"),
    ("Melee", r"punch|kick|stab|butt\b|butt strike|whip|smash|bayonet|melee|strike"),
    ("Shoot and Aim", r"shoot|shooting|fire|firing|aim|gunplay|overdraw"),
    ("Crouch and Prone", r"crouch|prone|kneel|crawl"),
    ("Jump and Roll", r"jump|roll|dive|diving|dodge|fall"),
    ("Strafe", r"strafe|strafing|side ?step"),
    ("Turn", r"turn"),
    ("Run", r"run|running|sprint|jog"),
    ("Walk", r"walk"),
    ("Idle", r"idle|looking|examin|inspect|block"),
];

// Checked from top to bottom against "<name> | <description>". "@" means: then look at what the character does.
const RULES: &[(&str, &str)] = &[
    ("Emotes/Gestures", r"(?:formal|informal|polite|quick) bow\b"),
    ("Weapons/Grenade", r"grenade"),
    ("@Bow", r"bow\b|arrow|archer"),
    ("@Pistol", r"pistol|handgun|hand cannon|revolver"),
    ("@Rifle", r"rifle|shotgun|gun\b|guns\b|firearm|machine gun|\bsmg|assault"),
    ("Melee/Torch", r"torch"),
    ("Melee/Great Sword", r"great ?sword|two hand(?:ed)? sword|greatsword"),
    ("Melee/Sword and Shield", r"shield"),
    ("Melee/Axe", r"axe\b"),
    ("Melee/Dagger and Knife", r"knife|dagger"),
    ("Melee/Sword", r"sword|sheath|blade"),
    ("Melee/Other", r"club|staff|melee weapon|spear|mace|hammer"),
    ("Poses", r"pose\b"),
    ("Sports/Baseball", r"baseball|batter|pitch(?:er|ing)\b|bunt"),
    ("Sports/Golf", r"golf|putt"),
    ("Sports/Soccer", r"soccer|goalkeeper|goalie|header|penalty"),
    ("Sports/Other", r"football|basketball|volleyball|tennis|referee|quarterback|hockey|rugby"),
    ("Dance/Breakdance", r"breakdanc|bboy|b-boy|uprock|flair|windmill|headspin|freeze"),
    ("Dance/Hip Hop", r"hip ?hop|twerk|booty|popping|locking|robot dance|shuffl"),
    ("Dance/Latin", r"samba|salsa|rumba|tango|bachata|merengue|cha ?cha"),
    ("Dance/Other", r"danc|ballet|macarena|charleston|can can|boogaloo|swing"),
    ("Fitness", r"workout|squat|push ?up|crunch|sit ?up|burpee|jumping jacks?|plank|exercise|fitness|lunge|curl|stretch|warm(?:ing)? up|yoga"),
    ("Magic", r"magic|spell|cast(?:ing)?\b|conjur|summon"),
    ("Creatures and Zombies", r"zombie|mutant|orc\b|dwarf|monster|vampir|creature|goblin|ogre|werewolf|clown"),
    ("Swimming", r"swim|treading water"),
    ("Vehicles", r"driv(?:e|ing)\b|car\b|helicopter|pilot|paddl|canoe|vehicle|steering|motorcycle|bike"),
    ("Parkour and Climbing", r"climb|hang\b|hanging|freehang|ledge|edge\b|vault|parkour|wall run|rope|ladder|shimmy|braced|lean(?:ing)? (?:square |on |against)|slide|backslide"),
    ("Cover", r"cover"),
    ("Interaction", r"briefcase|phone|texting|cards\b|dice|fax|wheelbarrow|holding an object|box\b|tablet|laptop|keyboard"),
    ("Emotes/Gestures", r"shaking hands|handshake|agony|reject|threaten|yawn|military signal"),
    ("Reactions/Death", r"death|dying|dies\b|killed"),
    ("Reactions/Knockdown and Get Up", r"knock(?:ed)? (?:down|out|over)|getting up|get up|kip up|thrown"),
    ("Reactions/Hit", r"hit\b|hit reaction|react|stumbl|electrocut|impact|getting shot|bit\b|flinch|receiv(?:e|ing)|getting rocked|strangl|victim|takedown"),
    ("Sitting and Lying", r"sit\b|sitting|seated|lying|laying|lay down|bed\b|chair|sleep|asleep|couch"),
    ("Combat/Block and Dodge", r"block|dodg|evad|duck(?:ing)?\b"),
    ("Combat/Martial Arts", r"capoeira|sweep|roundhouse|martial|kung fu|karate|taekwondo|ginga|meia lua"),
    ("Combat/Boxing", r"boxing|boxer|jab|uppercut|hook punch|cross punch"),
    ("Combat/Punch and Kick", r"punch|kick|fight|combo|attack|elbow|knee strike|brawl|assassinat"),
    ("Emotes/Celebrate", r"victory|celebrat|cheer|happy|clap|joy|excited|fist pump|winning"),
    ("Emotes/Talking", r"talk|yell|argu|conversation|asking|calling|phone|shout|whisper"),
    ("Emotes/Gestures", r"gesture|wav(?:e|ing)\b|point|nod|shak(?:e|ing) head|agree|salut|angry|sad|cry(?:ing)?|thinking|thankful|bow(?:ing)?\b|shrug|laugh|look(?:ing)? around|disappoint|defeat|bored|nervous|scared|terrified"),
    ("Interaction", r"open|clos(?:e|ing)|door|pick(?:ing)? up|carry|carried|push|pull|lift|button|lever|hostage|drink|eat(?:ing)?\b|playing|typing|texting|put(?:ting)? down|throw|catch|search|loot|kneel"),
    ("Locomotion/Catwalk", r"catwalk"),
    ("Locomotion/Injured and Drunk", r"injur|drunk|limp|wounded|tired"),
    ("Locomotion/Prone and Crawl", r"prone|crawl|all fours"),
    ("Locomotion/Crouch and Sneak", r"crouch|sneak|tiptoe|stealth"),
    ("Locomotion/Roll and Flip", r"roll|flip|cartwheel|somersault"),
    ("Locomotion/Fall and Land", r"fall|land(?:ing)?\b|slip"),
    ("Locomotion/Jump", r"jump|hop\b|leap"),
    ("Locomotion/Start and Stop", r"start walking|stop walking|to stop|stopping|idle to sprint|start sprint|start to run"),
    ("Locomotion/Strafe", r"strafe|strafing|side ?step"),
    ("Locomotion/Turn", r"turn|pivot|change direction"),
    ("Locomotion/Run", r"run|running|sprint|jog"),
    ("Locomotion/Walk", r"walk"),
    ("Locomotion/Idle", r"idle|breathing|standing|waiting"),
];

type Rules = Vec<(&'static str, Regex)>;

fn compile(rules: &[(&'static str, &str)]) -> Rules {
    // "(?-u)" because "\b" and "\w" mean plain letters here.
    rules.iter().map(|(folder, words)| (*folder, Regex::new(&format!(r"(?-u)\b(?:{words})")).expect("a rule is written wrong"))).collect()
}

static ACTION: LazyLock<Rules> = LazyLock::new(|| compile(WEAPON_ACTIONS));
static RULE: LazyLock<Rules> = LazyLock::new(|| compile(RULES));
static KNOWN: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    let list: serde_json::Value = serde_json::from_str(include_str!("../data/sort-categories.json")).expect("the category list is damaged");
    list["categories"].as_object().unwrap().iter().filter_map(|(id, c)| Some((id.clone(), c.as_str()?.to_owned()))).collect()
});

/// The category by the word rules alone.
pub fn by_words(name: &str, description: &str) -> String {
    let text = format!("{name} | {description}").to_lowercase();
    let Some((folder, _)) = RULE.iter().find(|(_, r)| r.is_match(&text)) else { return "Other".into() };
    match folder.strip_prefix('@') {
        Some(weapon) => format!("Weapons/{weapon}/{}", ACTION.iter().find(|(_, r)| r.is_match(&text)).map_or("Other", |(a, _)| a)),
        None => (*folder).to_owned(),
    }
}

/// The category of an animation: the list first, then the word rules. Folders are divided by "/".
pub fn category(a: &Anim) -> String {
    KNOWN.get(&a.id).cloned().unwrap_or_else(|| by_words(&a.name, &a.description))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_folder_in_the_list_is_a_plain_name() {
        assert!(KNOWN.len() > 2400);
        for c in KNOWN.values().map(String::as_str).chain(RULES.iter().map(|(f, _)| f.trim_start_matches('@'))).chain(WEAPON_ACTIONS.iter().map(|(f, _)| *f)) {
            for part in c.split('/') {
                assert_eq!(crate::names::file_name(part), part, "{c}");
            }
        }
    }

    /// What version 2.2 answers for these made-up names. Written by 2.2's own code.
    #[test]
    fn same_answers_as_version_2_2() {
        let all: serde_json::Value = serde_json::from_str(include_str!("../tests/data/categories-by-2.2.json")).unwrap();
        for line in all.as_array().unwrap() {
            let [name, description, want] = [0, 1, 2].map(|i| line[i].as_str().unwrap());
            assert_eq!(by_words(name, description), want, "{name} | {description}");
        }
    }
}
