//! What each row of the advisor's list says about its word, beyond the score.
//!
//! Display only. Nothing here changes the order of the list — that is [`crate::search::ranked`]'s
//! — so a heal or a bonus shown here that Diggle's ranking does not weigh (the Diamond heal is
//! one) informs the player without moving a row.

use crate::game::save::Table;
use crate::observe::board::Tile;
use crate::score::Scorer;
use crate::search::{Candidate, Goal, Modifiers, Tier, MIN_MEANINGFUL_DAMAGE};
use crate::turn::TurnPlan;

/// The most rows the list is filled with. Enough to scroll through; cheap to rebuild every turn.
pub const ROW_CAP: usize = 500;

/// One row of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub rank: Item,
    pub word: String,
    /// The word's direct damage, as the game shows it. [`Row::afflictions`] is on top of it.
    pub score: i64,
    /// Toxin, ice and burn the word applies, paid by the enemy before it acts: see
    /// [`crate::search::Modifiers::afflictions`]. The ranking counts them as damage; the table
    /// shows them beside the hit, `33 +3 🧪 +1 ❄️` ([`afflictions_text`]).
    pub afflictions: crate::search::Afflictions,
    pub tier: Tier,
    /// The enemy's lexicon multiplier for this word, when it is not 1: a bonus, or a resist.
    pub bonus: Option<Bonus>,
    /// Health and armour this word is expected to give. Zero for most words.
    pub gain: crate::pick::Gains,
    /// What the word does: `kills`, `scares - on a free turn`. The spell its damage assumes is
    /// the Spell column's first entry, not repeated here — see [`spell_column`].
    pub effect: String,
    /// Each letter as typed, with the board index of the tile it goes into.
    pub letters: Vec<Letter>,
    /// Some tile of this word must be clicked: the keyboard would pick another
    /// ([`crate::typist::Typist::clicks`]). The list marks the row 🖱️.
    pub mouse: bool,
    /// The held spells this word would cast, each as the Spell column shows it, the cast first:
    /// see [`spell_column`].
    pub spells: Vec<Item>,
    /// The rapier carries this word's damage past the enemy's armour — see
    /// [`crate::search::Modifiers::pierces`].
    pub pierces: bool,
}

/// The enemy's lexicon multiplier for `word`, when it is not 1, and which lexicons it comes from.
///
/// The same accumulator as [`Modifiers::modifier_for_base`] — bonuses add, `mult + val - 1` per
/// match, and resists multiply (`utils/words.lua:219-242`) — started from 1 and without the corner
/// nerf, which is a property of the board rather than of the word.
pub fn bonus_of(mods: &Modifiers, word: &str) -> Option<Bonus> {
    let (mut mult, mut nerf) = (1.0, 1.0);
    let mut names = Vec::new();
    for (i, (words, v)) in mods.bonuses.iter().enumerate() {
        if words.contains(word) {
            match *v > 1.0 {
                true => mult += v - 1.0,
                false => nerf *= v,
            }
            names.extend(mods.bonus_names.get(i).cloned());
        }
    }
    let mult = mult * nerf;
    ((mult - 1.0f64).abs() > 1e-9).then_some(Bonus { mult, names })
}

/// A word's lexicon multiplier, above 1 or below, and the lexicons it came from (`Bone`, `Slime`).
#[derive(Debug, Clone, PartialEq)]
pub struct Bonus {
    pub mult: f64,
    pub names: Vec<String>,
}

/// A multiplier to two places without the trailing zeros: `2`, `1.5`, `1.25` — the user's call,
/// 2026-11-08.
fn multiplier(m: f64) -> String {
    let s = format!("{m:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl std::fmt::Display for Bonus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "x{}", multiplier(self.mult))?;
        // Just the emoji: they say which lexicon, and the user found the names noise. A lexicon
        // with no emoji keeps its name, so nothing drops out of sight.
        if !self.names.is_empty() {
            let marks: String = self
                .names
                .iter()
                .map(|n| lexicon_emoji(n).map(str::to_string).unwrap_or_else(|| format!(" {n}")))
                .collect();
            write!(f, " {}", marks.trim_start())?;
        }
        Ok(())
    }
}

/// What the player can get back this turn — health and armour — and what decides it.
#[derive(Debug, Clone, PartialEq)]
pub struct Heals {
    /// Damage that kills: post-status health plus armour, the figure every goal aims against.
    pub need: i64,
    pub missing: i64,
    pub bleed: i64,
    /// The Well-Rested overkill heal is live: [`crate::search::PlayerState::heals`].
    pub rested: bool,
    /// `onWoodKillGainHealth` is worn.
    pub wood_gear: bool,
    /// Armour the player can still gain before the cap — [`crate::pick::Room::armour`].
    pub armour_room: i64,
    /// `onWoodKillGainArmour` is worn (the Wooden buckler family).
    pub wood_armour: bool,
    /// Armour per silver tile from the Silver chain coif — [`crate::pick::Room::silver_armour`].
    pub silver_armour: i64,
    /// The gauntlet's or the scales' live links — [`crate::pick::Infinitives`].
    pub infinitives: crate::pick::Infinitives,
    /// The bassanello's wildcards per run — [`crate::pick::Preferences::wildcards_per_run`].
    pub wildcards_per_run: i64,
    /// The gem staves' queues — [`crate::pick::GemQueue`].
    pub gems: crate::pick::GemQueue,
}

impl Heals {
    pub fn from_save(plan: &TurnPlan, cs: &Table) -> Self {
        let current = cs.int_at("rpg.player.health").unwrap_or(0);
        let max = cs.int_at("rpg.player.maxHealth").unwrap_or(current);
        let flag = |f: &str| cs.path(&format!("rpg.player.gearFlags.{f}")).is_some();
        Heals {
            need: plan.deciding_health + plan.armour,
            missing: (max - current).max(0),
            bleed: bleed_of(cs),
            rested: plan.player.as_ref().is_some_and(|p| p.heals),
            wood_gear: flag("onWoodKillGainHealth"),
            armour_room: plan.picking.prefs.room.armour,
            wood_armour: flag("onWoodKillGainArmour"),
            silver_armour: plan.picking.prefs.room.silver_armour,
            infinitives: plan.picking.prefs.infinitives,
            wildcards_per_run: plan.picking.prefs.wildcards_per_run,
            gems: plan.picking.gems.clone(),
        }
    }

