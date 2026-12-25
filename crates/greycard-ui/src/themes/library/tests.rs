use super::*;
use crate::themes::color::hex;
use greycard_core::testing::Scratch;

fn text(name: &str, background: &str) -> String {
    format!(
        "version = 1\nname = \"{name}\"\nappearance = \"dark\"\nbackground = \"{background}\"\naccent = \"#6ea8ff\"\n"
    )
}

fn ids(library: &Library) -> Vec<&str> {
    library.entries().iter().map(|e| e.id.as_str()).collect()
}

/// The files in `dir`, by name.
fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The folder is read by listing it: themes by name, an id in lower
/// case whatever the file's, and every file that is no theme counted
/// and left alone. A folder that is not there holds none.
#[test]
fn the_folder_is_read_once() {
    let dir = Scratch::new("themes-load");
    assert!(Library::load(Some(dir.join("none"))).entries().is_empty());
    assert!(Library::load(None).entries().is_empty());
    std::fs::write(dir.join("Zone-0.TOML"), text("Zone 0", "#000000")).unwrap();
    std::fs::write(dir.join("amber.toml"), text("amber", "#201810")).unwrap();
    // No themes: no appearance, a built-in theme's name, a name no id
    // can be, too large, a folder, and not UTF-8.
    std::fs::write(dir.join("broken.toml"), "version = 1\nname = \"B\"\n").unwrap();
    std::fs::write(dir.join("Light.toml"), text("Mine", "#000000")).unwrap();
    std::fs::write(dir.join("my theme.toml"), text("Spaced", "#000000")).unwrap();
    std::fs::write(dir.join("big.toml"), vec![b'#'; 70_000]).unwrap();
    std::fs::create_dir(dir.join("folder.toml")).unwrap();
    std::fs::write(dir.join("bytes.toml"), [0xff, 0xfe]).unwrap();
    // Not looked at.
    std::fs::write(dir.join("notes.txt"), "x").unwrap();
    let library = Library::load(Some(dir.to_path_buf()));
    assert_eq!(ids(&library), ["amber", "zone-0"]);
    assert_eq!(library.skipped(), 6);
    assert_eq!(library.get("ZONE-0").unwrap().file, dir.join("Zone-0.TOML"));
    assert!(library.get("zone").is_none());
    assert!(library.get("../amber").is_none());
    // Changed on the disk afterwards: the list is as it was read.
    std::fs::write(dir.join("amber.toml"), text("amber", "#ffffff")).unwrap();
    std::fs::write(dir.join("late.toml"), text("Late", "#000000")).unwrap();
    assert_eq!(
        hex(library.get("amber").unwrap().palette.surface),
        "#201810"
    );
    assert_eq!(ids(&library), ["amber", "zone-0"]);
}

/// Two files that differ only in case are one id: the first by name
/// is the theme, wherever the disk tells them apart.
#[test]
fn of_two_files_in_two_cases_the_first_is_kept() {
    let dir = Scratch::new("themes-case");
    std::fs::write(dir.join("Zone.toml"), text("Upper", "#000000")).unwrap();
    std::fs::write(dir.join("zone.toml"), text("Lower", "#000000")).unwrap();
    let library = Library::load(Some(dir.to_path_buf()));
    assert_eq!(ids(&library), ["zone"]);
    // A disk that does not tell them apart holds only the second.
    if files(&dir).len() == 2 {
        assert_eq!(library.get("zone").unwrap().theme.name, "Upper");
        assert_eq!(library.skipped(), 1);
    }
}

