//! The METADATA section's Title and Keywords fields: what the
//! selection's frames say, shown, and what is typed written over every
//! frame chosen, by the culling keys' own path (`meta_on_selection`):
//! the sidecar, the XMP beside it when those are written, the index's
//! row, the filter's chips, and in culling its undo and its word over
//! the picture.
//!
//! Over a set of frames the fields show what the set says together
//! (`meta::shared`): every keyword any of them has, those on only some
//! of them dimmed, and the title they share or none, with "Mixed" in
//! the field when two differ. A word added goes on all of them, a word
//! taken off comes off all of them, and a title typed is every frame's,
//! as Lightroom has it.
//!
//! The Title field's text is the frames' the field was showing when it
//! was typed ([`Words::shown_for`]), not whatever is chosen when it is
//! sent: the selection can move under a field with the focus (a click
//! in the strip, a right-click, a folder picked), and Slint tells the
//! field it lost the focus only after the move. So the window keeps
//! which frames the field shows, and when the selection leaves them
//! with the field typed in, the text is sent to them, once the state
//! is free, and the field shows the new frames' title.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use greycard_edit::meta::{self, Change, Text};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::panel::browser::{chosen_frames, chosen_keys, meta_on_keys, meta_on_selection};
use crate::versions::Key;
use crate::worker::Worker;
use crate::{App, KeywordChip, Shared, State};

/// How many completions the Keywords field offers at once.
pub(crate) const OFFERED: usize = 8;

/// The METADATA section's part of the window's state.
#[derive(Debug, Default)]
pub(crate) struct Words {
    /// The frames the fields show, by key: the ones a title typed is
    /// for, whatever has been chosen since.
    pub(crate) shown_for: Vec<Key>,
    /// Whether the Title field showed Mixed over them: an empty title
    /// sent then is a field typed in and erased, not a title to put on
    /// every frame.
    shown_mixed: bool,
    /// The keywords every one of them has, folded ([`meta::fold`]),
    /// which the completions leave out.
    on_all: HashSet<String>,
    /// Titles and rows typed for frames the selection has since left,
    /// each with the frames it is for, to be sent once the state is
    /// free.
    pending: Vec<(Vec<Key>, Change)>,
    /// The rows after the title typed in since they were put out, by
    /// key, with their text: what a move of the selection sends to the
    /// frames they show, as the title's is. A row's own commit (Enter,
    /// the focus gone) sends it only while it is here, since the commit
    /// of a row left by a click on another frame comes after the
    /// selection has moved.
    typed: Vec<(String, String)>,
    /// The rows that showed Mixed: an empty one sent is a field typed
    /// in and erased, not a value for every frame.
    mixed_rows: HashSet<String>,
    /// The words the Keywords field completes from, the most held
    /// first; read when the field is first wanted, and again after a
    /// pass of the index's, which can bring words the window never
    /// wrote.
    vocabulary: Option<Vec<Word>>,
}

/// A word to complete with.
#[derive(Debug, Clone)]
struct Word {
    folded: String,
    spelling: String,
    count: usize,
}

/// The chosen files' position as METADATA's GPS row says it: their
/// one position, Mixed when they differ (some with none among them),
/// and nothing when none has one or the index could not be asked.
fn gps_shared(st: &State, files: &[usize]) -> (String, bool) {
    use crate::panel::map::{Reach, file_position};
    // The sidecar in hand first (§759): a position set or removed
    // there is the frame's, whatever the index has caught up with.
    let known: Vec<Option<greycard_map::Gps>> = files
        .iter()
        .map(|&file| file_position(st, file, Reach::Known))
        .collect();
    // The index asked now for the camera's position of the files memory
    // has none for. Its positions in memory are as last read, and the
    // index may have read a file since.
    let id_of = |file: usize| {
        let camera_s = st
            .sidecars
            .get(file)
            .is_none_or(|s| s.meta.position.is_none());
        st.views
            .index_ids
            .get(file)
            .copied()
            .flatten()
            .filter(|_| camera_s)
    };
    let unknown: Vec<i64> = files
        .iter()
        .zip(&known)
        .filter(|(_, at)| at.is_none())
        .filter_map(|(&file, _)| id_of(file))
        .collect();
    let found = st
        .views
        .index_reader
        .as_ref()
        .filter(|_| !unknown.is_empty())
        .and_then(|r| r.gps_of(&unknown).ok())
        .unwrap_or_default();
    let mut said: Option<String> = None;
    for (&file, at) in files.iter().zip(known) {
        let at = at.or_else(|| found.get(&id_of(file)?).copied());
        let words = at.map(gps_words).unwrap_or_default();
        match &said {
            None => said = Some(words),
            Some(s) if *s != words => return (String::new(), true),
            Some(_) => {}
        }
    }
    (said.unwrap_or_default(), false)
}

/// The GPS row's text as the position it puts on the frames: none
/// when it is emptied, else the point typed in any of the forms
/// `geo::parse` reads, with the altitude after a `·` as the row shows
/// it (`47.6553° N, 122.3035° W · 56 m`). None for text that is no
/// position, which leaves the frames as they were.
fn typed_position(text: &str) -> Option<meta::Change> {
    if text.is_empty() {
        return Some(meta::Change::Position(None));
    }
    let (point, alt) = match text.split_once('·') {
        Some((point, alt)) => {
            let alt = alt.trim().trim_end_matches('m').trim();
            (point, Some(alt.parse::<f64>().ok()?))
        }
        None => (text, None),
    };
    let at = greycard_core::geo::parse(point)?;
    greycard_core::geo::Gps::new(at.lat, at.lon, alt)
        .map(|g| meta::Change::Position(Some(g.into())))
}

/// A position in the words METADATA shows it in: degrees to four
/// places (about 10 m) with the hemisphere, and the altitude when
/// there is one, `47.6553° N, 122.3035° W · 56 m`.
pub(crate) fn gps_words(g: greycard_core::geo::Gps) -> String {
    let hemi = |v: f64, pos: &str, neg: &str| {
        // Rounded first, so -0.00001 is 0.0000° N and not S.
        let r = (v * 1e4).round() / 1e4;
        let side = if r < 0.0 { neg } else { pos };
        format!("{:.4}° {side}", r.abs())
    };
    let mut words = format!("{}, {}", hemi(g.lat, "N", "S"), hemi(g.lon, "E", "W"));
    if let Some(alt) = g.alt {
        words.push_str(&format!(" · {} m", alt.round() as i64));
    }
    words
}