    /// Health and armour `c` is expected to give, each capped at what would land.
    ///
    /// Health, from three sources:
    ///
    /// - **Well-Rested overkill**: `floor(overkill / 2)` on a kill (`rpgview.lua:1195-1196`,
    ///   [`crate::rested::heal_from`]), skipped while bleeding (`:1080`).
    /// - **Wood-kill gear**: 4 on a kill made only of wood tiles, unless bleeding
    ///   (`onWoodKillGainHealth`, see [`crate::pick::Preferences::from_flags`]).
    /// - **A Diamond tile played last**: its heal and regen, kill or not — [`crate::pick::gains`],
    ///   which is also what Diggle's ranking counts.
    ///
    /// Armour, from three:
    ///
    /// - **Braced wood played last**: 4 per braced tile — [`crate::pick::gains`] again.
    /// - **The Silver chain coif**: per silver tile, on any word — [`crate::pick::gains`] too.
    /// - **Wood-kill armour gear**: 4 on a wood-only kill (`onWoodKillGainArmour`).
    ///
    /// A kill is judged as the goals judge it, against post-status health, so this agrees with
    /// Diggle's arithmetic rather than with a second reading of the same save. And on the word's
    /// reach, so a rapier word's overkill is counted past health alone, as `rpgview.lua:1207` does.
    pub fn of(&self, tiles: &[Tile], scorer: &Scorer, c: &Candidate) -> crate::pick::Gains {
        // Judged on the blow: an enemy the toxin finishes dies at the start of its turn, with no
        // word (`rpgview.enemyDeathChecks`, `rpgview.lua:1152-1170`), so neither the overkill heal
        // nor the wood-kill gear — the buckler — pays. The user's report, 2026-11-06.
        let blow = c.reach - c.afflictions.total();
        let kills = blow >= self.need;
        let wood_kill = kills && crate::pick::wood_only(tiles, &c.typed.tiles, scorer);
        let mut heal = 0;
        if self.rested && self.bleed == 0 && kills {
            heal += crate::rested::heal_from(blow, self.need);
        }
        if self.wood_gear && self.bleed == 0 && wood_kill {
            heal += 4;
        }
        let room = crate::pick::Room {
            armour: self.armour_room,
            health: (self.missing - heal).max(0),
            bleed: self.bleed,
            silver_armour: self.silver_armour,
        };
        let material = crate::pick::gains(tiles, &c.typed.tiles, scorer, room);
        let mut armour = material.armour;
        if self.wood_armour && wood_kill {
            armour += 4;
        }
        crate::pick::Gains {
            health: (heal + material.health).min(self.missing),
            armour: armour.min(self.armour_room.max(0)),
            infinitives: self.infinitives.created(&c.word),
            infinitives_from: self.infinitives.source,
            tiles: self.infinitives.effect(&c.word),
            wildcards: crate::pick::wildcards_queued(
                &c.word,
                tiles,
                &c.typed.tiles,
                scorer,
                self.wildcards_per_run,
            ),
            gems: self.gems.queued(&c.word),
            exclamations: 0,
        }
    }
}

/// The Gain column's text: `+3 ❤️ +4 🛡️ +1 💎 🧤 +2 ⬜ 2❗`, each part only when there is some, the
/// tile gains in the order they rank.
///
/// `💎` is the gems a gem staff queues, [`crate::pick::GemQueue`] — the user, 2026-11-07. Like the
/// wildcards, the count is what is queued, before what the word spends.
///
/// `⬜` is the wildcards the Bookkeepers bassanello queues, [`crate::pick::wildcards_queued`] — the
/// user, 2026-11-06. Signed like health and armour, because they are given to the player.
///
/// The last is the `!` marks the word clears, [`crate::pick::exclamations_cleared`] — the user,
/// 2026-11-06.
///
/// The infinitive is the emoji alone, no count: the user, 2026-11-04, *it's a binary question*.
/// Each item has exactly one link from any suffix, so a word queues one infinitive or none.
pub fn gain_text(g: crate::pick::Gains) -> String {
    join(&gain_items(g))
}

/// One thing a cell shows, and its tooltip: the user, 2026-11-07, *one tooltip per item gained, so
/// a "+2 ⬜" would have a tooltip like "Queues 2 wildcard tiles"*. An empty `tip` has none.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub text: String,
    pub tip: String,
}

impl Item {
    fn new(text: impl Into<String>, tip: impl Into<String>) -> Self {
        Item { text: text.into(), tip: tip.into() }
    }
}

/// A cell's text: its items, a space apart.
pub fn join(items: &[Item]) -> String {
    items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>().join(" ")
}

