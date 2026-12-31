//! Lexica: themed word lists that some enemies resist or are immune to.
//!
//! This is a **correctness** concern, not a refinement. `words.getWordBonusModifier`
//! (`utils/words.lua:219-242`) walks the enemy's statuses and, for each one naming a lexicon the word
//! belongs to:
//!
//! ```lua
//! if val > 1 then mult = mult + val - 1   -- bonus
//! else            nerf = nerf * val        -- resist, and val may be 0
//! ```
//!
//! `val = 0` means **immune**: `nerf * 0` makes the word score zero. So playing a bone word against a
//! bone-immune enemy does no damage at all. Both halves are modelled ([`Lexica::bonus_sets`]), so a
//! resisted word is scored down — to zero when immune — rather than dropped: it can still be worth
//! playing for what it gains, and the advisor lists it with its multiplier.
//!
//! ## The chain, and why it needs a `require` shim
//!
//! `utils/dictionaries/bone.lua` is a descriptor: `key = 'bone'`, `subkey = 'Bone'`,
//! `lexicon = require'utils.lexica.bones'`. `utils/dictionaries.lua:23` then derives the status key as
//! `'lexiconBonus' .. (subkey or key)` — so `lexiconBonusBone`. The descriptor cannot be read as plain
//! data because of that `require`, so each required module is represented by a stub with its name.
//!
//! Lexicon files themselves are plain data: `return { abarthrosis=1, acanthous=2, … }`, lowercase keys.