/// Put the selection's title and keywords on the window, for the
/// METADATA section. The keywords are every frame's, read or standing
/// in, since a row carries them; the title is only the frames' whose
/// sidecars are read, since a row does not, and a title not yet read
/// would otherwise show as none. Each property is set only when it
/// moved, so a chip row that did not change is not built again.
///
/// When the selection is no longer the frames the fields show, a
/// title typed for those and not yet sent goes to them (on the next
/// turn of the event loop, since the state is borrowed here), and the
/// fields start again on the new frames: the title theirs, the
/// keyword half typed dropped.
pub(crate) fn show_frame_words(st: &State, app: &App) {
    // The map's pins show the selection too, and METADATA's small map.
    crate::panel::map::show_pins(st, app);
    crate::panel::map::show_mini(st, app);
    let cells = chosen_frames(st);
    let keys: Vec<Key> = cells.iter().filter_map(|&c| st.key_of(c)).collect();
    let files = st.files_of(&cells);
    let by_hand = crate::panel::map::any_by_hand(st, &files);
    if app.get_position_by_hand() != by_hand {
        app.set_position_by_hand(by_hand);
    }
    crate::panel::position::show(st, app);
    let metas = |read_only: bool| {
        files
            .iter()
            .filter(move |&&f| !read_only || st.from_row.get(f).is_none_or(|r| r.read))
            .filter_map(|&f| st.sidecars.get(f))
            .map(|s| &s.meta)
    };
    let keywords = meta::shared(metas(false)).keywords;
    let (title, mixed) = match meta::shared(metas(true)).text(Text::Title) {
        Some(title) => (title.to_string(), false),
        None => (String::new(), true),
    };
    // The rows after the title (§768), Lightroom's: each the frames'
    // value when they agree, Mixed when they do not.
    let shared_of = |of: &dyn Fn(&meta::Meta) -> String| -> (String, bool) {
        let mut said: Option<String> = None;
        for m in metas(true) {
            let v = of(m);
            match &said {
                None => said = Some(v),
                Some(s) if *s != v => return (String::new(), true),
                Some(_) => {}
            }
        }
        (said.unwrap_or_default(), false)
    };
    let row = |key: &str, label: String, (value, mixed): (String, bool), editable: bool| {
        crate::MetaField {
            key: key.into(),
            label: label.into(),
            value: value.into(),
            mixed,
            editable,
            automatic: false,
            resettable: false,
        }
    };
    // A place field (§1085) shows each photo's shown value. It is dimmed
    // when every photo shows a looked-up name, and offers Reset when any
    // photo has a typed or cleared value over one.
    let place = |key: &str, label: String, field: Text| {
        let (value, mixed) = shared_of(&|m| m.shown(field).to_string());
        crate::MetaField {
            automatic: !mixed && !value.is_empty() && metas(true).all(|m| m.is_automatic(field)),
            resettable: metas(true).any(|m| m.can_reset(field)),
            ..row(key, label, (value, mixed), true)
        }
    };
    let one = files.len() <= 1;
    let file = (
        if one {
            files
                .first()
                .and_then(|&f| st.files.get(f))
                .map(|p| crate::panel::browser::file_name(p))
                .unwrap_or_default()
        } else {
            String::new()
        },
        !one,
    );
    let captured = if one {
        (app.get_shot_time().to_string(), false)
    } else {
        (String::new(), true)
    };
    let fields = vec![
        // METADATA's rows (§768)
        row(
            "caption",
            crate::tr!("Caption"),
            shared_of(&|m| m.caption.clone()),
            true,
        ),
        row(
            "creator",
            crate::tr!("Creator"),
            shared_of(&|m| m.credit.creator.join("; ")),
            true,
        ),
        row(
            "copyright",
            crate::tr!("Copyright"),
            shared_of(&|m| m.credit.copyright.clone()),
            true,
        ),
        row("file", crate::tr!("File Name"), file, false),
        row("captured", crate::tr!("Captured"), captured, false),
        place("sublocation", crate::tr!("Location"), Text::Sublocation),
        place("city", crate::tr!("City"), Text::City),
        place("state", crate::tr!("State / Province"), Text::State),
        place("country", crate::tr!("Country"), Text::Country),
        // METADATA: where the photo was taken, the camera's GPS or a
        // position put on it by hand
        row("gps", crate::tr!("GPS"), gps_shared(st, &files), true),
    ];
    let mixed_rows: HashSet<String> = fields
        .iter()
        .filter(|f| f.mixed)
        .map(|f| f.key.to_string())
        .collect();
    let now = app.get_meta_fields();
    let same = now.row_count() == fields.len()
        && fields
            .iter()
            .enumerate()
            .all(|(i, f)| now.row_data(i).as_ref() == Some(f));
    if !same {
        app.set_meta_fields(slint::ModelRc::new(slint::VecModel::from(fields)));
    }
    let mut words = st.views.words.borrow_mut();
    if !same_frames(&words.shown_for, &keys) {
        let was = std::mem::take(&mut words.shown_for);
        let before = words.pending.len();
        if app.get_title_dirty() {
            let text = app.get_title_text().to_string();
            if !was.is_empty() && !(words.shown_mixed && text.trim().is_empty()) {
                words
                    .pending
                    .push((was.clone(), Change::Text(Text::Title, text)));
            }
        }
        for (key, text) in std::mem::take(&mut words.typed) {
            if was.is_empty() || (words.mixed_rows.contains(&key) && text.trim().is_empty()) {
                continue;
            }
            if let Some(change) = row_change(&key, text) {
                words.pending.push((was.clone(), change));
            }
        }
        if words.pending.len() > before {
            send_pending_later(app);
        }
        words.shown_for = keys;
        app.set_title_dirty(false);
        app.set_title_text(title.as_str().into());
        if !app.get_keyword_text().is_empty() {
            app.set_keyword_text("".into());
        }
        if app.get_keyword_completions().row_count() > 0 {
            app.set_keyword_completions(ModelRc::default());
        }
        app.set_keyword_pick(-1);
    } else if !app.get_title_dirty() && app.get_title_text() != title.as_str() {
        app.set_title_text(title.as_str().into());
    }
    words.shown_mixed = mixed;
    words.mixed_rows = mixed_rows;
    words.on_all = keywords
        .iter()
        .filter(|(_, all)| *all)
        .map(|(w, _)| meta::fold(w))
        .collect();
    drop(words);
    let on = !files.is_empty();
    if app.get_frame_meta_on() != on {
        app.set_frame_meta_on(on);
    }
    if app.get_frame_title() != title.as_str() {
        app.set_frame_title(title.into());
    }
    if app.get_frame_title_mixed() != mixed {
        app.set_frame_title_mixed(mixed);
    }
    let chips: Vec<KeywordChip> = keywords
        .into_iter()
        .map(|(word, all)| KeywordChip {
            shown: meta::shown(&word).into(),
            word: word.into(),
            all,
        })
        .collect();
    let model = app.get_frame_keywords();
    let same = model.row_count() == chips.len()
        && chips
            .iter()
            .enumerate()
            .all(|(i, c)| model.row_data(i).as_ref() == Some(c));
    if !same {
        app.set_frame_keywords(ModelRc::new(VecModel::from(chips)));
    }
}

/// The titles left pending sent, on the next turn of the event loop.
fn send_pending_later(app: &App) {
    let weak = app.as_weak();
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        let (Some(app), Some(state), Some(worker)) = (
            weak.upgrade(),
            crate::STATE.with(|s| s.borrow().clone()),
            crate::WORKER.with(|w| w.borrow().clone()),
        ) else {
            return;
        };
        send_pending(&state, &app, &worker);
    });
}

/// Each title or row left pending, onto the frames it was typed for.
fn send_pending(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>) {
    let pending = std::mem::take(&mut state.borrow().views.words.borrow_mut().pending);
    for (keys, change) in pending {
        meta_on_keys(state, app, worker, keys, change);
    }
}

/// The place field a row's key names.
fn place_of(key: &str) -> Option<Text> {
    Some(match key {
        "sublocation" => Text::Sublocation,
        "city" => Text::City,
        "state" => Text::State,
        "country" => Text::Country,
        _ => return None,
    })
}

/// A row's text as the change it makes: that field alone, as a
/// metadata preset with only it ticked lays it. None for a row that
/// is not typed in (the file's name, when it was taken).
fn row_change(key: &str, text: String) -> Option<Change> {
    let text = text.trim().to_string();
    if key == "gps" {
        return typed_position(&text);
    }
    let mut p = meta::Preset::default();
    match key {
        "caption" => p.caption = Some(text),
        "creator" => {
            p.creator = Some(
                text.split(';')
                    .map(|c| c.trim().to_string())
                    .filter(|c| !c.is_empty())
                    .collect(),
            )
        }
        "copyright" => p.copyright = Some(text),
        "sublocation" => p.sublocation = Some(text),
        "city" => p.city = Some(text),
        "state" => p.state = Some(text),
        "country" => p.country = Some(text),
        _ => return None,
    }
    Some(Change::Preset(Box::new(p)))
}