/// `n` and the noun, plural when `n` is not 1: `2 wildcard tiles`.
fn count(n: i64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The Gain column, item by item: [`gain_text`].
pub fn gain_items(g: crate::pick::Gains) -> Vec<Item> {
    let mut items = Vec::new();
    if g.health > 0 {
        items.push(Item::new(format!("+{} ❤️", g.health), format!("Restores {} health", g.health)));
    }
    if g.armour > 0 {
        items.push(Item::new(format!("+{} 🛡️", g.armour), format!("Gives {} armour", g.armour)));
    }
    if g.gems > 0 {
        items.push(Item::new(
            format!("+{} 💎", g.gems),
            format!("Queues {}", count(g.gems, "gem tile", "gem tiles")),
        ));
    }
    if g.wildcards > 0 {
        items.push(Item::new(
            format!("+{} ⬜", g.wildcards),
            format!("Queues {}", count(g.wildcards, "wildcard tile", "wildcard tiles")),
        ));
    }
    // Upgrades, then the queued infinitives: the order they rank in.
    if let Some(e) = g.tiles.filter(|e| e.upgrades + e.gilds > 0) {
        items.push(Item::new(format!("+{} ⬆️", e.upgrades + e.gilds), upgrade_tip(e)));
    }
    if g.infinitives > 0 {
        let emoji = g.infinitives_from.map_or("🔁", |f| f.emoji());
        items.push(Item::new(emoji, queue_tip(g)));
    }
    // A count, not a sign: these leave the board, and `+2` beside a heal would read as more of them.
    if g.exclamations > 0 {
        let n = g.exclamations as i64;
        items.push(Item::new(
            format!("{n}❗"),
            format!(
                "Brings {} to the bottom row, where {} off",
                count(n, "! tile", "! tiles"),
                if n == 1 { "it falls" } else { "they fall" }
            ),
        ));
    }
    items
}

/// The queued infinitives' tooltip: the suffix, the tiles it queues, and the gear. The user,
/// 2026-11-07: *the tooltip should be more specific about what happens*, and 2026-11-08: *more
/// specific about which infinitive tiles it queues up*.
fn queue_tip(g: crate::pick::Gains) -> String {
    let gear = g.infinitives_from.map(|f| format!(" ({})", f.name())).unwrap_or_default();
    let queued: Vec<String> =
        g.tiles.iter().flat_map(|e| e.queues.iter().flatten()).map(|s| suffix_tiles(s)).collect();
    match (g.tiles.and_then(|e| e.suffix), queued.is_empty()) {
        (Some(suffix), false) => {
            format!("Ends in -{suffix}: queues {}{gear}", queued.join("; and "))
        }
        _ => format!("Queues infinitive tiles{gear}"),
    }
}

/// The tiles one suffix link queues: a tile per letter, or one time in five the whole suffix on a
/// single tile (`generateSuffixGauntletTile`, `ui/objects/tile.lua:377-391`). `ED` reads "E and D
/// tiles, or one ED tile".
fn suffix_tiles(suffix: &str) -> String {
    let letters: Vec<String> = suffix.chars().map(String::from).collect();
    let each = match letters.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    format!("{each} tiles, or one {suffix} tile")
}

/// The upgrades' tooltip: the suffix's upgrades, then a seven-letter word's gilding.
fn upgrade_tip(e: crate::pick::TileEffect) -> String {
    let mut parts = Vec::new();
    if let (Some(suffix), true) = (e.suffix, e.upgrades > 0) {
        // Without the gilding of a tile already at the top: the game shows that, and the user
        // called it irrelevant, 2026-11-08.
        parts.push(format!(
            "Ends in -{suffix}: upgrades {} one material stage",
            count(e.upgrades, "random tile", "random tiles")
        ));
    }
    if e.gilds > 0 {
        parts.push(format!(
            "Seven letters: gilds {}",
            count(e.gilds, "random tile", "random tiles")
        ));
    }
    parts.join("\n")
}

/// What follows the hit in the damage column: ` +3 🧪 +1 ❄️ +2 🔥`, each only when there is some,
/// and empty when there is none.
pub fn afflictions_text(a: crate::search::Afflictions) -> String {
    affliction_items(a).iter().map(|i| format!(" {}", i.text)).collect()
}

/// [`afflictions_text`], item by item.
///
/// Bleed is shown as the stacks the word applies, as the game previews it, and explained: a flat
/// loss each turn, not the stack count ([`crate::search::Afflictions::bleed_stacks`]).
pub fn affliction_items(a: crate::search::Afflictions) -> Vec<Item> {
    let mut items: Vec<Item> = ticks(a)
        .iter()
        .filter(|(n, ..)| *n > 0)
        .map(|(n, emoji, what)| {
            Item::new(
                format!("+{n} {emoji}"),
                format!("{what}: the enemy loses {n} more health at the start of its turn"),
            )
        })
        .collect();
    if a.bleed_stacks > 0 {
        let n = a.bleed_stacks;
        let each = a.bleed.max(1);
        items.push(Item::new(
            format!("+{n} {BLEED}"),
            format!(
                "{n} bleed: at the start of each of its turns the enemy loses {each} health and \
                 the bleed wears down; while it bleeds it cannot heal"
            ),
        ));
    }
    items
}

/// The rapier's mark on a hit that ignores armour. The Advisor draws the game's rapier art in its
/// place; the emoji is what a plain-text view shows.
pub const RAPIER: &str = "🤺";
/// The window substitutes the Book of fire artwork for this text fallback.
pub const FIRE_BOOK: &str = "📕";

/// The Damage column, item by item: the hit, the rapier's mark, then [`affliction_items`]. The
/// hit leads so the numbers line up down the left-aligned column.
pub fn damage_items(r: &Row) -> Vec<Item> {
    let mut items = vec![Item::new(r.score.to_string(), "")];
    if r.pierces {
        items.push(Item::new(
            RAPIER,
            "Starts and ends with the same letter: the rapier's hit ignores armour",
        ));
    }
    items.extend(affliction_items(r.afflictions));
    items
}

/// The Mult. column: the multiplier and its lexicons, one item.
pub fn bonus_items(b: &Bonus) -> Vec<Item> {
    let lexicons = match b.names.as_slice() {
        [] => "these".to_string(),
        [one] => one.to_lowercase(),
        [rest @ .., last] => format!(
            "{} and {}",
            rest.iter().map(|n| n.to_lowercase()).collect::<Vec<_>>().join(", "),
            last.to_lowercase()
        ),
    };
    let tip = match b.mult == 0.0 {
        true => format!("This enemy takes no damage from {lexicons} words"),
        false => format!("This enemy takes x{} damage from {lexicons} words", multiplier(b.mult)),
    };
    vec![Item::new(b.to_string(), tip)]
}

/// The 🖱️ column: the mark, and how many tiles to click.
pub fn mouse_items(r: &Row) -> Vec<Item> {
    if !r.mouse {
        return Vec::new();
    }
    let n = r.letters.iter().filter(|l| l.click).count() as i64;
    let tiles = if n == 1 {
        "the underlined tile".to_string()
    } else {
        format!("the {n} underlined tiles")
    };
    let tip = format!(
        "Needs the mouse: click {tiles}; the keyboard would pick another with the same letter"
    );
    vec![Item::new("🖱️", tip)]
}

/// The player's bleed, as a whole number of stacks, and never zero while any is present.
///
/// Rounded **up** because presence is what cancels the heals (`rpgview.lua:1080`) — Diggle reads it
/// as presence too, in [`crate::turn::player_state`] — and a fraction rounded down to zero would
/// show a heal the game will not give.
pub fn bleed_of(cs: &Table) -> i64 {
    match cs.path("rpg.player.statusEffects.bleed").and_then(|v| v.as_f64()) {
        Some(b) if b > 0.0 => (b.ceil() as i64).max(1),
        _ => 0,
    }
}

/// The few words describing what playing this does, given the goal it was ranked for.
///
/// `kill` is the damage that kills, so a word outside the band can still say it kills — any hit
/// under `MaxDamage`, say.
///
/// **Blank when the enemy simply survives.** A hit that neither kills, scares nor breaks a scare's
/// ceiling has nothing to say beyond its damage, which has its own column; the user found a
/// `chip` label there to be noise.
///
/// `score` is the damage, which decides whether the word lands at all; `reach` is the damage as the
/// goal measures it ([`crate::search::Modifiers::reach`]), which decides whether it kills.
///
/// A [`Tier::Stall`] word says so before anything else: it deals nothing like any zero-damage word,
/// but it is listed above the killing words on purpose, and "no damage" would not say why.
///
/// ## How sure a kill is
///
/// The user, 2026-11-07: words called kills *often fall one damage short*. Two ways a kill can look
/// like that, each now said rather than folded into "kills":
///
/// - **The blow does not kill; its status does.** `after` is the toxin, ice and burn the word
///   applies ([`crate::search::Afflictions`]): if the blow alone, `reach - after`, falls short of
///   `kill`, the enemy is left standing on the hit and dies at the start of its turn, before it
///   acts (`rpgview.lua:1667-1676`) — `kills - status finishes it`.
/// - **No margin.** A kill goal aims [`crate::search::DAMAGE_BUFFER`] past lethal, so its band
///   carries that margin; the fallback tier does not — a hardest-hit list (overkill gold) and the
///   words short of the band land there. One reaching lethal but not the margin is
///   `kills - no margin`, the one most exposed to a point of model error.
pub fn effect(
    goal: Goal, tier: Tier, score: i64, reach: i64, kill: i64, after: i64,
) -> &'static str {
    let sure = |label: &'static str, margin: bool| {
        if reach - after < kill {
            "kills - status finishes it"
        } else if !margin && reach < kill + crate::search::DAMAGE_BUFFER {
            "kills - no margin"
        } else {
            label
        }
    };
    match (tier, goal) {
        (Tier::Stall, _) => "stalls - it cannot hit you",
        _ if score < MIN_MEANINGFUL_DAMAGE => "no damage",
        (Tier::InBand, Goal::Scare { .. }) => "scares",
        (Tier::InBand, Goal::RankedKill { .. } | Goal::FirstKill { .. }) => sure("kills", true),
        (Tier::InBand, _) => sure("kills", false),
        // On a free turn staying alive is the point, so it is worth saying.
        (Tier::Under, Goal::Hold { .. }) => "holds - it stays",
        (Tier::Under, _) => "",
        (Tier::Flees, _) => "scares - on a free turn",
        (Tier::Overshoot, _) => "overshoots - would kill",
        (Tier::Fallback, _) if reach >= kill => sure("kills", false),
        (Tier::Fallback, _) => "",
    }
}

/// Each letter as it is typed, against the board index of its tile. A wildcard shows the letter
/// typed into it, upper-cased like every other tile (the typist reports it in lower case).
/// `clicks` is [`crate::typist::Typist::clicks`] for the word, one entry per letter.
pub fn letters_of(tiles: &[Tile], c: &Candidate, clicks: &[bool]) -> Vec<Letter> {
    c.typed
        .steps()
        .enumerate()
        .map(|(n, (i, wild))| {
            let letter = match wild {
                Some(ch) => ch.to_ascii_uppercase().to_string(),
                None => tiles
                    .get(i)
                    .map(|t| match t.quality.ligature.as_deref().and_then(historical_glyph) {
                        Some(glyph) => glyph.to_string(),
                        None => t.letter.to_ascii_uppercase(),
                    })
                    .unwrap_or_default(),
            };
            let click = clicks.get(n).copied().unwrap_or(false);
            Letter { text: letter, tile: i, wildcard: wild.is_some(), click }
        })
        .collect()
}

