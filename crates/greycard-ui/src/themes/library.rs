//! The themes folder as greycard keeps it: read once, and changed
//! after that only by an import, a save or a delete from here, each
//! of which changes the list in memory with the file.

use std::path::{Path, PathBuf};

use super::{Palette, Refusal, Theme, is_id, parse, slug};

/// The most of a theme file that is read.
const MAX_FILE_BYTES: u64 = 64 * 1024;
/// The most themes the folder holds, far past what a person keeps.
pub(super) const MAX_THEMES: usize = 256;
/// The most files of the folder that are looked at as it is read, so
/// a folder of files that are no themes is a bound on the start too.
const MAX_FILES_LOOKED_AT: usize = 4 * MAX_THEMES;

/// A theme in the folder.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    /// The file's name without `.toml`, in lower case.
    pub(crate) id: String,
    /// The file, in the case it has on the disk.
    pub(crate) file: PathBuf,
    pub(crate) theme: Theme,
    pub(crate) palette: Palette,
}

/// The themes of one folder, by name.
#[derive(Debug, Default)]
pub(crate) struct Library {
    /// None where there is no settings folder to keep themes in.
    dir: Option<PathBuf>,
    entries: Vec<Entry>,
    skipped: usize,
}

/// A theme file's bytes: a regular file of no more than [`MAX_FILE_BYTES`].
/// The size is asked before anything is read, and no more than that
/// is read whatever the file grows to meanwhile.
fn read(file: &Path) -> Result<Vec<u8>, Refusal> {
    use std::io::Read;
    let refused = |e: std::io::Error| Refusal::File(format!("{e}"));
    let meta = std::fs::metadata(file).map_err(refused)?;
    if !meta.is_file() {
        return Err(Refusal::File("not a regular file".into()));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(Refusal::File(format!(
            "{} bytes, over {MAX_FILE_BYTES}",
            meta.len()
        )));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(file)
        .map_err(refused)?
        .take(MAX_FILE_BYTES)
        .read_to_end(&mut bytes)
        .map_err(refused)?;
    Ok(bytes)
}

/// `bytes` as a theme, with what the file asked for and did not get.
fn parse_file_bytes(bytes: &[u8]) -> Result<super::Parsed, Refusal> {
    let text = std::str::from_utf8(bytes).map_err(|e| Refusal::Syntax(format!("{e}")))?;
    parse(text)
}

fn log_notes(id: &str, notes: &[String]) {
    for note in notes {
        tracing::warn!("theme {id}: {note}");
    }
}

impl Library {
    /// The themes in `dir`, read now. A folder that is not there yet
    /// holds none. A file that is no theme is logged, counted in
    /// [`Self::skipped`] and left where it is.
    pub(crate) fn load(dir: Option<PathBuf>) -> Self {
        let mut library = Self {
            dir,
            ..Self::default()
        };
        let Some(dir) = library.dir.clone() else {
            return library;
        };
        let listing = match std::fs::read_dir(&dir) {
            Ok(listing) => listing,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return library,
            Err(e) => {
                tracing::warn!("themes: {}: {e}", dir.display());
                return library;
            }
        };
        // In the order of their names, so which of two files that
        // differ only in case is kept does not depend on the disk.
        let mut files: Vec<PathBuf> = listing
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|file| {
                file.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("toml"))
            })
            .collect();
        files.sort();
        if files.len() > MAX_FILES_LOOKED_AT {
            let past = files.len() - MAX_FILES_LOOKED_AT;
            tracing::warn!("themes: {past} files past the first {MAX_FILES_LOOKED_AT} not read");
            library.skipped += past;
            files.truncate(MAX_FILES_LOOKED_AT);
        }
        for (at, file) in files.iter().enumerate() {
            let path = file.display();
            if library.entries.len() == MAX_THEMES {
                let past = files.len() - at;
                tracing::warn!("themes: {past} files past {MAX_THEMES} themes not read");
                library.skipped += past;
                break;
            }
            let id = file
                .file_stem()
                .and_then(|stem| stem.to_str())
                .filter(|stem| is_id(stem))
                .map(str::to_ascii_lowercase);
            let Some(id) = id else {
                tracing::warn!("themes: {path}: its name cannot be a theme's id");
                library.skipped += 1;
                continue;
            };
            if library.get(&id).is_some() {
                tracing::warn!("themes: {path}: another file has this name in another case");
                library.skipped += 1;
                continue;
            }
            match read(file).and_then(|bytes| parse_file_bytes(&bytes)) {
                Ok(parsed) => {
                    log_notes(&id, &parsed.notes);
                    library.entries.push(Entry {
                        id,
                        file: file.clone(),
                        theme: parsed.theme,
                        palette: parsed.palette,
                    });
                }
                Err(why) => {
                    tracing::warn!("themes: {path}: {why}");
                    library.skipped += 1;
                }
            }
        }
        library.sort();
        library
    }

    /// By name without regard to case, then by id, so the order holds
    /// for two themes of one name.
    fn sort(&mut self) {
        self.entries
            .sort_by_cached_key(|e| (e.theme.name.to_lowercase(), e.id.clone()));
    }

    /// The themes, in the order they are listed.
    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// How many files in the folder were no theme when it was read.
    pub(crate) fn skipped(&self) -> usize {
        self.skipped
    }

    /// The theme `id`, its case not counted.
    pub(crate) fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id.eq_ignore_ascii_case(id))
    }

    /// An id no theme here has and no file in the folder is named
    /// for, made from `text` (a theme's name or a file's): its
    /// [`slug`], or that with the first number from 2 that is free
    /// after it. A file the folder holds that is not listed (one that
    /// was no theme as the folder was read, or was put there since)
    /// keeps its name, so it is never written over. None where the
    /// folder is full.
    fn free_id(&self, text: &str) -> Option<String> {
        let wanted = match slug(text) {
            empty if empty.is_empty() => "theme".into(),
            wanted => wanted,
        };
        let on_disk = |id: &str| {
            self.dir.as_ref().is_some_and(|dir| {
                // A file that cannot be asked about counts as there.
                dir.join(format!("{id}.toml")).try_exists().unwrap_or(true)
            })
        };
        let free = |id: &str| is_id(id) && self.get(id).is_none() && !on_disk(id);
        if free(&wanted) {
            return Some(wanted);
        }
        (2..MAX_THEMES + 2)
            .map(|n| format!("{wanted}-{n}"))
            .find(|id| free(id))
    }

    /// Writes `bytes` as the file of `id`, whole, and lists `theme`
    /// under it in place of whatever `id` was.
    fn write_and_list(&mut self, id: String, bytes: &[u8], theme: Theme) -> Result<Entry, Refusal> {
        let refused = |e: std::io::Error| Refusal::File(format!("{e}"));
        let dir = self
            .dir
            .clone()
            .ok_or_else(|| Refusal::File("no themes folder".into()))?;
        let at = self.entries.iter().position(|e| e.id == id);
        if at.is_none() && self.entries.len() >= MAX_THEMES {
            return Err(Refusal::Full);
        }
        // An existing theme keeps its file, in the case it has.
        let file = match at {
            Some(at) => self.entries[at].file.clone(),
            None => dir.join(format!("{id}.toml")),
        };
        std::fs::create_dir_all(&dir).map_err(refused)?;
        greycard_edit::replace_synced(&file, bytes).map_err(refused)?;
        let (palette, _) = theme.palette();
        let entry = Entry {
            id,
            file,
            theme,
            palette,
        };
        match at {
            Some(at) => self.entries[at] = entry.clone(),
            None => self.entries.push(entry.clone()),
        }
        self.sort();
        Ok(entry)
    }

    /// Copies the theme file `from` into the folder, if it is a theme,
    /// and lists it. Returns the theme as listed. The copy is the
    /// file's own bytes, so its comments and anything a newer build
    /// wrote in it are kept. Its id is from the file's name, with a
    /// number after it where that is taken: nothing here is ever
    /// replaced by an import.
    pub(crate) fn import(&mut self, from: &Path) -> Result<Entry, Refusal> {
        let bytes = read(from)?;
        let parsed = parse_file_bytes(&bytes)?;
        let stem = from
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        // A file whose name has nothing an id can hold is named for
        // its theme.
        let named = if slug(stem).is_empty() {
            &parsed.theme.name
        } else {
            stem
        };
        let id = self.free_id(named).ok_or(Refusal::Full)?;
        log_notes(&id, &parsed.notes);
        self.write_and_list(id, &bytes, parsed.theme)
    }

    /// Whether `name` is a built-in theme's or that of a theme here
    /// other than `except`, in any case and with the space at its
    /// ends dropped. The name `except` already has is not taken, even
    /// where another theme shares it, as a file imported twice does:
    /// a theme can always be saved under the name it has.
    pub(crate) fn name_taken(&self, name: &str, except: Option<&str>) -> bool {
        let name = super::sanitized(name).to_lowercase();
        let own = except.and_then(|id| self.get(id));
        if own.is_some_and(|entry| entry.theme.name.to_lowercase() == name) {
            return false;
        }
        crate::settings::THEMES
            .iter()
            .any(|built_in| built_in.to_lowercase() == name)
            || self.entries.iter().any(|e| {
                e.theme.name.to_lowercase() == name
                    && !except.is_some_and(|id| e.id.eq_ignore_ascii_case(id))
            })
    }

    /// Writes `theme` as the file of `id`, or as a new theme with an
    /// id from its name where `id` is none or is not listed. The file
    /// is written whole from the theme, so a comment in it is lost.
    /// Returns the theme as listed.
    pub(crate) fn save(&mut self, id: Option<&str>, theme: Theme) -> Result<Entry, Refusal> {
        let theme = Theme {
            name: super::sanitized(&theme.name),
            author: theme
                .author
                .as_deref()
                .map(super::sanitized)
                .filter(|a| !a.is_empty()),
            ..theme
        };
        if theme.name.is_empty() {
            return Err(Refusal::Invalid("name"));
        }
        let id = match id.and_then(|id| self.get(id)) {
            Some(entry) => entry.id.clone(),
            None => self.free_id(&theme.name).ok_or(Refusal::Full)?,
        };
        let text = theme.to_toml();
        self.write_and_list(id, text.as_bytes(), theme)
    }

    /// Removes the theme `id` and its file. A file already gone is
    /// no failure, and an id that is not listed is nothing to do.
    pub(crate) fn delete(&mut self, id: &str) -> Result<(), Refusal> {
        let Some(at) = self
            .entries
            .iter()
            .position(|e| e.id.eq_ignore_ascii_case(id))
        else {
            return Ok(());
        };
        match std::fs::remove_file(&self.entries[at].file) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(Refusal::File(format!("{e}"))),
        }
        self.entries.remove(at);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