/// An import copies the file's own bytes under an id from its name,
/// makes the folder, and lists the theme. A file that is no theme is
/// refused with the reason and nothing is written.
#[test]
fn an_import_copies_a_theme_and_refuses_anything_else() {
    let dir = Scratch::new("themes-import");
    let themes = dir.join("themes");
    let mut library = Library::load(Some(themes.clone()));
    let with_comment = format!("# by hand\n{}future = true\n", text("Ember", "#201008"));
    let from = dir.join("Ember (1).toml");
    std::fs::write(&from, &with_comment).unwrap();
    let entry = library.import(&from).unwrap();
    assert_eq!(entry.id, "ember-1");
    assert_eq!(entry.theme.name, "Ember");
    assert_eq!(
        std::fs::read_to_string(themes.join("ember-1.toml")).unwrap(),
        with_comment
    );
    // The same file again is a second theme, not a replacement.
    assert_eq!(library.import(&from).unwrap().id, "ember-1-2");
    // A built-in theme's name, and a name with nothing to keep.
    let light = dir.join("light.toml");
    std::fs::write(&light, text("Pale", "#101010")).unwrap();
    assert_eq!(library.import(&light).unwrap().id, "light-2");
    let nameless = dir.join("主题.toml");
    std::fs::write(&nameless, text("Zone 0", "#000000")).unwrap();
    assert_eq!(library.import(&nameless).unwrap().id, "zone-0");
    assert_eq!(ids(&library), ["ember-1", "ember-1-2", "light-2", "zone-0"]);

    let before = files(&themes);
    let refused = |library: &mut Library, name: &str, bytes: &[u8]| {
        let from = dir.join(name);
        std::fs::write(&from, bytes).unwrap();
        library.import(&from).unwrap_err()
    };
    assert_eq!(
        refused(
            &mut library,
            "a.toml",
            b"version = 1\nname = \"A\"\nbackground = \"#000000\"\naccent = \"#6ea8ff\"\n"
        ),
        Refusal::Missing("appearance")
    );
    assert_eq!(
        refused(
            &mut library,
            "b.toml",
            text("B", "#000000")
                .replace("version = 1", "version = 2")
                .as_bytes()
        ),
        Refusal::Version(Some(2))
    );
    assert!(matches!(
        refused(&mut library, "c.toml", b"not toml ["),
        Refusal::Syntax(_)
    ));
    assert!(matches!(
        refused(&mut library, "d.toml", &vec![b'#'; 70_000]),
        Refusal::File(_)
    ));
    assert!(matches!(
        library.import(&dir.join("absent.toml")),
        Err(Refusal::File(_))
    ));
    assert!(matches!(library.import(&dir), Err(Refusal::File(_))));
    assert_eq!(files(&themes), before);
    assert_eq!(ids(&library).len(), 4);
    // What was imported is what a new start reads.
    assert_eq!(ids(&Library::load(Some(themes))), ids(&library));
}

/// A save writes the theme whole: a new one under an id from its
/// name, an old one over its own file, whatever its name is now. A
/// delete takes the file and the entry.
#[test]
fn a_save_writes_the_file_and_a_delete_removes_it() {
    let dir = Scratch::new("themes-save");
    std::fs::write(dir.join("Zone-0.toml"), text("Zone 0", "#000000")).unwrap();
    let mut library = Library::load(Some(dir.to_path_buf()));
    let mut theme = library.get("zone-0").unwrap().theme.clone();
    // Changed and renamed: the same id, the same file.
    theme.name = "  Zone\u{202e} Zero\n ".into();
    theme.seeds.background = [0x10, 0x20, 0x30, 255];
    theme.colors.insert("text".into(), [0xe0, 0xe0, 0xe0, 255]);
    let saved = library.save(Some("ZONE-0"), theme.clone()).unwrap();
    assert_eq!(saved.id, "zone-0");
    assert_eq!(saved.theme.name, "Zone Zero");
    assert_eq!(hex(saved.palette.surface), "#102030");
    assert_eq!(files(&dir), ["Zone-0.toml"]);
    // New, twice: two ids.
    assert_eq!(library.save(None, theme.clone()).unwrap().id, "zone-zero");
    assert_eq!(library.save(None, theme.clone()).unwrap().id, "zone-zero-2");
    // An id that is not listed is a new theme too.
    assert_eq!(
        library.save(Some("gone"), theme.clone()).unwrap().id,
        "zone-zero-3"
    );
    // No name left to show: refused, nothing written.
    let nameless = Theme {
        name: "\n ".into(),
        ..theme.clone()
    };
    assert_eq!(library.save(None, nameless), Err(Refusal::Invalid("name")));
    assert_eq!(files(&dir).len(), 4);
    // A new start reads what was saved.
    let again = Library::load(Some(dir.to_path_buf()));
    assert_eq!(again.entries(), library.entries());
    assert_eq!(again.skipped(), 0);

    library.delete("Zone-Zero").unwrap();
    assert!(library.get("zone-zero").is_none());
    assert!(!dir.join("zone-zero.toml").exists());
    // Its file already gone, and an id that is not listed.
    std::fs::remove_file(dir.join("zone-zero-2.toml")).unwrap();
    library.delete("zone-zero-2").unwrap();
    library.delete("never").unwrap();
    assert_eq!(ids(&library), ["zone-0", "zone-zero-3"]);
    // No folder to write to.
    assert!(matches!(
        Library::load(None).save(None, theme),
        Err(Refusal::File(_))
    ));
}