/// One letter of a candidate word, as typed.
#[derive(Debug, Clone, PartialEq)]
pub struct Letter {
    pub text: String,
    /// Board index of the tile it is typed into.
    pub tile: usize,
    /// Typed into a wildcard, which the game draws as handwriting.
    pub wildcard: bool,
    /// The keyboard would pick another tile here, so this one is clicked — see
    /// [`crate::typist::Typist::clicks`]. Underlined in green when the user asks for it.
    pub click: bool,
}

/// The letter the game draws for a ligature tile, when that is a historical glyph.
///
/// The game picks a tile's face from its ligature sheet by `extra.ligature` first
/// (`ui/objects/tile.lua:40-73,97`), and these six cells of `ui/graphics/tiles/*_ligatures.png` are
/// letters in their own right rather than letters run together. Each counts as the letters the
/// tile carries (`rpg/effects/ligature/thorn.lua` and its neighbours). Digraphs drawn as ordinary
/// letters — `Th`, `Qu`, `ing` — are not in the list and show as text.
fn historical_glyph(ligature: &str) -> Option<&'static str> {
    Some(match ligature {
        "thorn" => "Þ",
        "eth" => "Ð",
        "ash" => "Æ",
        "ethel" => "Œ",
        "eszett" => "ß",
        "multiO" => "ꙮ",
        _ => return None,
    })
}

/// The Spell column: the spell to cast for the damage shown, first, then any other held spell
/// the word qualifies for.
///
/// **The only place the cast is named.** The effect column said `kills, cast Metal` for a day; the
/// user, 2026-11-07, found it not worth the words: the game puts up its own "Submit as" panel
/// whenever there is a choice, and the first entry here says which to press. A lone spell the
/// game casts by itself (`alwaysCastSpell`) needs no instruction at all. Each is its emoji alone — the user's call, the emoji say which — and
/// only a spell without one (UwU) is written out.
pub fn spell_column(cast: Option<&'static str>, qualifying: Vec<&'static str>) -> Vec<Item> {
    let mark = |heading: &str| spell_emoji(heading).unwrap_or(heading).to_string();
    let also = if cast.is_some() { "Also qualifies for" } else { "Qualifies for" };
    let mut out: Vec<Item> = cast
        .map(|c| Item::new(mark(c), format!("Cast {c}: the damage shown assumes it")))
        .into_iter()
        .collect();
    out.extend(
        qualifying
            .into_iter()
            .filter(|q| Some(*q) != cast)
            .map(|q| Item::new(mark(q), format!("{also} {q}"))),
    );
    out
}

/// The emoji for a lexicon, by the name a bonus carries (`Bone`, from `lexiconBonusBone`).
///
/// The user's choices, 2026-11-02 and -03: fire, cold, bone, wood, spider, slime, metal, and ❗ for
/// profanity — the mark on the profane book itself, and profane spells do produce `!` tiles. The
/// rest are filled in to match; the dictionaries are `utils/dictionaries/*.lua`.
pub fn lexicon_emoji(name: &str) -> Option<&'static str> {
    Some(match name {
        "Fire" => "🔥",
        "Ice" => "❄️",
        "Bone" => "💀",
        "Wood" => "🪵",
        "Spider" => "🕷️",
        "Swears" => "❗",
        "Axe" => "🪓",
        "Blood" => "🩸",
        "Iron" => "⛓️",
        "Metal" => "🤘",
        "Slime" => "🍮",
        "Tanuki" => "🦝",
        _ => return None,
    })
}

/// The emoji for a spell, by its `castHeading`. A spell checked against a dictionary shares that
/// dictionary's emoji, so a Bone bonus and casting Turn read as the same thing. UwU has none: the
/// user's call, its name is already the picture.
pub fn spell_emoji(heading: &str) -> Option<&'static str> {
    match heading {
        "Fire" => lexicon_emoji("Fire"),
        "Ice" => lexicon_emoji("Ice"),
        "Metal" => lexicon_emoji("Metal"),
        "Drain" => lexicon_emoji("Blood"),
        "Curse" => lexicon_emoji("Swears"),
        "Turn" | "Turn (if undead)" => lexicon_emoji("Bone"),
        "Four heal" => Some("💚"),
        "Vowels" => Some("🔤"),
        _ => None,
    }
}

const BLEED: &str = "🩸";

fn ticks(a: crate::search::Afflictions) -> [(i64, &'static str, &'static str); 3] {
    [(a.toxin, "🧪", "Toxin"), (a.ice, "❄️", "Ice"), (a.burn, "🔥", "Burn")]
}

/// Keep #1 first, then show the first qualifying play per effect before resuming at #2.
/// Spell and status names are distinct even when they share an icon (Drain and Bleed).
fn ranked_rows(
    cands: &[Candidate], cap: usize, mut qualifying: impl FnMut(&Candidate) -> Vec<&'static str>,
    diamonds: &[bool], mirror: bool,
) -> Vec<(usize, Item)> {
    let mut rows = Vec::new();
    if cap == 0 || cands.is_empty() {
        return rows;
    }
    rows.push((0, Item::new("1", "")));
    let mut seen = std::collections::HashSet::new();
    for (i, c) in cands.iter().enumerate() {
        if rows.len() == cap {
            break;
        }
        let mut pin = |name: &'static str, icon: &str, kind: &'static str| {
            if rows.len() < cap && seen.insert((kind, name)) {
                rows.push((i, Item::new(icon, format!("Best {kind} for {name} (#{})", i + 1))));
            }
        };
        for name in qualifying(c) {
            pin(name, spell_emoji(name).unwrap_or(name), "word");
        }
        for (n, icon, name) in ticks(c.afflictions) {
            if n > 0 {
                pin(name, icon, "attack");
            }
        }
        if c.afflictions.bleed_stacks > 0 {
            pin("Bleed", BLEED, "attack");
        }
        if c.typed.tiles.last().and_then(|&i| diamonds.get(i)) == Some(&true) {
            pin("a Diamond finish", "💎", "word");
        }
        // The Thorned mirror checks the submitted word, including wildcard substitutions.
        if mirror && !c.word.is_empty() && c.word.bytes().eq(c.word.bytes().rev()) {
            pin("the Thorned mirror (palindrome)", "🪞", "word");
        }
    }
    rows.extend(
        (1..cands.len()).take(cap - rows.len()).map(|i| (i, Item::new((i + 1).to_string(), ""))),
    );
    rows
}

/// The ordinary row may save a Corundum or recommend a different spell. Consider
/// every placement the solver offers, preferring the ordinary one on equal burn.
fn consider_fire(
    best: &mut Option<(i64, Candidate)>, plan: &TurnPlan, scorer: &Scorer,
    typist: &crate::typist::Typist<'_>, c: &Candidate,
) {
    let mods = &plan.mods;
    let Some(book) = &mods.spells else { return };
    let alternatives = typist.placements(&c.word);
    for typed in std::iter::once(&c.typed).chain(alternatives.iter().filter(|t| **t != c.typed)) {
        let tiles: Vec<_> = typed.tiles.iter().map(|&i| plan.tiles[i].clone()).collect();
        let burn = mods.burn_applied(scorer, &c.word, &tiles, Some("Fire"));
        if burn <= best.as_ref().map_or(0, |(n, _)| *n) {
            continue;
        }
        let base = crate::search::base_score(
            scorer,
            mods,
            &c.word,
            &tiles,
            Some(typed),
            typed.corners_used,
            plan.geom.corner_count(),
        );
        let hit = book.power().boost(base, crate::spells::School::Arcane)
            + mods.weapon.bonus_for(&c.word, &tiles).damage_delta;
        let afflictions = mods.afflictions(scorer, &c.word, &tiles);
        let score = hit.max(0) + afflictions.total();
        let reach = mods.reach(&c.word, score);
        *best = Some((
            burn,
            Candidate {
                word: c.word.clone(),
                typed: typed.clone(),
                cast: Some("Fire"),
                score,
                reach,
                pierces: c.pierces,
                tier: crate::search::tier_of(plan.goal, mods, score, reach),
                rank: None,
                afflictions,
            },
        ));
    }
}