use crate::game::save::{parse, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// A themed word list and the enemy-status key that modifies it.
pub struct Lexicon {
    /// The dictionary's own key — `axe`, `fire`, `ice`, `iron`, `metal`, `wood` and the rest.
    /// Distinct from the lexicon *file* it loads (`axe` reads `utils.lexica.lumberjack`), and it is
    /// the name the `wordScoreBonusInDict*` gear is written against.
    pub key: String,
    /// e.g. `lexiconBonusBone` — the key that appears in `rpg.enemy.statusEffects`.
    pub status_key: String,
    /// Uppercased words, to match the search's representation.
    pub words: HashSet<String>,
}

pub struct Lexica {
    lexicons: Vec<Lexicon>,
    /// Descriptors that could not be read, so a missing lexicon is visible rather than assumed absent.
    problems: Vec<String>,
}

impl Lexica {
    /// [`Lexica::load`], read once per game folder and version and kept in memory — see
    /// [`crate::game::version`].
    pub fn cached(game_dir: &Path) -> Result<std::sync::Arc<Self>, crate::Error> {
        static LOADED: crate::game::version::ByVersion<Lexica> =
            crate::game::version::ByVersion::new();
        LOADED.get(game_dir, Self::load)
    }

    pub fn load(game_dir: &Path) -> Result<Self, crate::Error> {
        let dir = game_dir.join("utils/dictionaries");
        let mut lexicons = Vec::new();
        let mut problems = Vec::new();
        let entries = std::fs::read_dir(&dir)?;
        for e in entries.filter_map(|e| e.ok()) {
            let path = e.path();
            // Since v56.8 main.lua describes the full search dictionary, not a themed bonus.
            if path.ends_with("main.lua") || path.extension().and_then(|s| s.to_str()) != Some("lua")
            {
                continue;
            }
            match Self::load_one(game_dir, &path) {
                Ok(Some(l)) => lexicons.push(l),
                Ok(None) => {}
                Err(err) => problems.push(format!("{}: {err}", path.display())),
            }
        }
        Ok(Lexica { lexicons, problems })
    }

    fn load_one(game_dir: &Path, descriptor: &Path) -> Result<Option<Lexicon>, crate::Error> {
        let src = std::fs::read_to_string(descriptor)?;
        // Ignore preload functions (aeiou) and keep Tanuki's tutorial-only edit on the
        // stub. The static list still comes from the module named by the descriptor.
        let table = crate::game::save::parse_module_named(&format!(
            "local persistent = {{ tutorials = {{}} }}\n{src}"
        ))?;
        let Some(key) = table.str_at("key") else { return Ok(None) };
        // `utils/dictionaries.lua:23`: lexiconBonusKey defaults to 'lexiconBonus'..(subkey or key).
        let suffix = table.str_at("subkey").unwrap_or(key);
        let status_key = table
            .str_at("lexiconBonusKey")
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("lexiconBonus{suffix}"));
        let Some(module) = table.str_at("lexicon.__module") else { return Ok(None) };

        let rel = module.replace('.', "/");
        let lex_path = game_dir.join(format!("{rel}.lua"));
        let lex_src = std::fs::read_to_string(&lex_path)?;
        // Newer lexica check the word language before returning the English table.
        // Keep the same English word set as the solver without loading game modules.
        let lex = parse(&format!(
            "local function require(n) if n == 'utils.wordlanguage' then return 'en' end end\n{lex_src}"
        ))?;
        let words: HashSet<String> = lex.map.keys().map(|w| w.to_ascii_uppercase()).collect();
        if words.is_empty() {
            return Err(crate::Error::Config(format!("empty lexicon {}", lex_path.display())));
        }
        Ok(Some(Lexicon { key: key.to_string(), status_key, words }))
    }

    /// The word set behind a dictionary key, for the `wordScoreBonusInDict*` gear.
    pub fn words_for(&self, key: &str) -> Option<&HashSet<String>> {
        self.lexicons.iter().find(|l| l.key == key).map(|l| &l.words)
    }

    pub fn len(&self) -> usize {
        self.lexicons.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lexicons.is_empty()
    }

    /// Descriptors that failed to load. Must be inspected: a lexicon we failed to read is one whose
    /// immunity we cannot honour, so words from it could be played into a zero-damage turn.
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    pub fn status_keys(&self) -> Vec<&str> {
        self.lexicons.iter().map(|l| l.status_key.as_str()).collect()
    }

    /// Is this word in **any** lexicon, regardless of the enemy?
    ///
    /// For measurement, not play. Comparing our score to the game's requires a word no lexicon can
    /// touch: a bonus we do not model would inflate the game's answer, and we would read our own
    /// blind spot as a scoring error.
    pub fn contains_anywhere(&self, word: &str) -> bool {
        let up = word.to_ascii_uppercase();
        self.lexicons.iter().any(|l| l.words.contains(&up))
    }

    /// Lexicons this enemy takes more or less damage from, with their status values: above 1 a
    /// bonus, below 1 a resist, 0 immune. A value of exactly 1 changes nothing and is left out.
    ///
    /// `utils/words.lua:219-242` accumulates `mult = mult + val - 1` for every bonus naming a
    /// lexicon the word belongs to, so several bonuses stack additively on one word — a slime with
    /// `lexiconBonusFire = 1.2` and `lexiconBonusIce = 1.5` (`rpg/enemies/slimes.lua:294-295`) pays
    /// 1.7x on a word that is both. A resist instead multiplies `nerf`, beside the corner nerf:
    /// the common human takes 0.7x from swears (`rpg/enemies/humans.lua:56`), a fire elemental
    /// nothing from fire words (`rpg/enemies/elementals.lua:113`). See
    /// [`crate::search::Modifiers::modifier_for_base`].
    ///
    /// Resisted words used to be excluded from the search outright, which was safe while the only
    /// question was "does this kill", but hid words whose gains could make them the right play —
    /// the user's call, 2026-11-08, to score them instead.
    ///
    /// These used to be ignored on the argument that under-scoring is safe. That was true while
    /// every goal was "at least N" and being wrong only cost turns. It stopped being true with
    /// [`crate::search::Goal::Scare`], which has an upper bound: under-scoring a word by 1.5x can
    /// carry it past the lethal line and kill an enemy we meant to frighten.
    pub fn bonus_sets(&self, statuses: &HashMap<String, f64>) -> Vec<(HashSet<String>, f64)> {
        let mut out = Vec::new();
        for lex in &self.lexicons {
            if let Some(&v) = statuses.get(&lex.status_key) {
                if v != 1.0 {
                    out.push((lex.words.clone(), v));
                }
            }
        }
        out
    }

    /// The names of [`Lexica::bonus_sets`], in the same order: each lexicon's status key less its
    /// `lexiconBonus` prefix, so `lexiconBonusBone` reads `Bone`.
    pub fn bonus_names(&self, statuses: &HashMap<String, f64>) -> Vec<String> {
        self.lexicons
            .iter()
            .filter(|lex| statuses.get(&lex.status_key).is_some_and(|&v| v != 1.0))
            .map(|lex| lex.status_key.trim_start_matches("lexiconBonus").to_string())
            .collect()
    }

    /// Reads `rpg.enemy.statusEffects` into a flat map.
    pub fn statuses_from_save(save: &crate::game::save::Table) -> HashMap<String, f64> {
        let mut out = HashMap::new();
        if let Some(t) = save.table_at("rpg.enemy.statusEffects") {
            for (k, v) in &t.map {
                match v {
                    Value::Int(i) => {
                        out.insert(k.clone(), *i as f64);
                    }
                    Value::Num(n) => {
                        out.insert(k.clone(), *n);
                    }
                    Value::Bool(b) => {
                        out.insert(k.clone(), if *b { 1.0 } else { 0.0 });
                    }
                    _ => {}
                }
            }
        }
        out
    }

    /// Enemy statuses that change a word's score and that nothing here accounts for.
    ///
    /// Currently empty by construction: the only non-lexicon score status in the game is
    /// `resistCornerless`, and [`crate::search::Modifiers`] now models it from the board geometry.
    /// The function stays because the list is a property of the game, not of us — a new status
    /// belongs here the day it appears, and an empty return should mean "checked", not "never
    /// looked".
    pub fn unmodelled(&self, statuses: &HashMap<String, f64>) -> Vec<String> {
        let known: HashSet<&str> = self.status_keys().into_iter().collect();
        let mut out: Vec<String> = statuses
            .keys()
            .filter(|k| !known.contains(k.as_str()) && Self::affects_score_unmodelled(k))
            .cloned()
            .collect();
        out.sort();
        out
    }

    /// Statuses that change a word's score other than through a lexicon, and that we do not model.
    fn affects_score_unmodelled(_key: &str) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn game_dir() -> PathBuf {
        PathBuf::from("../sternly-worded-adventures")
    }

    fn present() -> bool {
        game_dir().join("utils/dictionaries/bone.lua").is_file()
    }

    #[test]
    fn loads_the_lexica_with_their_status_keys() {
        if !present() {
            eprintln!("SKIP: game source not present");
            return;
        }
        let lx = Lexica::load(&game_dir()).unwrap();
        assert!(lx.problems().is_empty(), "problems: {:?}", lx.problems());
        assert!(lx.words_for("main").is_none());
        assert!(lx.len() >= 8, "expected several lexica, got {}", lx.len());
        // Derived per `utils/dictionaries.lua:23` from subkey 'Bone'.
        assert!(lx.status_keys().contains(&"lexiconBonusBone"), "keys: {:?}", lx.status_keys());
    }

    #[test]
    fn resists_and_immunities_are_kept_beside_bonuses() {
        if !present() {
            eprintln!("SKIP: game source not present");
            return;
        }
        let lx = Lexica::load(&game_dir()).unwrap();
        // val = 0 is immunity and 0.7 a resist: both scale the word rather than drop it.
        for v in [0.0, 0.7, 2.0] {
            let statuses = HashMap::from([("lexiconBonusBone".to_string(), v)]);
            let sets = lx.bonus_sets(&statuses);
            assert_eq!(sets.len(), 1, "lexiconBonusBone = {v} is kept");
            // A word from the bone lexicon, verified present in `utils/lexica/bones.lua`.
            assert!(sets[0].0.contains("AITCHBONE") && sets[0].1 == v);
            assert_eq!(lx.bonus_names(&statuses), vec!["Bone".to_string()]);
        }
    }

    #[test]
    fn a_value_of_one_changes_nothing_and_is_left_out() {
        if !present() {
            eprintln!("SKIP: game source not present");
            return;
        }
        let lx = Lexica::load(&game_dir()).unwrap();
        let statuses = HashMap::from([("lexiconBonusBone".to_string(), 1.0)]);
        assert!(lx.bonus_sets(&statuses).is_empty());
        assert!(lx.bonus_names(&statuses).is_empty());
        assert!(lx.bonus_sets(&HashMap::new()).is_empty());
    }

    #[test]
    fn the_real_crypt_enemy_has_no_lexicon_immunities() {
        if !present() {
            eprintln!("SKIP: game source not present");
            return;
        }
        // The captured fight: "Amorphous". Its statusEffects must not silently exclude anything, or
        // the level-0 crypt search would be solving a different problem than the one we measured.
        let save = crate::game::save::load(Path::new("tests/fixtures/combatSaveData-crypt-l0.lua"))
            .expect("fixture loads");
        let statuses = Lexica::statuses_from_save(&save);
        let lx = Lexica::load(&game_dir()).unwrap();
        assert!(lx.bonus_sets(&statuses).iter().all(|(_, v)| *v > 1.0), "statuses: {statuses:?}");
        assert!(lx.unmodelled(&statuses).is_empty(), "unmodelled: {:?}", lx.unmodelled(&statuses));
    }

    #[test]
    fn resist_cornerless_is_no_longer_unmodelled() {
        if !present() {
            eprintln!("SKIP: game source not present");
            return;
        }
        // It used to be reported here, because we could not tell which tiles a word would take.
        // `crate::typist` now simulates the game's own selection, so the corner fraction is computed
        // rather than admitted to -- see `crate::search::Modifiers::modifier`.
        let lx = Lexica::load(&game_dir()).unwrap();
        let statuses = HashMap::from([("resistCornerless".to_string(), -1.0)]);
        assert!(lx.unmodelled(&statuses).is_empty());
    }
}