/// Whatever title is typed and not yet sent, written now: the pending
/// ones, and the field's own text when it was typed in. For the quit,
/// which closes the window before a click away or Enter could send it,
/// and runs once the event loop has ended: so nothing waits for a turn
/// of it. A frame still standing in from its row is read here and
/// now, as a key's frames are (`rows::load_frames`), rather than
/// queued for a read that could only land on a loop that is over.
/// Called before the worker stops and the index closes, so the saves
/// are told to the index as any other.
pub(crate) fn send_title(state: &Rc<Shared>, app: &App) {
    let mut sends = std::mem::take(&mut state.borrow().views.words.borrow_mut().pending);
    if app.get_title_dirty() {
        app.set_title_dirty(false);
        let text = app.get_title_text().to_string();
        if let Some(keys) = shown_keys(&state.borrow(), &text) {
            sends.push((keys, Change::Text(Text::Title, text)));
        }
    }
    let typed = std::mem::take(&mut state.borrow().views.words.borrow_mut().typed);
    for (key, text) in typed {
        if let Some((keys, change)) = row_to_shown(&state.borrow(), &key, text) {
            sends.push((keys, change));
        }
    }
    let mut st = state.borrow_mut();
    for (keys, change) in sends {
        let cells: Vec<usize> = crate::rows::resolve(&st, &keys, crate::rows::Scope::File)
            .into_iter()
            .flatten()
            .collect();
        crate::panel::browser::set_meta(&mut st, app, &cells, change);
    }
}

/// The frames a title `text` from the field is for: the ones it shows,
/// or none when it is an empty field over a Mixed set.
fn shown_keys(st: &State, text: &str) -> Option<Vec<Key>> {
    let words = st.views.words.borrow();
    if words.shown_mixed && text.trim().is_empty() {
        return None;
    }
    // Nothing shown yet (no selection has been put out): the
    // selection is what the field stands over.
    Some(if words.shown_for.is_empty() {
        chosen_keys(st)
    } else {
        words.shown_for.clone()
    })
}

/// Row `key`'s `text` as a change to the frames the fields show, unless
/// it is an empty row over a Mixed set.
fn row_to_shown(st: &State, key: &str, text: String) -> Option<(Vec<Key>, Change)> {
    let words = st.views.words.borrow();
    if words.mixed_rows.contains(key) && text.trim().is_empty() {
        return None;
    }
    let keys = if words.shown_for.is_empty() {
        chosen_keys(st)
    } else {
        words.shown_for.clone()
    };
    drop(words);
    Some((keys, row_change(key, text)?))
}

/// `text` as the title of the frames the field shows, unless it is an
/// empty field over a Mixed set.
fn title_to_shown(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>, text: String) {
    let Some(keys) = shown_keys(&state.borrow(), &text) else {
        return;
    };
    meta_on_keys(state, app, worker, keys, Change::Text(Text::Title, text));
}

/// Whether `a` and `b` name the same frames, in whatever order: a
/// selection put in another order (a sort, a set rebuilt) is still the
/// one the field is typed for.
fn same_frames(a: &[Key], b: &[Key]) -> bool {
    a.len() == b.len() && a.iter().collect::<HashSet<_>>() == b.iter().collect::<HashSet<_>>()
}

/// The library's words and the frames' in hand, each once under
/// [`meta::fold`] in the spelling most files hold it in, the most
/// held first. Read once and kept ([`Words::vocabulary`]): one pass
/// over the index's keywords table, then one over the sidecars in
/// hand for words the index does not have yet, which are all there
/// is with no index.
fn read_vocabulary(st: &State) -> Vec<Word> {
    // Per fold: the place in `out`, and how many files the spelling
    // kept holds, for the spelling the most of them have.
    let mut at: HashMap<String, (usize, usize)> = HashMap::new();
    let mut out: Vec<Word> = Vec::new();
    let indexed = st.views.index_reader.as_ref().map_or_else(Vec::new, |lib| {
        lib.keyword_counts().unwrap_or_else(|e| {
            tracing::warn!("library index: no keywords to offer: {e}");
            Vec::new()
        })
    });
    for (spelling, count) in indexed {
        let folded = meta::fold(&spelling);
        match at.get_mut(&folded) {
            Some((i, best)) => {
                out[*i].count += count;
                if count > *best {
                    *best = count;
                    out[*i].spelling = spelling;
                }
            }
            None => {
                at.insert(folded.clone(), (out.len(), count));
                out.push(Word {
                    folded,
                    spelling,
                    count,
                });
            }
        }
    }
    let known: HashSet<String> = at.into_keys().collect();
    let mut in_hand: HashMap<String, usize> = HashMap::new();
    for word in st.sidecars.iter().flat_map(|s| &s.meta.keywords) {
        let folded = meta::fold(word);
        if known.contains(&folded) {
            continue;
        }
        match in_hand.get(&folded) {
            Some(&i) => out[i].count += 1,
            None => {
                in_hand.insert(folded.clone(), out.len());
                out.push(Word {
                    folded,
                    spelling: word.clone(),
                    count: 1,
                });
            }
        }
    }
    out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.folded.cmp(&b.folded)));
    out
}

/// The vocabulary read, if it is not in hand.
fn want_vocabulary(st: &State) {
    if st.views.words.borrow().vocabulary.is_none() {
        let read = read_vocabulary(st);
        st.views.words.borrow_mut().vocabulary = Some(read);
    }
}

/// The vocabulary dropped, to be read again when next wanted: after an
/// index pass, which may have brought words from files the window
/// never wrote.
pub(crate) fn forget_vocabulary(st: &mut State) {
    st.views.words.get_mut().vocabulary = None;
}

/// A word about to come off the frames chosen, out of the vocabulary
/// in hand by as many of them as hold it: gone from it when no file
/// is left holding it, so it is not offered from memory after it is
/// gone from the library.
fn unlearn(st: &State, word: &str) {
    let folded = meta::fold(word);
    let held = st
        .files_of(&chosen_frames(st))
        .into_iter()
        .filter_map(|f| st.sidecars.get(f))
        .filter(|s| s.meta.keywords.iter().any(|k| meta::fold(k) == folded))
        .count();
    let mut kept = st.views.words.borrow_mut();
    let Some(vocabulary) = kept.vocabulary.as_mut() else {
        return;
    };
    if let Some(i) = vocabulary.iter().position(|w| w.folded == folded) {
        vocabulary[i].count = vocabulary[i].count.saturating_sub(held);
        if vocabulary[i].count == 0 {
            vocabulary.remove(i);
        }
    }
}

/// Words the window just put on frames, into the vocabulary in hand,
/// so the next completion offers them without reading it again.
/// Each is counted for the frames chosen that do not hold it yet.
fn learn(st: &State, words: &[String]) {
    let files = st.files_of(&chosen_frames(st));
    let mut kept = st.views.words.borrow_mut();
    let Some(vocabulary) = kept.vocabulary.as_mut() else {
        return;
    };
    for word in words {
        let folded = meta::fold(word);
        let gaining = files
            .iter()
            .filter_map(|&f| st.sidecars.get(f))
            .filter(|s| !s.meta.keywords.iter().any(|k| meta::fold(k) == folded))
            .count();
        match vocabulary.iter_mut().find(|w| w.folded == folded) {
            Some(w) => w.count += gaining,
            None if gaining > 0 => vocabulary.push(Word {
                folded,
                spelling: word.trim().to_string(),
                count: gaining,
            }),
            None => {}
        }
    }
}

/// The keywords to offer for `typed`, the start of a word: the
/// vocabulary's words that begin with it under [`meta::fold`], and
/// then the paths with a part under it that begins with it, so `sk`
/// offers `Places/Scotland/Skye`; within each, the most held first.
/// None that every frame shown has already, at most [`OFFERED`].
/// Nothing for nothing typed. In memory: no query per key.
pub(crate) fn completions(st: &State, typed: &str) -> Vec<String> {
    let typed = meta::fold(typed);
    if typed.is_empty() {
        return Vec::new();
    }
    want_vocabulary(st);
    let words = st.views.words.borrow();
    let open = || {
        words
            .vocabulary
            .iter()
            .flatten()
            .filter(|w| !words.on_all.contains(&w.folded))
    };
    let below = |w: &&Word| {
        !w.folded.starts_with(&typed)
            && meta::parts(&w.folded)
                .iter()
                .skip(1)
                .any(|part| meta::fold(&meta::join_parts([part])).starts_with(&typed))
    };
    open()
        .filter(|w| w.folded.starts_with(&typed))
        .chain(open().filter(below))
        .take(OFFERED)
        .map(|w| w.spelling.clone())
        .collect()
}