/// The list's rows, at most `cap` of them.
pub fn rows(
    plan: &TurnPlan, cs: &Table, scorer: &Scorer, spells: &crate::spells::SpellBook,
    cands: &[Candidate], cap: usize,
) -> Vec<Row> {
    let heals = Heals::from_save(plan, cs);
    let flag = |f: &str| cs.path(&format!("rpg.player.gearFlags.{f}"));
    let falloff = crate::pick::Falloff {
        rows: 1 + flag("tileboard!bottom+").and_then(|v| v.as_f64()).unwrap_or(0.0).max(0.0)
            as usize,
        to_wildcard: flag("tileFalloffWildcardInstead").is_some(),
    };
    // One entry per tile, as the game's spell checks see them: a ligature is one tile (`TH`), and
    // a wildcard is the letter typed into it.
    let tile_letters = |c: &Candidate| -> Vec<String> {
        c.typed
            .steps()
            .map(|(i, wild)| match wild {
                Some(ch) => ch.to_ascii_uppercase().to_string(),
                None => {
                    plan.tiles.get(i).map(|t| t.letter.to_ascii_uppercase()).unwrap_or_default()
                }
            })
            .collect()
    };
    let typist = crate::typist::Typist::new(&plan.tiles, &plan.geom);
    let qualifying = |c: &Candidate| {
        if !spells.has_spells() {
            Vec::new()
        } else if spells.needs_letters(c.typed.tiles.len()) {
            spells.qualifying(&c.word, &tile_letters(c))
        } else {
            spells.qualifying(&c.word, &[])
        }
    };
    let diamonds: Vec<_> =
        plan.tiles.iter().map(|t| scorer.material_name(t) == Some("gemheal")).collect();
    let mirror = flag("onSubmitPalindromeGainAcidArmourLength").is_some()
        || flag("onSubmitPalindromeGiveToxicWeakLength").is_some();
    let mut fire = None;
    let can_burn = cs.path("rpg.enemy.statusEffects.burnImmune").is_none();
    let ranked = ranked_rows(
        cands,
        cap,
        |c| {
            let names = qualifying(c);
            if can_burn && names.contains(&"Fire") {
                consider_fire(&mut fire, plan, scorer, &typist, c);
            }
            names
        },
        &diamonds,
        mirror,
    );
    let mut selected: Vec<_> = ranked.into_iter().map(|(i, rank)| (&cands[i], rank)).collect();
    if let Some((burn, c)) = &fire {
        let rank = Item::new(FIRE_BOOK, format!("Cast Fire for the most burn (+{burn} stacks)"));
        selected.insert(1, (c, rank));
        selected.truncate(cap);
    }
    selected
        .into_iter()
        .map(|(c, rank)| (c, rank, typist.clicks(&c.typed)))
        .map(|(c, rank, clicks)| Row {
            rank,
            word: c.word.clone(),
            score: c.score - c.afflictions.total(),
            afflictions: c.afflictions,
            tier: c.tier,
            bonus: bonus_of(&plan.mods, &c.word),
            gain: crate::pick::Gains {
                exclamations: crate::pick::exclamations_cleared(
                    &plan.tiles,
                    &plan.geom,
                    &c.typed.tiles,
                    falloff,
                ),
                ..heals.of(&plan.tiles, scorer, c)
            },
            effect: effect(plan.goal, c.tier, c.score, c.reach, heals.need, c.afflictions.total())
                .to_string(),
            pierces: c.pierces,
            letters: letters_of(&plan.tiles, c, &clicks),
            mouse: clicks.iter().any(|&k| k),
            spells: spell_column(c.cast, qualifying(c)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observe::board::{Quality, Tile};
    use crate::search::{Candidate, Goal, Modifiers, Tier};
    use crate::typist::Typed;
    use std::collections::HashSet;
    use std::path::PathBuf;

    fn scorer() -> crate::score::Scorer {
        crate::score::Scorer::new(&PathBuf::from("../sternly-worded-adventures")).unwrap()
    }

    fn cand(word: &str, score: i64, tier: Tier, tiles: Vec<usize>) -> Candidate {
        let n = tiles.len();
        Candidate {
            word: word.into(),
            score,
            reach: score,
            pierces: false,
            tier,
            rank: None,
            typed: Typed { tiles, wildcards: vec![None; n], ..Typed::default() },
            cast: None,
            afflictions: Default::default(),
        }
    }

    #[test]
    fn effect_rows_search_past_the_cap_and_keep_shared_icons_distinct() {
        let mut list = vec![cand("ONE", 1, Tier::Fallback, vec![]); 8];
        list[0].afflictions.toxin = 1;
        list[1].afflictions.toxin = 3;
        list[7].word = "ICE".into();
        list[7].afflictions.ice = 1;
        let rows = ranked_rows(
            &list,
            5,
            |c| if c.word == "ICE" { vec!["Ice"] } else { vec![] },
            &[],
            false,
        );
        let labels: Vec<_> = rows.iter().map(|(i, item)| (*i, item.text.as_str())).collect();
        assert_eq!(labels, [(0, "1"), (0, "🧪"), (7, "❄️"), (7, "❄️"), (1, "2")]);
        assert_ne!(rows[2].1.tip, rows[3].1.tip);
    }

    fn heals(need: i64, missing: i64) -> Heals {
        Heals {
            need,
            missing,
            bleed: 0,
            rested: false,
            wood_gear: false,
            armour_room: 0,
            wood_armour: false,
            silver_armour: 0,
            infinitives: Default::default(),
            wildcards_per_run: 0,
            gems: Default::default(),
        }
    }

    #[test]
    fn bonus_is_none_at_one() {
        assert_eq!(bonus_of(&Modifiers::none(), "CAT"), None);
    }

    /// Lexicons add on one accumulator (`utils/words.lua:219-242`): two 1.5x make 2.0x.
    /// A resist shows below 1, and scales a bonus on the same word rather than adding to it.
    #[test]
    fn a_resist_shows_its_multiplier() {
        let set: std::collections::HashSet<String> = ["DAMN".to_string()].into();
        let mut mods = Modifiers::none();
        mods.bonuses = vec![(set.clone(), 0.7)];
        mods.bonus_names = vec!["Swears".into()];
        let b = bonus_of(&mods, "DAMN").expect("0.7 is not 1");
        assert!((b.mult - 0.7).abs() < 1e-9 && b.names == ["Swears"]);
        mods.bonuses.push((set, 1.5));
        mods.bonus_names.push("Fire".into());
        assert!((bonus_of(&mods, "DAMN").unwrap().mult - 1.05).abs() < 1e-9, "1.5, then x 0.7");
    }

    #[test]
    fn bonus_adds_lexicons() {
        let mut mods = Modifiers::none();
        let set: HashSet<String> = ["CAT".to_string()].into();
        mods.bonuses = vec![(set.clone(), 1.5), (set, 1.5)];
        mods.bonus_names = vec!["Fire".into(), "Ice".into()];
        let both = Bonus { mult: 2.0, names: vec!["Fire".into(), "Ice".into()] };
        assert_eq!(bonus_of(&mods, "CAT"), Some(both.clone()));
        assert_eq!(both.to_string(), "x2 🔥❄️", "the emoji say which, without words");
        for (m, shown) in [(2.0, "2"), (1.5, "1.5"), (1.25, "1.25"), (1.4, "1.4"), (10.0, "10")] {
            assert_eq!(multiplier(m), shown, "no trailing zeros");
        }
        let unknown = Bonus { mult: 1.5, names: vec!["Mystery".into()] };
        assert_eq!(unknown.to_string(), "x1.5 Mystery", "a lexicon with no emoji keeps its name");
        assert_eq!(bonus_of(&mods, "DOG"), None);
    }

    /// `floor(overkill / 2)`, capped at what is missing (`rpgview.lua:1195-1196`).
    #[test]
    fn overkill_heals_half_capped_at_missing() {
        let tiles: Vec<Tile> = "CAT".chars().map(|c| Tile::plain(&c.to_string())).collect();
        let h = Heals { rested: true, ..heals(5, 3) };
        let s = scorer();
        assert_eq!(h.of(&tiles, &s, &cand("CAT", 9, Tier::InBand, vec![0, 1, 2])).health, 2);
        assert_eq!(h.of(&tiles, &s, &cand("CAT", 20, Tier::InBand, vec![0, 1, 2])).health, 3);
        assert_eq!(h.of(&tiles, &s, &cand("CAT", 4, Tier::Fallback, vec![0, 1, 2])).health, 0);
    }

    /// A rapier word's damage goes to health alone, so its overkill — and the heal — are counted
    /// from its reach: 45 into an enemy on 42 behind 54 armour overkills by 3, not by -51.
    #[test]
    fn a_rapier_kill_heals_from_its_reach() {
        let tiles: Vec<Tile> = "SINGES".chars().map(|c| Tile::plain(&c.to_string())).collect();
        let h = Heals { rested: true, ..heals(96, 10) };
        let c = Candidate {
            reach: 99,
            pierces: true,
            ..cand("SINGES", 45, Tier::InBand, vec![0, 1, 2, 3, 4, 5])
        };
        assert_eq!(h.of(&tiles, &scorer(), &c).health, 1, "floor(3 / 2)");
    }

    /// Bleeding skips the heal branch (`rpgview.lua:1080`).
    #[test]
    fn no_overkill_heal_while_bleeding() {
        let tiles: Vec<Tile> = "CAT".chars().map(|c| Tile::plain(&c.to_string())).collect();
        let h = Heals { rested: true, bleed: 2, ..heals(5, 3) };
        assert_eq!(
            h.of(&tiles, &scorer(), &cand("CAT", 20, Tier::InBand, vec![0, 1, 2])).health,
            0
        );
    }

    /// `onWoodKillGainHealth`: 4 on a wood-only kill (`items/woodaugmentgear.lua`).
    #[test]
    fn a_wood_only_kill_heals_four_with_the_gear() {
        let tiles: Vec<Tile> = "EATZ".chars().map(|c| Tile::plain(&c.to_string())).collect();
        let h = Heals { wood_gear: true, ..heals(3, 10) };
        let s = scorer();
        assert_eq!(h.of(&tiles, &s, &cand("EAT", 3, Tier::InBand, vec![0, 1, 2])).health, 4);
        assert_eq!(
            h.of(&tiles, &s, &cand("ZEA", 12, Tier::InBand, vec![3, 0, 1])).health,
            0,
            "Z is gold"
        );
        assert_eq!(
            h.of(&tiles, &s, &cand("EAT", 2, Tier::Fallback, vec![0, 1, 2])).health,
            0,
            "no kill"
        ); // The user's report, 2026-11-06: a kill the toxin makes is no kill for the buckler.
        let poisoned = Candidate {
            afflictions: crate::search::Afflictions { toxin: 2, ..Default::default() },
            ..cand("EAT", 3, Tier::InBand, vec![0, 1, 2])
        };
        assert_eq!(h.of(&tiles, &s, &poisoned).health, 0, "the poison kills, not the blow");
        let both = Candidate {
            afflictions: crate::search::Afflictions { toxin: 2, ..Default::default() },
            ..cand("EAT", 5, Tier::InBand, vec![0, 1, 2])
        };
        assert_eq!(h.of(&tiles, &s, &both).health, 4, "the blow kills on its own");
    }

    /// A Diamond last: `3 × gems − bleed` healing and `3 × gems` regen
    /// (`rpg/effects/material/gemheal.lua`), kill or not, as [`crate::pick::gains`] counts them.
    #[test]
    fn a_diamond_played_last_heals_three_per_gem() {
        let mut tiles: Vec<Tile> = "CAT".chars().map(|c| Tile::plain(&c.to_string())).collect();
        tiles[2] = Tile {
            letter: "T".into(),
            quality: Quality { material: Some("gemheal".into()), ..Quality::default() },
        };
        let s = scorer();
        let c = cand("CAT", 1, Tier::Fallback, vec![0, 1, 2]);
        assert_eq!(heals(100, 10).of(&tiles, &s, &c).health, 3 + 3, "heal and regen");
        assert_eq!(Heals { bleed: 1, ..heals(100, 10) }.of(&tiles, &s, &c).health, 2 + 3);
        assert_eq!(heals(100, 2).of(&tiles, &s, &c).health, 2, "capped at what is missing");
        let first = cand("TCA", 1, Tier::Fallback, vec![2, 0, 1]);
        assert_eq!(heals(100, 10).of(&tiles, &s, &first).health, 0, "only when last");
        let middle = cand("ATC", 1, Tier::Fallback, vec![1, 2, 0]);
        let another = cand("ACT", 1, Tier::Fallback, vec![1, 0, 2]);
        let rows =
            ranked_rows(&[first, middle, c, another], 5, |_| vec![], &[false, false, true], false);
        assert_eq!(rows[1].0, 2);
        assert_eq!(rows[1].1.text, "💎");
        assert_eq!(rows.iter().filter(|(_, rank)| rank.text == "💎").count(), 1);
    }

    /// Braced wood last: 4 armour per braced tile, up to the cap — `FUD`, not `DAU`.
    #[test]
    fn braced_wood_last_shows_as_armour() {
        let mut tiles: Vec<Tile> = "FUD".chars().map(|c| Tile::plain(&c.to_string())).collect();
        tiles[2].quality = Quality { material: Some("woodbraced".into()), ..Quality::default() };
        let s = scorer();
        let h = Heals { armour_room: 10, ..heals(100, 0) };
        let fud = h.of(&tiles, &s, &cand("FUD", 4, Tier::InBand, vec![0, 1, 2]));
        assert_eq!((fud.armour, fud.health), (4, 0));
        assert_eq!(h.of(&tiles, &s, &cand("DUF", 4, Tier::InBand, vec![2, 1, 0])).armour, 0);
        let capped = Heals { armour_room: 2, ..heals(100, 0) };
        assert_eq!(capped.of(&tiles, &s, &cand("FUD", 4, Tier::InBand, vec![0, 1, 2])).armour, 2);
    }

    /// `onWoodKillGainArmour`: 4 armour on a wood-only kill, up to the cap.
    #[test]
    fn a_wood_only_kill_gives_four_armour_with_the_buckler() {
        let tiles: Vec<Tile> = "EATZ".chars().map(|c| Tile::plain(&c.to_string())).collect();
        let h = Heals { wood_armour: true, armour_room: 10, ..heals(3, 0) };
        let s = scorer();
        assert_eq!(h.of(&tiles, &s, &cand("EAT", 3, Tier::InBand, vec![0, 1, 2])).armour, 4);
        assert_eq!(h.of(&tiles, &s, &cand("EAT", 2, Tier::Fallback, vec![0, 1, 2])).armour, 0);
    }

    /// The Silver chain coif shows its armour on a word that does not kill: in `GYM`, `G` and `Y`
    /// are silver by their default material and `M` is not.
    #[test]
    fn the_silver_coif_shows_as_armour_kill_or_not() {
        let tiles: Vec<Tile> = "GYMA".chars().map(|c| Tile::plain(&c.to_string())).collect();
        let h = Heals { silver_armour: 1, armour_room: 10, ..heals(100, 0) };
        let s = scorer();
        assert_eq!(h.of(&tiles, &s, &cand("GYM", 4, Tier::Fallback, vec![0, 1, 2])).armour, 2);
    }

    /// The Gain column: health and armour, each only when there is some.
    #[test]
    fn gain_reads_as_hearts_and_shields() {
        let g = |health, armour| crate::pick::Gains { armour, health, ..Default::default() };
        assert_eq!(gain_text(g(0, 0)), "");
        assert_eq!(gain_text(g(3, 0)), "+3 ❤️");
        assert_eq!(gain_text(g(0, 4)), "+4 🛡️");
        assert_eq!(gain_text(g(3, 4)), "+3 ❤️ +4 🛡️");
        use crate::pick::InfinitiveSource::*;
        let inf = |n, from| crate::pick::Gains {
            infinitives: n,
            infinitives_from: Some(from),
            ..g(3, 0)
        };
        assert_eq!(gain_text(inf(1, Gauntlet)), "+3 ❤️ 🧤", "no count");
        assert_eq!(gain_text(inf(1, Justice)), "+3 ❤️ ⚖️");
        assert_eq!(
            gain_text(crate::pick::Gains { health: 0, ..inf(1, Gauntlet) }),
            "🧤",
            "alone too"
        );
        assert_eq!(gain_text(inf(0, Justice)), "+3 ❤️", "none queued, none shown");
        let bang = |n| crate::pick::Gains { exclamations: n, ..g(0, 4) };
        assert_eq!(gain_text(bang(2)), "+4 🛡️ 2❗");
        assert_eq!(gain_text(bang(0)), "+4 🛡️", "none cleared, none shown");
        let wild = |n| crate::pick::Gains { wildcards: n, ..inf(1, Gauntlet) };
        assert_eq!(gain_text(wild(2)), "+3 ❤️ +2 ⬜ 🧤", "before the infinitive, as ranked");
        let gem = |n| crate::pick::Gains { gems: n, ..wild(2) };
        assert_eq!(
            gain_text(gem(1)),
            "+3 ❤️ +1 💎 +2 ⬜ 🧤",
            "gems, wildcards, then it, as ranked"
        );
        assert_eq!(gain_text(wild(0)), "+3 ❤️ 🧤", "none queued, none shown");
    }

    #[test]
    fn afflictions_follow_the_hit() {
        use crate::search::Afflictions;
        assert_eq!(afflictions_text(Afflictions::default()), "");
        assert_eq!(afflictions_text(Afflictions { toxin: 3, ..Default::default() }), " +3 🧪");
        assert_eq!(
            afflictions_text(Afflictions { toxin: 3, ice: 1, burn: 2, bleed: 1, bleed_stacks: 6 }),
            " +3 🧪 +1 ❄️ +2 🔥 +6 🩸",
            "bleed shows its stacks, as the game previews them"
        );
        let bleed =
            affliction_items(Afflictions { bleed: 1, bleed_stacks: 6, ..Default::default() });
        assert_eq!(
            bleed[0].tip,
            "6 bleed: at the start of each of its turns the enemy loses 1 health and the bleed \
             wears down; while it bleeds it cannot heal"
        );
        assert_eq!(Afflictions { bleed: 1, bleed_stacks: 6, ..Default::default() }.total(), 1);
    }

    /// Any bleed is bleeding, as Diggle reads it, even one the save writes as a fraction.
    #[test]
    fn a_fractional_bleed_still_counts() {
        let cs = |b: &str| {
            crate::game::save::parse(&format!(
                "return {{ rpg = {{ player = {{ statusEffects = {{ bleed = {b} }} }} }} }}"
            ))
            .unwrap()
        };
        assert_eq!(bleed_of(&cs("2.5")), 3);
        assert_eq!(bleed_of(&cs("0.25")), 1);
        assert_eq!(bleed_of(&cs("2")), 2);
        assert_eq!(bleed_of(&crate::game::save::parse("return {}").unwrap()), 0);
    }

    /// A ligature the game draws as a historical letter shows that letter
    /// (`ui/objects/tile.lua:40-73`, `ui/graphics/tiles/*_ligatures.png`); others stay as text.
    #[test]
    fn historical_ligatures_show_their_glyph() {
        let lig = |letter: &str, ligature: Option<&str>| Tile {
            letter: letter.into(),
            quality: Quality { ligature: ligature.map(str::to_string), ..Quality::default() },
        };
        let tiles = vec![
            lig("TH", Some("thorn")),
            lig("TH", Some("eth")),
            lig("AE", Some("ash")),
            lig("OE", Some("ethel")),
            lig("SS", Some("eszett")),
            lig("O", Some("multiO")),
            lig("ING", None),
            lig("TH", None),
            lig("QU", None),
        ];
        let c = cand("X", 1, Tier::Fallback, (0..tiles.len()).collect());
        let shown: Vec<String> = letters_of(&tiles, &c, &[]).into_iter().map(|l| l.text).collect();
        assert_eq!(shown, ["Þ", "Ð", "Æ", "Œ", "ß", "ꙮ", "ING", "TH", "QU"]);
    }

    /// Every item in a cell has its own tooltip: the user, 2026-11-07, *one tooltip per item
    /// gained*.
    #[test]
    fn each_gain_has_its_own_tooltip() {
        let g = crate::pick::Gains {
            health: 3,
            armour: 4,
            gems: 1,
            wildcards: 2,
            exclamations: 1,
            infinitives: 1,
            infinitives_from: Some(crate::pick::InfinitiveSource::Gauntlet),
            tiles: Some(crate::pick::TileEffect {
                suffix: Some("ING"),
                queues: [Some("ED"), None],
                upgrades: 0,
                gilds: 0,
            }),
        };
        let items = gain_items(g);
        let pairs: Vec<(&str, &str)> =
            items.iter().map(|i| (i.text.as_str(), i.tip.as_str())).collect();
        assert_eq!(
            pairs,
            vec![
                ("+3 ❤️", "Restores 3 health"),
                ("+4 🛡️", "Gives 4 armour"),
                ("+1 💎", "Queues 1 gem tile"),
                ("+2 ⬜", "Queues 2 wildcard tiles"),
                ("🧤", "Ends in -ING: queues E and D tiles, or one ED tile (Infinitives gauntlet)"),
                ("1❗", "Brings 1 ! tile to the bottom row, where it falls off"),
            ]
        );
        assert_eq!(join(&items), gain_text(g), "the text is the items, a space apart");
        let scales = crate::pick::Gains {
            infinitives_from: Some(crate::pick::InfinitiveSource::Justice),
            tiles: Some(crate::pick::TileEffect {
                suffix: Some("ER"),
                queues: [Some("EST"), None],
                upgrades: 1,
                gilds: 0,
            }),
            ..g
        };
        let tips: Vec<(String, String)> =
            gain_items(scales).into_iter().map(|i| (i.text, i.tip)).collect();
        let tip = |text: &str| tips.iter().find(|(t, _)| t == text).map(|(_, tip)| tip.clone());
        assert_eq!(
            tip("⚖️").as_deref(),
            Some("Ends in -ER: queues E, S and T tiles, or one EST tile (Scales of justice)")
        );
        assert_eq!(
            tip("+1 ⬆️").as_deref(),
            Some("Ends in -ER: upgrades 1 random tile one material stage")
        );
        let texts: Vec<&str> = tips.iter().map(|(t, _)| t.as_str()).collect();
        let at = |t: &str| texts.iter().position(|x| *x == t).unwrap();
        assert!(at("+2 ⬜") < at("+1 ⬆️") && at("+1 ⬆️") < at("⚖️"), "in ranking order: {texts:?}");
        let sword = crate::pick::Gains {
            infinitives: 0,
            tiles: Some(crate::pick::TileEffect { gilds: 2, ..Default::default() }),
            ..crate::pick::Gains::default()
        };
        let items = gain_items(sword);
        assert_eq!(items.len(), 1);
        assert_eq!(
            (items[0].text.as_str(), items[0].tip.as_str()),
            ("+2 ⬆️", "Seven letters: gilds 2 random tiles")
        );
        let toxin = affliction_items(crate::search::Afflictions { toxin: 3, ..Default::default() });
        assert_eq!(toxin[0].tip, "Toxin: the enemy loses 3 more health at the start of its turn");
        let b = Bonus { mult: 1.4, names: vec!["Spider".into()] };
        assert_eq!(bonus_items(&b)[0].tip, "This enemy takes x1.4 damage from spider words");
        let b = Bonus { mult: 0.0, names: vec!["Fire".into()] };
        assert_eq!(bonus_items(&b)[0].tip, "This enemy takes no damage from fire words");
    }

    /// The spell to cast leads, with its emoji; other qualifying spells follow; a spell sharing a
    /// dictionary shows that dictionary's emoji.
    #[test]
    fn the_spell_column_leads_with_the_cast_and_its_emoji() {
        let texts = |items: Vec<Item>| items.into_iter().map(|i| i.text).collect::<Vec<_>>();
        assert_eq!(texts(spell_column(Some("Turn"), vec!["Turn", "Four heal"])), vec!["💀", "💚"]);
        assert_eq!(texts(spell_column(None, vec!["Fire"])), vec!["🔥"]);
        assert!(spell_column(None, vec![]).is_empty());
        assert_eq!(texts(spell_column(None, vec!["UwU"])), vec!["UwU"], "UwU is its own label");
        assert_eq!(texts(spell_column(Some("Metal"), vec!["Metal"])), vec!["🤘"]);
        let tips = |items: Vec<Item>| items.into_iter().map(|i| i.tip).collect::<Vec<_>>();
        assert_eq!(
            tips(spell_column(Some("Turn"), vec!["Turn", "Four heal"])),
            vec!["Cast Turn: the damage shown assumes it", "Also qualifies for Four heal"]
        );
        assert_eq!(tips(spell_column(None, vec!["Fire"])), vec!["Qualifies for Fire"]);
        assert_eq!(lexicon_emoji("Slime"), Some("🍮"));
        assert_eq!(lexicon_emoji("Swears"), Some("❗"), "the profane book's own mark");
    }

    /// Every dictionary the game ships has an emoji, so a bonus never shows a bare name by accident.
    #[test]
    fn every_lexicon_has_an_emoji() {
        let lex =
            crate::lexica::Lexica::load(&PathBuf::from("../sternly-worded-adventures")).unwrap();
        let statuses: std::collections::HashMap<String, f64> =
            lex.status_keys().iter().map(|k| (k.to_string(), 2.0)).collect();
        let names = lex.bonus_names(&statuses);
        assert!(names.len() >= 10, "{names:?}");
        for n in names {
            assert!(lexicon_emoji(&n).is_some(), "{n}");
        }
    }

    #[test]
    fn effects_match_goal_and_tier() {
        let kill = 5;
        let e = |goal: Goal, tier: Tier, score: i64| effect(goal, tier, score, score, kill, 0);
        assert_eq!(e(Goal::RankedKill { need: 5 }, Tier::InBand, 6), "kills");
        assert_eq!(
            e(Goal::RankedKill { need: 5 }, Tier::Fallback, 3),
            "",
            "survives: nothing to say"
        );
        assert_eq!(e(Goal::Scare { need: 2, below: 4 }, Tier::InBand, 3), "scares");
        assert_eq!(
            e(Goal::Scare { need: 2, below: 4 }, Tier::Under, 1),
            "",
            "a safe hit under a scare"
        );
        assert_eq!(
            e(Goal::Scare { need: 2, below: 4 }, Tier::Overshoot, 9),
            "overshoots - would kill"
        );
        assert_eq!(e(Goal::Scare { need: 2, below: 4 }, Tier::Fallback, 0), "no damage");
        assert_eq!(e(Goal::MaxDamage, Tier::Fallback, 9), "kills");
        // A rapier word: it kills on its reach, and lands or not on its damage.
        assert_eq!(effect(Goal::MaxDamage, Tier::Fallback, 3, 9, kill, 0), "kills");
        assert_eq!(effect(Goal::MaxDamage, Tier::Fallback, 0, 4, kill, 0), "no damage");
        // The user's report, 2026-11-07: say how sure a kill is.
        assert_eq!(e(Goal::MaxDamage, Tier::Fallback, 5), "kills - no margin", "lethal exactly");
        assert_eq!(e(Goal::MaxDamage, Tier::Fallback, 6), "kills", "one past it");
        assert_eq!(
            effect(Goal::MaxDamage, Tier::Fallback, 7, 7, kill, 3),
            "kills - status finishes it",
            "the blow leaves it on 1"
        );
        assert_eq!(
            effect(Goal::RankedKill { need: 6 }, Tier::InBand, 7, 7, kill, 2),
            "kills",
            "the blow alone is lethal, and a kill band already carries the margin"
        );
        assert_eq!(
            effect(Goal::RankedKill { need: 6 }, Tier::InBand, 6, 6, kill, 2),
            "kills - status finishes it"
        );
    }

    /// The row shows each letter against the tile it is typed into — wildcards as their letter.
    #[test]
    fn letters_name_the_tile_each_one_comes_from() {
        let tiles: Vec<Tile> = "C.T".chars().map(|c| Tile::plain(&c.to_string())).collect();
        let mut c = cand("CAT", 1, Tier::Fallback, vec![0, 1, 2]);
        c.typed.wildcards = vec![None, Some('a'), None];
        let l =
            |text: &str, tile, wildcard, click| Letter { text: text.into(), tile, wildcard, click };
        assert_eq!(
            letters_of(&tiles, &c, &[false, true, false]),
            vec![l("C", 0, false, false), l("A", 1, true, true), l("T", 2, false, false)],
            "the wildcard is flagged, so it can be drawn as the game draws it"
        );
    }
}
