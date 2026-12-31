//! Resolve the main word list separately from themed damage dictionaries.
use crate::{game::save, search::Dictionary, Error};
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq)]
pub(super) struct Source {
    pub path: PathBuf,
    pub mod_name: Option<String>,
}

impl Source {
    pub fn base(game: &Path) -> Self {
        Self { path: Dictionary::base_path(game), mod_name: None }
    }

    pub fn resolve(game: &Path, save_dir: &Path) -> Result<Self, Error> {
        // The main descriptor was introduced in v56.8. Older games ignore these mounts.
        if !game.join("utils/dictionaries/main.lua").is_file() {
            return Ok(Self::base(game));
        }
        let config = save_dir.join("userConfig");
        if !config.try_exists()? {
            return Ok(Self::base(game));
        }
        let cfg = save::load(&config)?;
        let Some(active) = cfg.table_at("activeMods") else { return Ok(Self::base(game)) };

        // enumerate.hashRequire replaces earlier entries. The save parser's BTreeMap
        // gives us directory-name order, so look for the last active override first.
        for (source, enabled) in active.map.iter().rev() {
            let Some(name) = source.strip_prefix("mods/") else { continue };
            if enabled.as_bool() != Some(true) || !valid_component(name) {
                continue;
            }
            let descriptor = save_dir.join(source).join("mount/utils/dictionaries/main.lua");
            if !descriptor.is_file() {
                continue;
            }
            let src = std::fs::read_to_string(&descriptor)?;
            let module = lexicon_module(&src).ok_or_else(|| {
                Error::Config(format!("cannot identify the lexicon in {}", descriptor.display()))
            })?;
            let root = if module.starts_with("mods.") { save_dir } else { game };
            let path = root.join(module.replace('.', "/")).with_extension("lua");
            if !path.is_file() {
                return Err(Error::Config(format!("missing dictionary {}", path.display())));
            }
            return Ok(Self { path, mod_name: Some(name.to_owned()) });
        }
        Ok(Self::base(game))
    }
}

fn valid_component(s: &str) -> bool {
    !matches!(s, "" | "." | "..") && !s.contains(['/', '\\', ':'])
}

// Read the literal require without executing code from a mod. Both the shipped descriptor
// and language_ui_it bind the module to a local before returning the dictionary table.
fn lexicon_module(src: &str) -> Option<&str> {
    let code = src.lines().map(|line| line.split_once("--").map_or(line, |(code, _)| code));
    code.flat_map(|line| line.split(['{', ','])).find_map(|field| {
        let (lhs, rhs) = field.split_once('=')?;
        if !matches!(lhs.trim(), "local lexicon" | "lexicon") {
            return None;
        }
        let arg = rhs.trim_start().strip_prefix("require")?.trim_start();
        let arg = arg.strip_prefix('(').unwrap_or(arg).trim_start();
        let quote = arg.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
        let (module, _) = arg[1..].split_once(quote)?;
        module.split('.').all(valid_component).then_some(module)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_active_main_overrides_replace_the_modern_dictionary() {
        let root = std::env::temp_dir().join(format!(
            "diggle-dict-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let game = root.join("game");
        let save = root.join("save");
        let italian = save.join("mods/language_ui_it");
        fs::create_dir_all(game.join("utils/dictionaries")).unwrap();
        fs::create_dir_all(game.join("utils/lexica")).unwrap();
        fs::create_dir_all(italian.join("mount/utils/dictionaries")).unwrap();
        fs::create_dir_all(save.join("mods/ui")).unwrap();
        let legacy = game.join("utils/dictionary.lua");
        fs::write(&legacy, "old=1").unwrap();
        fs::write(
            italian.join("mount/utils/dictionaries/main.lua"),
            "local lexicon = require'mods.language_ui_it.dictionary'\nreturn {lexicon=lexicon}",
        )
        .unwrap();
        fs::write(italian.join("dictionary.lua"), "return {\n[\"abachi\"]=\"\",\n}").unwrap();
        let config = save.join("userConfig");
        fs::write(
            &config,
            r#"return {activeMods={["mods/language_ui_it"]=true, ["mods/ui"]=true}}"#,
        )
        .unwrap();
        assert_eq!(Source::resolve(&game, &save).unwrap().path, legacy);

        fs::write(
            game.join("utils/dictionaries/main.lua"),
            "local lexicon = require'utils.lexica.en'",
        )
        .unwrap();
        let english = game.join("utils/lexica/en.lua");
        fs::write(&english, "new=1").unwrap();
        let source = Source::resolve(&game, &save).unwrap();
        assert_eq!(source.mod_name.as_deref(), Some("language_ui_it"));
        assert_eq!(Dictionary::load_file(&source.path).unwrap().words(), ["ABACHI"]);
        fs::write(
            &config,
            r#"return {activeMods={["mods/language_ui_it"]=false, ["mods/ui"]=true}}"#,
        )
        .unwrap();
        assert_eq!(Source::resolve(&game, &save).unwrap().path, english);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn modules_are_literal_and_cannot_escape_their_root() {
        assert_eq!(
            lexicon_module("return { key='main', lexicon = require(\"utils.lexica.it\") }"),
            Some("utils.lexica.it")
        );
        assert_eq!(lexicon_module("local lexicon = require'../outside'"), None);
        assert_eq!(lexicon_module("local lexicon = require'C:\\outside'"), None);
    }
}