/// The words in `text`, split at its commas, trimmed, the empty ones
/// dropped.
fn words_of(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Put the completions for `typed` on the window, the pick off them.
fn offer(st: &State, app: &App, typed: &str) {
    let offered: Vec<slint::SharedString> =
        completions(st, typed).into_iter().map(Into::into).collect();
    app.set_keyword_pick(-1);
    app.set_keyword_completions(ModelRc::new(VecModel::from(offered)));
}

/// `words` onto the selection, and into the vocabulary.
fn add_words(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>, words: Vec<String>) {
    learn(&state.borrow(), &words);
    meta_on_selection(state, app, worker, Change::AddKeywords(words));
}

pub(crate) fn install(app: &App, state: &Rc<Shared>, worker: &Rc<Worker>) {
    // The Keywords field taken: its words read now, if they are not in
    // hand, rather than at the first key.
    {
        let state = state.clone();
        app.on_keyword_focused(move || want_vocabulary(&state.borrow()));
    }
    // What is typed in the Keywords field: a comma ends a word, which
    // goes on at once, the rest left in the field; what is left is
    // completed from the library's words.
    {
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        app.on_keyword_typed(move |text| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let mut typed = text.as_str();
            if let Some(cut) = typed.rfind(',') {
                let done = words_of(&typed[..cut]);
                typed = typed[cut + 1..].trim_start();
                app.set_keyword_text(typed.into());
                if !done.is_empty() {
                    add_words(&state, &app, &worker, done);
                }
            }
            offer(&state.borrow(), &app, typed);
        });
    }
    // A word taken: Enter on what is typed, Tab or a click on a
    // completion, a click on a word only some of the frames have.
    {
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        app.on_keyword_added(move |text| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let words = words_of(&text);
            offer(&state.borrow(), &app, "");
            if !words.is_empty() {
                add_words(&state, &app, &worker, words);
            }
        });
    }
    {
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        app.on_keyword_removed(move |word| {
            if let Some(app) = app_weak.upgrade() {
                unlearn(&state.borrow(), &word);
                meta_on_selection(&state, &app, &worker, Change::RemoveKeyword(word.into()));
            }
        });
    }
    // A METADATA row typed into (§768): kept as typed, for the frames
    // the fields show, until the row is done with or the selection
    // moves (`show_frame_words`), whichever comes first.
    {
        let state = state.clone();
        app.on_meta_field_typed(move |key, text| {
            let st = state.borrow();
            let mut words = st.views.words.borrow_mut();
            match words
                .typed
                .iter_mut()
                .find(|(k, _)| k.as_str() == key.as_str())
            {
                Some(t) => t.1 = text.into(),
                None => words.typed.push((key.into(), text.into())),
            }
        });
    }
    // Reset a place field to its looked-up name (§1085) on every photo the
    // rows show.
    {
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        app.on_meta_field_reset(move |key| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let Some(field) = place_of(&key) else {
                return;
            };
            let keys = {
                let st = state.borrow();
                let mut words = st.views.words.borrow_mut();
                words.typed.retain(|(k, _)| k.as_str() != key.as_str());
                if words.shown_for.is_empty() {
                    drop(words);
                    chosen_keys(&st)
                } else {
                    words.shown_for.clone()
                }
            };
            meta_on_keys(&state, &app, &worker, keys, Change::Automatic(field));
        });
    }
    // A row done with (Enter, the focus gone): that field alone, on
    // every frame the fields show, as a metadata preset with only it
    // ticked lays it. Sent already when the selection moved first.
    {
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        app.on_meta_field_edited(move |key, text| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let send = {
                let st = state.borrow();
                let mut words = st.views.words.borrow_mut();
                let Some(at) = words
                    .typed
                    .iter()
                    .position(|(k, _)| k.as_str() == key.as_str())
                else {
                    return;
                };
                words.typed.remove(at);
                drop(words);
                row_to_shown(&st, &key, text.into())
            };
            if let Some((keys, change)) = send {
                meta_on_keys(&state, &app, &worker, keys, change);
            }
        });
    }
    // The title, once the field is done with: Enter, the focus gone
    // elsewhere with the text changed, or a click on a frame. It is the
    // frames' the field shows, which a click in the strip has not moved
    // yet when it sends.
    {
        let (state, worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
        app.on_title_edited(move |text| {
            if let Some(app) = app_weak.upgrade() {
                title_to_shown(&state, &app, &worker, text.into());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_position_reads_back_as_shown() {
        use greycard_core::geo::Gps;
        use greycard_edit::meta::Change;
        let at = Gps::new(47.6553, -122.3035, Some(56.0)).unwrap();
        assert_eq!(
            typed_position(&gps_words(at)),
            Some(Change::Position(Some(at.into())))
        );
        assert_eq!(typed_position(""), Some(Change::Position(None)));
        assert_eq!(typed_position("somewhere"), None);
        assert_eq!(
            typed_position("47 39 19 N, 122 18 13 W"),
            Some(Change::Position(
                Gps::new(
                    47.0 + 39.0 / 60.0 + 19.0 / 3600.0,
                    -(122.0 + 18.0 / 60.0 + 13.0 / 3600.0),
                    None
                )
                .map(Into::into)
            ))
        );
    }

    #[test]
    fn a_position_in_words() {
        use greycard_core::geo::Gps;
        let g = |lat, lon, alt| gps_words(Gps::new(lat, lon, alt).unwrap());
        assert_eq!(
            g(47.65530001, -122.3035, Some(55.6)),
            "47.6553° N, 122.3035° W · 56 m"
        );
        assert_eq!(g(-33.85, 151.2, None), "33.8500° S, 151.2000° E");
        assert_eq!(g(-0.00001, 0.00004, None), "0.0000° N, 0.0000° E");
        assert_eq!(g(10.0, 20.0, Some(-12.4)), "10.0000° N, 20.0000° E · -12 m");
    }
    use crate::panel::browser::show_set;
    use crate::testing::{self, folder, press, state_for, type_text, window};
    use slint::platform::Key;
    use std::path::PathBuf;

    /// Frames `0..n` of `folder(n)` open, the first on screen and all
    /// of them chosen.
    fn chosen(n: usize) -> (App, Rc<Shared>, Rc<Worker>) {
        let app = window(n);
        let (state, worker) = state_for(&app, folder(n));
        app.invoke_select(0);
        {
            let mut st = state.borrow_mut();
            st.views.picked = (0..n).collect();
            show_set(&mut st, &app);
        }
        (app, state, worker)
    }

    fn keywords_of(st: &State, i: usize) -> Vec<String> {
        st.sidecars[i].meta.keywords.clone()
    }

    fn chips(app: &App) -> Vec<(String, bool)> {
        app.get_frame_keywords()
            .iter()
            .map(|c| (c.word.to_string(), c.all))
            .collect()
    }

    /// A keyword typed goes on every frame chosen, as a rating key's
    /// stars do, and a word taken off comes off all of them whatever
    /// its case there. One that only some of the frames carry is shown
    /// dimmed, and taken again it goes on the rest.
    #[test]
    fn a_keyword_goes_on_every_frame_chosen_and_comes_off_them_all() {
        let (app, state, _worker) = chosen(3);
        state.borrow_mut().sidecars[2].meta.add_keyword("Boat");
        crate::panel::browser::show_frame_tags(&state.borrow(), &app);
        assert_eq!(chips(&app), [("Boat".to_string(), false)]);

        app.invoke_keyword_added("Harbor, dusk".into());
        for i in 0..3 {
            let words = keywords_of(&state.borrow(), i);
            assert!(
                words.ends_with(&["Harbor".into(), "dusk".into()]),
                "{i}: {words:?}"
            );
        }
        assert_eq!(
            chips(&app),
            [
                ("Harbor".to_string(), true),
                ("dusk".to_string(), true),
                ("Boat".to_string(), false)
            ]
        );

        app.invoke_keyword_removed("HARBOR".into());
        for i in 0..3 {
            assert!(!keywords_of(&state.borrow(), i).contains(&"Harbor".to_string()));
        }
        // The dimmed word, taken: on all three now.
        app.invoke_keyword_added("Boat".into());
        assert!(chips(&app).iter().all(|(_, all)| *all), "{:?}", chips(&app));
        assert_eq!(keywords_of(&state.borrow(), 0), ["dusk", "Boat"]);
        assert_eq!(keywords_of(&state.borrow(), 2), ["Boat", "dusk"]);
    }

    /// A title typed is every frame's. Over frames whose titles
    /// differ the field is empty and says Mixed, and nothing is
    /// written until a title is sent.
    #[test]
    fn a_title_is_every_frames_and_a_mixed_one_says_so() {
        let (app, state, _worker) = chosen(2);
        state.borrow_mut().sidecars[1].meta.set_title("Dawn");
        crate::panel::browser::show_frame_tags(&state.borrow(), &app);
        assert!(app.get_frame_title_mixed());
        assert_eq!(app.get_frame_title(), "");

        app.invoke_title_edited("  Dusk ".into());
        for i in 0..2 {
            assert_eq!(state.borrow().sidecars[i].meta.title, "Dusk");
        }
        assert!(!app.get_frame_title_mixed());
        assert_eq!(app.get_frame_title(), "Dusk");

        // One frame alone: its own title.
        app.invoke_select(1);
        {
            let mut st = state.borrow_mut();
            st.views.picked.clear();
            show_set(&mut st, &app);
        }
        app.invoke_title_edited("".into());
        assert_eq!(state.borrow().sidecars[1].meta.title, "");
        assert_eq!(state.borrow().sidecars[0].meta.title, "Dusk");
    }

    /// A comma ends a word, which goes on at once, and what follows it
    /// stays in the field and is completed: from the frames' words
    /// in hand, each once whatever its case, none that every frame
    /// chosen has already, and nothing for nothing typed.
    #[test]
    fn a_comma_ends_a_word_and_the_rest_is_completed() {
        let app = window(3);
        let (state, _worker) = state_for(&app, folder(3));
        {
            let mut st = state.borrow_mut();
            st.sidecars[2]
                .meta
                .set_keywords(vec!["seaside".into(), "Sea".into()]);
        }
        app.invoke_select(0);
        app.invoke_keyword_typed("harbor, SE".into());
        assert_eq!(keywords_of(&state.borrow(), 0), ["harbor"]);
        assert_eq!(app.get_keyword_text(), "SE");
        let offered: Vec<String> = app
            .get_keyword_completions()
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            offered,
            ["Sea", "seaside"],
            "by how many hold them, then by the word"
        );

        // The frame has "Sea" now: it is not offered again.
        app.invoke_keyword_added("sea".into());
        assert_eq!(completions(&state.borrow(), "s"), ["seaside"]);
        assert!(completions(&state.borrow(), " ").is_empty());
        assert!(completions(&state.borrow(), "x").is_empty());
    }

    /// A path is offered by any of its parts typed, after the words
    /// that begin so, and its chip shows a slash within a word as a
    /// slash; taking the chip off takes that keyword off.
    #[test]
    fn a_path_is_offered_by_its_leaf_and_shown_as_it_reads() {
        let app = window(2);
        let (state, _worker) = state_for(&app, folder(2));
        state.borrow_mut().sidecars[1].meta.set_keywords(vec![
            "Places/Scotland/Skye".into(),
            "Skerries".into(),
            r"Music/AC\/DC".into(),
        ]);
        app.invoke_select(0);
        assert_eq!(
            completions(&state.borrow(), "sk"),
            ["Skerries", "Places/Scotland/Skye"]
        );
        // Typed as a path, `ac/d` is two levels, and no part begins so.
        assert!(completions(&state.borrow(), "ac/d").is_empty());
        assert_eq!(completions(&state.borrow(), r"ac\/"), [r"Music/AC\/DC"]);
        app.invoke_keyword_added(r"Music/AC\/DC, Places / Skye".into());
        assert_eq!(
            keywords_of(&state.borrow(), 0),
            [r"Music/AC\/DC", "Places/Skye"]
        );
        let shown: Vec<(String, String)> = app
            .get_frame_keywords()
            .iter()
            .map(|c| (c.word.to_string(), c.shown.to_string()))
            .collect();
        assert_eq!(
            shown,
            [
                (r"Music/AC\/DC".to_string(), "Music/AC/DC".to_string()),
                ("Places/Skye".to_string(), "Places/Skye".to_string()),
            ]
        );
        app.invoke_keyword_removed(r"Music/AC\/DC".into());
        assert_eq!(keywords_of(&state.borrow(), 0), ["Places/Skye"]);
    }

    /// The completions are the library's words first, the most held
    /// at the top, so a word on frames in another folder is offered;
    /// the frames in hand add what the index has not yet seen.
    #[test]
    fn the_completions_are_the_librarys_words_first() {
        use greycard_library::fixture::{R5, R6, write_frame};
        let dir = testing::scratch_dir("words-index");
        let other = dir.join("other");
        std::fs::create_dir_all(&other).unwrap();
        for (i, (name, words)) in [
            ("a.tif", vec!["Harvest"]),
            ("b.tif", vec!["Harbor", "Harvest"]),
        ]
        .into_iter()
        .enumerate()
        {
            let f = other.join(name);
            write_frame(&f, if i == 0 { &R5 } else { &R6 }, i as u16 + 1);
            let mut s = greycard_edit::Sidecar::default();
            s.meta
                .set_keywords(words.into_iter().map(String::from).collect());
            s.save(&f).unwrap();
        }
        let mut lib = greycard_library::Library::open_in_memory().unwrap();
        lib.index_folder(&other, &mut |_| {}).unwrap();

        let app = window(2);
        let (state, _worker) = state_for(&app, folder(2));
        app.invoke_select(0);
        {
            let mut st = state.borrow_mut();
            st.sidecars[1].meta.add_keyword("Harlem");
            st.views.index_reader = Some(lib);
        }
        assert_eq!(
            completions(&state.borrow(), "har"),
            ["Harvest", "Harbor", "Harlem"]
        );
        drop(state);
        testing::remove_dir_retry(&dir);
    }

    /// In culling, a keyword and a title join the undo as a rating
    /// does, and the word over the picture says what the frame
    /// carries; and with Move on switched on a keyword leaves the
    /// selection where it is, since the next word typed is for the
    /// same frame.
    #[test]
    fn culling_undoes_a_keyword_and_a_title_and_does_not_move_on_for_them() {
        let app = window(3);
        let (state, _worker) = state_for(&app, folder(3));
        app.invoke_select(0);
        {
            let mut st = state.borrow_mut();
            crate::panel::cull::enter_cull(&mut st, &app, 1);
            st.culling.cull_move_on = true;
        }
        app.invoke_keyword_added("sea".into());
        assert_eq!(crate::testing::toast(&app), "Keyword sea");
        app.invoke_title_edited("Dusk".into());
        assert_eq!(state.borrow().current, Some(0), "not moved on");
        assert_eq!(keywords_of(&state.borrow(), 0), ["sea"]);
        assert_eq!(state.borrow().sidecars[0].meta.title, "Dusk");

        app.invoke_undo();
        assert_eq!(state.borrow().sidecars[0].meta.title, "");
        assert_eq!(crate::testing::toast(&app), "Undo: No title");
        assert_eq!(app.get_frame_title(), "");
        app.invoke_undo();
        assert!(keywords_of(&state.borrow(), 0).is_empty());
        assert!(chips(&app).is_empty(), "the chip went with it");
        app.invoke_redo();
        assert_eq!(keywords_of(&state.borrow(), 0), ["sea"]);

        // A rating key still moves on, as ever.
        app.invoke_meta_key("3".into());
        assert_eq!(state.borrow().current, Some(1));
    }

    /// The words reach the disk as a rating does: the sidecar, the
    /// XMP beside it with XMPs on, and the index's row, whose words
    /// the next completion offers; the filter's keyword chips count
    /// them at once.
    #[test]
    fn the_words_reach_the_sidecar_the_xmp_and_the_index() {
        use crate::library::{Indexer, Told};
        use greycard_library::fixture::{R5, R6, write_frame};
        use std::time::Duration;
        let dir = testing::scratch_dir("words-disk");
        let shoot = dir.join("shoot");
        std::fs::create_dir_all(&shoot).unwrap();
        let files: Vec<PathBuf> = vec![shoot.join("a.tif"), shoot.join("b.tif")];
        write_frame(&files[0], &R5, 1);
        write_frame(&files[1], &R6, 2);
        let db = dir.join("data").join("library.sqlite");
        let (tx, rx) = std::sync::mpsc::channel();
        let indexer = Indexer::start(db.clone(), move |told| {
            let _ = tx.send(told);
        })
        .expect("the indexer starts");
        let wait = |want: &dyn Fn(&Told) -> bool| loop {
            let told = rx
                .recv_timeout(Duration::from_secs(20))
                .expect("the indexer answers");
            if want(&told) {
                return;
            }
        };
        wait(&|t| matches!(t, Told::Opened(_)));
        indexer.folders(vec![shoot.clone()], 1);
        wait(&|t| matches!(t, Told::Indexed { .. }));

        let app = window(2);
        let (state, worker) = state_for(&app, files.clone());
        {
            let mut st = state.borrow_mut();
            st.window.write_sidecars = true;
            st.window.xmp_sidecars = true;
            st.views.index = Some(indexer);
            crate::panel::browser::rebuild_browser(&mut st, &app);
        }
        app.invoke_select(0);
        {
            let mut st = state.borrow_mut();
            st.views.picked = vec![0, 1];
            show_set(&mut st, &app);
        }
        app.invoke_keyword_added("Harbor".into());
        app.invoke_title_edited("Dusk".into());
        for f in &files {
            let s = greycard_edit::Sidecar::load_as_file(f)
                .unwrap()
                .expect("a sidecar");
            assert_eq!(s.meta.keywords, ["Harbor"], "{}", f.display());
            assert_eq!(s.meta.title, "Dusk");
            let xmp = greycard_edit_io::xmp::path_of(f).expect("an XMP");
            let packet =
                greycard_edit_io::xmp::read(&std::fs::read_to_string(&xmp).unwrap()).unwrap();
            assert_eq!(packet.meta.keywords, ["Harbor"]);
            assert_eq!(packet.meta.title, "Dusk");
        }
        // The filter's keyword chip counts both.
        let harbor = crate::library::facet_rows(&state.borrow())
            .iter()
            .flat_map(|row| row.chips.iter().collect::<Vec<_>>())
            .find(|c| c.text == "Harbor")
            .map(|c| c.count);
        assert_eq!(harbor, Some(2));

        // The index's rows, once the saves are in.
        wait(&|t| matches!(t, Told::FilesIndexed(..)));
        let reader = greycard_library::Library::open_read_only(&db).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while !reader
            .keyword_counts()
            .unwrap()
            .contains(&("Harbor".to_string(), 2))
        {
            assert!(
                std::time::Instant::now() < deadline,
                "the rows never had it"
            );
            wait(&|t| matches!(t, Told::FilesIndexed(..)));
        }
        assert!(
            reader
                .keyword_counts()
                .unwrap()
                .contains(&("Harbor".to_string(), 2))
        );
        let indexer = state.borrow_mut().views.index.take().unwrap();
        indexer.stop(Duration::from_secs(20));
        drop(reader);
        drop(worker);
        testing::remove_scratch(state, &dir);
    }

    /// The fields typed in, as a hand does: a click in the Keywords
    /// field, a few letters, Tab for the completion, a word and Enter,
    /// and Escape to give the keys back, after which 3 is a rating
    /// again. Then the Title field: typed and Enter is every frame's,
    /// and Escape puts what was there back. Not focused, the fields
    /// take no key at all.
    #[test]
    fn the_fields_take_typing_tab_enter_and_escape_and_give_the_keys_back() {
        let app = window(2);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        let (state, _worker) = state_for(&app, folder(2));
        state.borrow_mut().sidecars[1].meta.add_keyword("seaside");
        app.invoke_select(0);
        in_library(&app);

        // Not focused: a 2 is the rating key's.
        press(&app, "2");
        assert_eq!(state.borrow().sidecars[0].meta.rating, 2);
        assert!(keywords_of(&state.borrow(), 0).is_empty());

        let (at, size) = testing::by_id(&app, "MetaSection::keyword-field");
        testing::click(&app, at.x + size.width / 2.0, at.y + size.height / 2.0);
        type_text(&app, "sea");
        assert_eq!(app.get_keyword_text(), "sea");
        assert_eq!(app.get_keyword_completions().row_count(), 1);
        press(&app, Key::Tab);
        assert_eq!(keywords_of(&state.borrow(), 0), ["seaside"]);
        assert_eq!(app.get_keyword_text(), "", "emptied for the next");
        type_text(&app, "dusk");
        press(&app, Key::Return);
        assert_eq!(keywords_of(&state.borrow(), 0), ["seaside", "dusk"]);
        assert_eq!(
            state.borrow().sidecars[0].meta.rating,
            2,
            "typed, not rated"
        );
        type_text(&app, "half");
        press(&app, Key::Escape);
        assert_eq!(app.get_keyword_text(), "", "Escape drops what was typed");
        press(&app, "3");
        assert_eq!(
            state.borrow().sidecars[0].meta.rating,
            3,
            "the keys are back"
        );

        let (at, size) = testing::by_id(&app, "MetaSection::title-field");
        testing::click(&app, at.x + size.width / 2.0, at.y + size.height / 2.0);
        type_text(&app, "Dusk");
        press(&app, Key::Return);
        assert_eq!(state.borrow().sidecars[0].meta.title, "Dusk");
        let (at, size) = testing::by_id(&app, "MetaSection::title-field");
        testing::click(&app, at.x + size.width / 2.0, at.y + size.height / 2.0);
        type_text(&app, "x");
        press(&app, Key::Escape);
        assert_eq!(state.borrow().sidecars[0].meta.title, "Dusk");
        assert_eq!(app.get_title_text(), "Dusk", "what was there, back");
        press(&app, "4");
        assert_eq!(state.borrow().sidecars[0].meta.rating, 4);
        assert_eq!(state.borrow().sidecars[0].meta.title, "Dusk");
    }

    /// Library with its right sidebar out, where the title and the
    /// keywords are beside the grid (§756).
    fn in_library(app: &App) {
        crate::panes::set_library_right_away(app, false);
        app.set_grid_open(true);
        testing::settle(app);
    }

    /// The fields are where a hand looks for them in each view (§756):
    /// under CULLING in culling and in Library's right sidebar, and
    /// not on the Develop tab, which is the edit's.
    #[test]
    fn the_fields_are_in_culling_and_beside_the_grid_and_not_in_develop() {
        let app = window(2);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        // Library's right sidebar out, METADATA in it over the loupe.
        crate::panes::set_library_right_away(&app, false);
        let (state, _worker) = state_for(&app, folder(2));
        app.invoke_select(0);
        assert_eq!(testing::count_id(&app, "MetaSection::title-field"), 0);
        crate::panel::cull::enter_cull(&mut state.borrow_mut(), &app, 1);
        assert_eq!(app.get_panel_tab(), "Cull");
        // The Loupe's panel is Library's, open the first time.
        testing::settle(&app);
        assert!(!app.get_right_hidden());
        testing::by_id(&app, "MetaSection::keyword-field");
        assert_eq!(testing::count_id(&app, "MetaSection::keyword-field"), 1);
        in_library(&app);
        // CULLING's own under the grid, and Library's right sidebar's.
        assert_eq!(testing::count_id(&app, "MetaSection::keyword-field"), 2);
    }

    /// However many words are on a frame, the field under them keeps
    /// its own height: the section grows with the chips and the pane
    /// scrolls, under CULLING and beside the grid.
    #[test]
    fn the_keyword_field_keeps_its_height_under_many_words() {
        let app = window(2);
        // Tall enough that the pane beside the grid, over the strip
        // Library keeps (§756), still has METADATA in view.
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 1100.0));
        let (state, _worker) = state_for(&app, folder(2));
        app.invoke_select(0);
        app.set_panel_tab(crate::panel::cull::CULL_TAB.into());
        app.set_collapsed_metadata(false);
        let empty = testing::by_id(&app, "MetaSection::keyword-field").1.height;
        assert!(empty > 10.0, "a line of its own: {empty}");
        let words: Vec<String> = (0..20)
            .map(|i| format!("{}{i}", ["harbor", "dusk", "fishing boats"][i % 3]))
            .collect();
        app.invoke_keyword_added(words.join(", ").into());
        assert_eq!(keywords_of(&state.borrow(), 0).len(), 20);
        // The section's fold moves to its new height.
        testing::settle(&app);
        testing::settle(&app);
        let full = testing::by_id(&app, "MetaSection::keyword-field").1.height;
        assert_eq!(full, empty, "under CULLING");
        crate::panes::set_library_right_away(&app, false);
        app.set_grid_open(true);
        testing::settle(&app);
        testing::settle(&app);
        use i_slint_backend_testing::ElementHandle;
        let heights: Vec<f32> =
            ElementHandle::find_by_element_id(&app, "MetaSection::keyword-field")
                .map(|e| e.size().height)
                .collect();
        assert_eq!(
            heights.len(),
            2,
            "the panel's under the grid, and Library's right sidebar's"
        );
        for h in heights {
            assert_eq!(h, empty, "beside the grid");
        }
    }

    /// A title typed and not yet sent is the frame's it was typed
    /// for when another frame is clicked in the strip: sent before the
    /// selection moves, not dropped and not put on the frame clicked.
    #[test]
    fn a_title_typed_goes_on_its_frame_when_another_is_clicked() {
        let app = window(3);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        let (state, _worker) = state_for(&app, folder(3));
        app.invoke_select(0);
        in_library(&app);
        let (at, size) = testing::by_id(&app, "MetaSection::title-field");
        testing::click(&app, at.x + size.width / 2.0, at.y + size.height / 2.0);
        type_text(&app, "Dusk");
        let (x, y) = testing::strip_cell(&app, 1);
        testing::click(&app, x, y);
        settle();
        assert_eq!(state.borrow().current, Some(1), "the click chose it");
        assert_eq!(state.borrow().sidecars[0].meta.title, "Dusk");
        assert_eq!(state.borrow().sidecars[1].meta.title, "");
        assert_eq!(app.get_frame_title(), "");
        // The field shows the frame clicked, untyped: the next key is
        // a title of its own, not "Dusk" and more.
        assert_eq!(app.get_title_text(), "");
        assert!(!app.get_title_dirty());
        let (at, size) = testing::by_id(&app, "MetaSection::title-field");
        testing::click(&app, at.x + size.width / 2.0, at.y + size.height / 2.0);
        type_text(&app, "x");
        press(&app, Key::Return);
        settle();
        assert_eq!(state.borrow().sidecars[1].meta.title, "x");
        assert_eq!(state.borrow().sidecars[0].meta.title, "Dusk");
    }

    /// A caption typed and not yet sent is the frame's it was typed for
    /// when another frame is clicked, as the title is: not put on the
    /// frame clicked, and not left in the row over it.
    #[test]
    fn a_caption_typed_goes_on_its_frame_when_another_is_clicked() {
        let app = window(3);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        let (state, _worker) = state_for(&app, folder(3));
        app.invoke_select(0);
        in_library(&app);
        let caption = || {
            app.get_meta_fields()
                .iter()
                .find(|f| f.key == "caption")
                .map(|f| f.value.to_string())
                .unwrap_or_default()
        };
        let (at, size) = testing::by_id(&app, "MetaRow::input");
        testing::click(&app, at.x + size.width / 2.0, at.y + size.height / 2.0);
        type_text(&app, "Harbor");
        let (x, y) = testing::strip_cell(&app, 1);
        testing::click(&app, x, y);
        settle();
        testing::settle(&app);
        assert_eq!(state.borrow().current, Some(1), "the click chose it");
        assert_eq!(state.borrow().sidecars[0].meta.caption, "Harbor");
        assert_eq!(state.borrow().sidecars[1].meta.caption, "");
        assert_eq!(caption(), "");
        let shown =
            i_slint_backend_testing::ElementHandle::find_by_element_id(&app, "MetaRow::input")
                .next()
                .expect("the caption row")
                .query_descendants()
                .match_predicate(|e| e.accessible_value().is_some())
                .find_first()
                .and_then(|e| e.accessible_value())
                .unwrap_or_default();
        assert_eq!(shown, "", "the row shows the frame clicked");
        // Typed on the frame now chosen, and sent with Enter: its own.
        let (at, size) = testing::by_id(&app, "MetaRow::input");
        testing::click(&app, at.x + size.width / 2.0, at.y + size.height / 2.0);
        type_text(&app, "Quay");
        press(&app, Key::Return);
        settle();
        assert_eq!(state.borrow().sidecars[1].meta.caption, "Quay");
        assert_eq!(state.borrow().sidecars[0].meta.caption, "Harbor");
    }

    /// Timers due now, run: what the window does on its next turn.
    fn settle() {
        slint::platform::update_timers_and_animations();
    }

    /// A right-click on a frame not chosen opens it at once, before
    /// the field hears it lost the focus: the title typed is still the
    /// first frame's, sent to it on the next turn, and neither put on
    /// the frame right-clicked nor left in the field over it.
    #[test]
    fn a_title_typed_stays_with_its_frame_through_a_right_click() {
        use slint::platform::{PointerEventButton, WindowEvent};
        let app = window(3);
        app.window()
            .set_size(slint::LogicalSize::new(1500.0, 950.0));
        let (state, _worker) = state_for(&app, folder(3));
        app.invoke_select(0);
        in_library(&app);
        let (at, size) = testing::by_id(&app, "MetaSection::title-field");
        testing::click(&app, at.x + size.width / 2.0, at.y + size.height / 2.0);
        type_text(&app, "Dusk");
        let (x, y) = testing::strip_cell(&app, 2);
        let position = slint::LogicalPosition::new(x, y);
        let button = PointerEventButton::Right;
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            app.window().dispatch_event(event);
        }
        press(&app, Key::Escape);
        settle();
        assert_eq!(state.borrow().current, Some(2), "the right-click opened it");
        assert_eq!(state.borrow().sidecars[0].meta.title, "Dusk");
        assert_eq!(state.borrow().sidecars[2].meta.title, "");
        assert_eq!(app.get_title_text(), "");
        assert!(!app.get_title_dirty());
    }

    /// The selection moved by a path that sends nothing first, two
    /// frames whose titles are both empty: the text typed goes to the
    /// frame it was typed for once the state is free, and the field
    /// starts again clean on the new one, the keyword half typed
    /// dropped with it.
    #[test]
    fn a_selection_moved_under_the_field_hands_the_title_to_its_frames() {
        let app = window(2);
        let (state, _worker) = state_for(&app, folder(2));
        app.invoke_select(0);
        app.set_title_text("Dusk".into());
        app.set_title_dirty(true);
        app.set_keyword_text("har".into());
        app.invoke_select(1);
        assert_eq!(app.get_title_text(), "", "the new photo's");
        assert!(!app.get_title_dirty());
        assert_eq!(app.get_keyword_text(), "");
        settle();
        assert_eq!(state.borrow().sidecars[0].meta.title, "Dusk");
        assert_eq!(state.borrow().sidecars[1].meta.title, "");
        // A blur that comes late sends nothing more.
        app.invoke_title_edited("".into());
        assert_eq!(state.borrow().sidecars[0].meta.title, "Dusk");
    }

    /// The same frames in another order are the frames the field is
    /// typed for: a set put in another order does not start it again.
    #[test]
    fn the_same_frames_in_another_order_keep_the_field() {
        let key = |p: &str| crate::versions::Key {
            path: p.into(),
            version: None,
            name: None,
        };
        let (a, b, c) = (key("a"), key("b"), key("c"));
        assert!(same_frames(
            &[a.clone(), b.clone()],
            &[b.clone(), a.clone()]
        ));
        assert!(!same_frames(&[a.clone(), b.clone()], &[a.clone(), c]));
        assert!(!same_frames(std::slice::from_ref(&a), &[a.clone(), b]));

        let (app, state, _worker) = chosen(3);
        app.set_title_text("Dus".into());
        app.set_title_dirty(true);
        {
            let mut st = state.borrow_mut();
            st.views.picked = vec![2, 1, 0];
            show_set(&mut st, &app);
        }
        assert!(app.get_title_dirty(), "still being typed");
        assert_eq!(app.get_title_text(), "Dus");
    }

    /// Over a Mixed set, a field typed in and erased is not a title:
    /// nothing is sent, and every frame keeps its own.
    #[test]
    fn an_erased_field_over_a_mixed_set_clears_nothing() {
        let (app, state, _worker) = chosen(2);
        state.borrow_mut().sidecars[0].meta.set_title("Dawn");
        crate::panel::browser::show_frame_tags(&state.borrow(), &app);
        assert!(app.get_frame_title_mixed());
        app.invoke_title_edited("  ".into());
        assert_eq!(state.borrow().sidecars[0].meta.title, "Dawn");
        // Typed and erased, then the selection gone: nothing either.
        app.set_title_dirty(true);
        app.set_title_text("".into());
        app.invoke_select(1);
        settle();
        assert_eq!(state.borrow().sidecars[0].meta.title, "Dawn");
        // Over a set that shares one, an empty title is a title.
        app.invoke_title_edited("".into());
        assert_eq!(state.borrow().sidecars[1].meta.title, "");
    }

    /// The window closed with a title typed and not sent, over two
    /// frames, one of them still standing in from its row: the quit, in
    /// the order `startup::main` makes it (the title, the import left,
    /// the worker stopped, the index closed), reads the stand-in there
    /// and then, and both frames have the title on disk, the stand-in
    /// its own stars beside it.
    #[test]
    fn a_title_typed_is_kept_when_the_window_closes() {
        use crate::library::{Indexer, Told};
        use greycard_library::fixture::{R5, R6, write_frame};
        use std::time::Duration;
        let dir = testing::scratch_dir("words-quit");
        let shoot = dir.join("shoot");
        std::fs::create_dir_all(&shoot).unwrap();
        let files = vec![shoot.join("a.tif"), shoot.join("b.tif")];
        write_frame(&files[0], &R5, 1);
        write_frame(&files[1], &R6, 2);
        let mut s = greycard_edit::Sidecar::default();
        s.meta.set_rating(3);
        s.meta.set_caption("kept");
        s.save(&files[1]).unwrap();
        let db = dir.join("data").join("library.sqlite");
        let (tx, rx) = std::sync::mpsc::channel();
        let indexer = Indexer::start(db, move |told| {
            let _ = tx.send(told);
        })
        .expect("the indexer starts");
        let wait = |want: &dyn Fn(&Told) -> bool| loop {
            let told = rx
                .recv_timeout(Duration::from_secs(20))
                .expect("the indexer answers");
            if want(&told) {
                return;
            }
        };
        wait(&|t| matches!(t, Told::Opened(_)));
        indexer.folders(vec![shoot.clone()], 1);
        wait(&|t| matches!(t, Told::Indexed { .. }));

        let app = window(2);
        let (state, worker) = state_for(&app, files.clone());
        {
            let mut st = state.borrow_mut();
            st.window.write_sidecars = true;
            st.views.index = Some(indexer);
            // b stands in from its row, which carries its stars.
            st.from_row[1] = crate::rows::FromRow {
                read: false,
                ..crate::rows::FromRow::read()
            };
            st.sidecars[1].meta.set_rating(3);
            crate::panel::browser::rebuild_browser(&mut st, &app);
        }
        app.invoke_select(0);
        {
            let mut st = state.borrow_mut();
            st.views.picked = vec![0, 1];
            show_set(&mut st, &app);
            assert!(!crate::rows::is_loaded(&st, 1), "b still stands in");
        }
        app.set_title_text("Dusk".into());
        app.set_title_dirty(true);

        // The quit, after the event loop: no turn of it is left.
        send_title(&state, &app);
        crate::panel::import::leave(
            &mut state.borrow_mut().import,
            crate::panel::import::CLOSE_WAIT,
        );
        worker.stop();
        {
            let mut st = state.borrow_mut();
            st.views.index_reader = None;
            if let Some(indexer) = st.views.index.take() {
                indexer.stop(crate::worker::LEAVING);
            }
        }
        assert!(!app.get_title_dirty());
        for f in &files {
            let s = greycard_edit::Sidecar::load_as_file(f)
                .unwrap()
                .expect("a sidecar");
            assert_eq!(s.meta.title, "Dusk", "{}", f.display());
        }
        let b = greycard_edit::Sidecar::load_as_file(&files[1])
            .unwrap()
            .unwrap();
        assert_eq!(b.meta.rating, 3);
        assert_eq!(b.meta.caption, "kept", "read before it was written");
        drop(state);
        testing::remove_dir_retry(&dir);
    }

    /// The vocabulary is read once and kept: a key typed does not read
    /// the index again, a word put on in the window is offered from
    /// memory, and an index pass has it read again. Spellings that
    /// differ in ASCII's case alone are one word, as on a frame.
    #[test]
    fn the_vocabulary_is_read_once_and_learns_the_words_put_on() {
        let app = window(2);
        let (state, _worker) = state_for(&app, folder(2));
        app.invoke_select(0);
        state.borrow_mut().sidecars[1]
            .meta
            .set_keywords(vec!["Harbor".into()]);
        assert_eq!(completions(&state.borrow(), "HAR"), ["Harbor"]);
        // Read: a word that arrives behind the window's back is not
        // seen until the vocabulary is read again.
        state.borrow_mut().sidecars[1].meta.add_keyword("Harvest");
        assert_eq!(completions(&state.borrow(), "har"), ["Harbor"]);
        // A word the window puts on is offered from memory.
        app.invoke_keyword_added("Hart".into());
        app.invoke_select(1);
        assert_eq!(completions(&state.borrow(), "har"), ["Hart"]);
        // An index pass: read again, the late word with it, over the
        // first frame, which has Hart.
        forget_vocabulary(&mut state.borrow_mut());
        app.invoke_select(0);
        assert_eq!(completions(&state.borrow(), "har"), ["Harbor", "Harvest"]);
        // Taken off the one frame that held it: gone from memory too,
        // and not offered over the other frame.
        app.invoke_keyword_removed("hart".into());
        app.invoke_select(1);
        assert!(completions(&state.borrow(), "hart").is_empty());
        // Harbor, on one frame and taken off it, is gone; on two, it
        // would be offered still.
        app.invoke_keyword_removed("Harbor".into());
        app.invoke_select(0);
        assert_eq!(completions(&state.borrow(), "har"), ["Harvest"]);
    }
}
