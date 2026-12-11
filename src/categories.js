/**
 * Category folders for standalone Mixamo animations.
 *
 * src/data/sort-categories.json lists a folder for every standalone animation
 * Mixamo had when it was made (by product id). The keyword rules below are the
 * fallback for animations that are not in that list, such as ones Mixamo adds later.
 */
/*
 * Keyword rules for sorting Mixamo animations into category folders.
 *
 * scripts/sort-categories.json already lists a category for every standalone
 * Mixamo animation known when it was made. These rules are only the fallback
 * for animations that are not in that list (for example ones Mixamo adds later).
 *
 * Layout is weapon-first: anything held with a rifle, pistol or bow goes under
 * Weapons/<weapon>/<action>, so all animations for one weapon stay together.
 *
 * Rules are checked from top to bottom against "<name> | <description>"
 * (lower case). The first rule that matches wins.
 */

const w = (words) => new RegExp(`\\b(?:${words})`, 'i');

// What the character is doing, used inside each weapon folder.
const WEAPON_ACTIONS = [
  ['Reload',          w('reload')],
  ['Equip',           w('equip|disarm|draw(?:ing)? |pull(?:ing)? out|put(?:ting)? (?:\\w+ )?away|put back|grab|holster|lower')],
  ['Hit and Death',   w('death|dying|dies|hit reaction|react|getting hit|shot\\b')],
  ['Cover',           w('cover')],
  ['Melee',           w('punch|kick|stab|butt\\b|butt strike|whip|smash|bayonet|melee|strike')],
  ['Shoot and Aim',   w('shoot|shooting|fire|firing|aim|gunplay|overdraw')],
  ['Crouch and Prone', w('crouch|prone|kneel|crawl')],
  ['Jump and Roll',   w('jump|roll|dive|diving|dodge|fall')],
  ['Strafe',          w('strafe|strafing|side ?step')],
  ['Turn',            w('turn')],
  ['Run',             w('run|running|sprint|jog')],
  ['Walk',            w('walk')],
  ['Idle',            w('idle|looking|examin|inspect|block')],
];

function weaponFolder(weapon, text) {
  for (const [folder, re] of WEAPON_ACTIONS) {
    if (re.test(text)) return `Weapons/${weapon}/${folder}`;
  }
  return `Weapons/${weapon}/Other`;
}