/// The folder holds no more than `MAX_THEMES`: one more is refused, by an
/// import and by a save, and one of them can still be saved over.
#[test]
fn a_full_folder_takes_no_more() {
    let dir = Scratch::new("themes-full");
    for n in 0..MAX_THEMES + 1 {
        std::fs::write(dir.join(format!("t{n:03}.toml")), text("T", "#000000")).unwrap();
    }
    let mut library = Library::load(Some(dir.to_path_buf()));
    assert_eq!(library.entries().len(), MAX_THEMES);
    assert_eq!(library.skipped(), 1);
    let theme = library.get("t000").unwrap().theme.clone();
    assert_eq!(library.save(None, theme.clone()), Err(Refusal::Full));
    assert_eq!(library.import(&dir.join("t000.toml")), Err(Refusal::Full));
    assert!(library.save(Some("t000"), theme).is_ok());
}

/// A name is taken by a built-in theme or by another theme in the
/// folder, in any case, and not by the theme being renamed itself.
#[test]
fn a_name_is_taken_in_any_case() {
    let dir = Scratch::new("themes-names");
    let mut library = Library::load(Some(dir.join("themes")));
    let dusk = crate::themes::parse(&text("Dusk", "#1a2230"))
        .unwrap()
        .theme;
    let id = library.save(None, dusk).unwrap().id;
    assert!(library.name_taken(" dusk ", None));
    assert!(!library.name_taken("DUSK", Some(&id)));
    assert!(library.name_taken("charcoal", Some(&id)));
    assert!(!library.name_taken("Dawn", None));

    // A file imported twice is two themes of one name. Each keeps it,
    // and neither can take a third theme's.
    let from = Scratch::new("themes-names-from");
    std::fs::write(from.join("dawn.toml"), text("Dawn", "#302010")).unwrap();
    let first = library.import(&from.join("dawn.toml")).unwrap().id;
    let second = library.import(&from.join("dawn.toml")).unwrap().id;
    assert_ne!(first, second);
    assert!(!library.name_taken("Dawn", Some(&first)));
    assert!(!library.name_taken("dawn", Some(&second)));
    assert!(library.name_taken("Dusk", Some(&second)));
    assert!(library.name_taken("Dawn", Some(&id)));
}

/// A file the folder holds that is no theme is not listed, and a
/// theme saved or imported under its name gets another id: the file
/// is someone's, and is not written over.
#[test]
fn a_file_that_is_not_listed_is_not_written_over() {
    let dir = Scratch::new("themes-unlisted");
    std::fs::write(dir.join("ember.toml"), "name = \"Ember\"\ntypo").unwrap();
    let mut library = Library::load(Some(dir.to_path_buf()));
    assert!(library.entries().is_empty());
    let theme = parse(&text("Ember", "#201810")).unwrap().theme;
    assert_eq!(library.save(None, theme.clone()).unwrap().id, "ember-2");
    // Put there after the folder was read.
    std::fs::write(dir.join("ember-3.toml"), "mine").unwrap();
    let other = Scratch::new("themes-unlisted-from");
    std::fs::write(other.join("ember.toml"), text("Ember again", "#000000")).unwrap();
    assert_eq!(
        library.import(&other.join("ember.toml")).unwrap().id,
        "ember-4"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("ember.toml")).unwrap(),
        "name = \"Ember\"\ntypo"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("ember-3.toml")).unwrap(),
        "mine"
    );
}