#[cfg(test)]
mod live_lexica_tests {
    use super::*;
    use std::path::Path;

    /// The enemy in a live fight carried `lexiconBonusIce = 1.5` and `lexiconBonusFire = 1.2`, so
    /// both lexica have to be loaded and both status keys derived correctly. Implementing the
    /// arithmetic is worthless if the dictionaries are never found.
    #[test]
    fn ice_and_fire_are_both_loaded_with_the_right_status_keys() {
        let game = Path::new("../sternly-worded-adventures");
        if !game.join("utils/dictionaries/ice.lua").exists() {
            eprintln!("skipped: no unpacked game at {}", game.display());
            return;
        }
        let lx = Lexica::load(game).expect("lexica load");
        let keys = lx.status_keys();
        assert!(keys.contains(&"lexiconBonusIce"), "ice lexicon missing, got {keys:?}");
        assert!(keys.contains(&"lexiconBonusFire"), "fire lexicon missing, got {keys:?}");
        assert!(keys.contains(&"lexiconBonusSlime"), "slime lexicon missing, got {keys:?}");

        // And the multipliers reach a word. Both sets are non-empty, so a bonus can actually apply.
        let statuses =
            HashMap::from([("lexiconBonusIce".into(), 1.5), ("lexiconBonusFire".into(), 1.2)]);
        let sets = lx.bonus_sets(&statuses);
        assert_eq!(sets.len(), 2, "both bonuses recognised");
        assert!(sets.iter().all(|(w, _)| !w.is_empty()), "both lexicons carry words");
        assert!(sets.iter().all(|(_, v)| *v > 1.0), "bonuses, not resistances");
    }
}