// [category folder, pattern]. Checked in order.
const RULES = [
  // ── Weapons (weapon first) ─────────────────────────────────────────
  ['Emotes/Gestures', w('(?:formal|informal|polite|quick) bow\\b')],   // bowing, not a bow weapon
  ['Weapons/Grenade', w('grenade')],
  ['@Bow',            w('bow\\b|arrow|archer')],
  ['@Pistol',         w('pistol|handgun|hand cannon|revolver')],
  ['@Rifle',          w('rifle|shotgun|gun\\b|guns\\b|firearm|machine gun|\\bsmg|assault')],

  // ── Melee weapons ──────────────────────────────────────────────────
  ['Melee/Torch',             w('torch')],
  ['Melee/Great Sword',       w('great ?sword|two hand(?:ed)? sword|greatsword')],
  ['Melee/Sword and Shield',  w('shield')],
  ['Melee/Axe',               w('axe\\b')],
  ['Melee/Dagger and Knife',  w('knife|dagger')],
  ['Melee/Sword',             w('sword|sheath|blade')],
  ['Melee/Other',             w('club|staff|melee weapon|spear|mace|hammer')],

  // ── Themed groups ──────────────────────────────────────────────────
  ['Poses',            w('pose\\b')],
  ['Sports/Baseball',  w('baseball|batter|pitch(?:er|ing)\\b|bunt')],
  ['Sports/Golf',      w('golf|putt')],
  ['Sports/Soccer',    w('soccer|goalkeeper|goalie|header|penalty')],
  ['Sports/Other',     w('football|basketball|volleyball|tennis|referee|quarterback|hockey|rugby')],
  ['Dance/Breakdance', w('breakdanc|bboy|b-boy|uprock|flair|windmill|headspin|freeze')],
  ['Dance/Hip Hop',    w('hip ?hop|twerk|booty|popping|locking|robot dance|shuffl')],
  ['Dance/Latin',      w('samba|salsa|rumba|tango|bachata|merengue|cha ?cha')],
  ['Dance/Other',      w('danc|ballet|macarena|charleston|can can|boogaloo|swing')],
  ['Fitness',          w('workout|squat|push ?up|crunch|sit ?up|burpee|jumping jacks?|plank|exercise|fitness|lunge|curl|stretch|warm(?:ing)? up|yoga')],
  ['Magic',            w('magic|spell|cast(?:ing)?\\b|conjur|summon')],
  ['Creatures and Zombies', w('zombie|mutant|orc\\b|dwarf|monster|vampir|creature|goblin|ogre|werewolf|clown')],
  ['Swimming',         w('swim|treading water')],
  ['Vehicles',         w('driv(?:e|ing)\\b|car\\b|helicopter|pilot|paddl|canoe|vehicle|steering|motorcycle|bike')],
  ['Parkour and Climbing', w('climb|hang\\b|hanging|freehang|ledge|edge\\b|vault|parkour|wall run|rope|ladder|shimmy|braced|lean(?:ing)? (?:square |on |against)|slide|backslide')],
  ['Cover',            w('cover')],

  // ── Things held or used ────────────────────────────────────────────
  ['Interaction', w('briefcase|phone|texting|cards\\b|dice|fax|wheelbarrow|holding an object|box\\b|tablet|laptop|keyboard')],
  ['Emotes/Gestures', w('shaking hands|handshake|agony|reject|threaten|yawn|military signal')],

  // ── Reactions ──────────────────────────────────────────────────────
  ['Reactions/Death',              w('death|dying|dies\\b|killed')],
  ['Reactions/Knockdown and Get Up', w('knock(?:ed)? (?:down|out|over)|getting up|get up|kip up|thrown')],
  ['Reactions/Hit',                w('hit\\b|hit reaction|react|stumbl|electrocut|impact|getting shot|bit\\b|flinch|receiv(?:e|ing)|getting rocked|strangl|victim|takedown')],

  // ── Sitting / lying ────────────────────────────────────────────────
  ['Sitting and Lying', w('sit\\b|sitting|seated|lying|laying|lay down|bed\\b|chair|sleep|asleep|couch')],

  // ── Combat ─────────────────────────────────────────────────────────
  ['Combat/Block and Dodge', w('block|dodg|evad|duck(?:ing)?\\b')],
  ['Combat/Martial Arts',    w('capoeira|sweep|roundhouse|martial|kung fu|karate|taekwondo|ginga|meia lua')],
  ['Combat/Boxing',          w('boxing|boxer|jab|uppercut|hook punch|cross punch')],
  ['Combat/Punch and Kick',  w('punch|kick|fight|combo|attack|elbow|knee strike|brawl|assassinat')],

  // ── Emotes ─────────────────────────────────────────────────────────
  ['Emotes/Celebrate', w('victory|celebrat|cheer|happy|clap|joy|excited|fist pump|winning')],
  ['Emotes/Talking',   w('talk|yell|argu|conversation|asking|calling|phone|shout|whisper')],
  ['Emotes/Gestures',  w('gesture|wav(?:e|ing)\\b|point|nod|shak(?:e|ing) head|agree|salut|angry|sad|cry(?:ing)?|thinking|thankful|bow(?:ing)?\\b|shrug|laugh|look(?:ing)? around|disappoint|defeat|bored|nervous|scared|terrified')],

  // ── Interaction ────────────────────────────────────────────────────
  ['Interaction', w('open|clos(?:e|ing)|door|pick(?:ing)? up|carry|carried|push|pull|lift|button|lever|hostage|drink|eat(?:ing)?\\b|playing|typing|texting|put(?:ting)? down|throw|catch|search|loot|kneel')],

  // ── Locomotion ─────────────────────────────────────────────────────
  ['Locomotion/Catwalk',           w('catwalk')],
  ['Locomotion/Injured and Drunk', w('injur|drunk|limp|wounded|tired')],
  ['Locomotion/Prone and Crawl',   w('prone|crawl|all fours')],
  ['Locomotion/Crouch and Sneak',  w('crouch|sneak|tiptoe|stealth')],
  ['Locomotion/Roll and Flip',     w('roll|flip|cartwheel|somersault')],
  ['Locomotion/Fall and Land',     w('fall|land(?:ing)?\\b|slip')],
  ['Locomotion/Jump',              w('jump|hop\\b|leap')],
  ['Locomotion/Start and Stop',    w('start walking|stop walking|to stop|stopping|idle to sprint|start sprint|start to run')],
  ['Locomotion/Strafe',            w('strafe|strafing|side ?step')],
  ['Locomotion/Turn',              w('turn|pivot|change direction')],
  ['Locomotion/Run',               w('run|running|sprint|jog')],
  ['Locomotion/Walk',              w('walk')],
  ['Locomotion/Idle',              w('idle|breathing|standing|waiting')],
];

/**
 * Pick a category folder (forward slashes, e.g. "Weapons/Rifle/Reload")
 * for an animation from its short name and description.
 */
function classify(name, description) {
  const text = `${name || ''} | ${description || ''}`.toLowerCase();
  for (const [folder, re] of RULES) {
    if (!re.test(text)) continue;
    if (folder.startsWith('@')) return weaponFolder(folder.slice(1), text);
    return folder;
  }
  return 'Other';
}


let known = null;
function knownCategories() {
  if (known) return known;
  try {
    known = require('./data/sort-categories.json').categories || {};
  } catch {
    known = {};
  }
  return known;
}

/** Category for one animation: the list first, then the keyword rules. */
function categoryFor(anim) {
  if (!anim) return 'Other';
  return knownCategories()[anim.id] || classify(anim.name, anim.description);
}

/** "Weapons/Rifle/Reload" -> safe folder names ["Weapons", "Rifle", "Reload"]. */
function categoryParts(category) {
  return String(category || 'Other')
    .split(/[\\/]/)
    .map(p => p.replace(/[<>:"|?*\x00-\x1f]+/g, '_').replace(/[. ]+$/, '').trim())
    .filter(p => p && p !== '.' && p !== '..');
}

module.exports = { classify, categoryFor, categoryParts };
