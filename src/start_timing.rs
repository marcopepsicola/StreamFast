//! Timing log of the steps from a title sheet to the first video picture.
//! Always compiled; writes nothing unless given a file path. The API takes only typed
//! values so no address, title, id, token, server name or error text can reach the file.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::sync::mpsc::{self, Sender};
use std::sync::Mutex;
use std::thread;
use std::time::Instant;

const MAX_FILE_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListSource {
    Ahead,
    FromPlay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiproduciState {
    AlreadyArrived,
    InArrival,
    ToAsk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerReady {
    Yes,
    No,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressClass {
    Playback,
    Proxy,
    Server,
    External,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotPreparedReason {
    NoVersion,
    RememberedMissing,
    NotReady,
    AlreadyPrepared,
    WaitingLimits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrepareResult {
    Ready,
    Failed,
    Cancelled,
    NotSuitable,
}

impl ListSource {
    fn label(self) -> &'static str {
        match self {
            ListSource::Ahead => "in anticipo",
            ListSource::FromPlay => "da Riproduci",
        }
    }
}

impl RiproduciState {
    fn label(self) -> &'static str {
        match self {
            RiproduciState::AlreadyArrived => "versioni già arrivate",
            RiproduciState::InArrival => "versioni in arrivo",
            RiproduciState::ToAsk => "versioni da chiedere",
        }
    }
}

impl ServerReady {
    fn label(self) -> &'static str {
        match self {
            ServerReady::Yes => "sì",
            ServerReady::No => "no",
            ServerReady::Unknown => "non detto",
        }
    }
}

impl AddressClass {
    fn label(self) -> &'static str {
        match self {
            AddressClass::Playback => "riproduzione AIOStreams",
            AddressClass::Proxy => "proxy AIOStreams",
            AddressClass::Server => "server",
            AddressClass::External => "esterno",
            AddressClass::Other => "altro",
        }
    }
}

impl NotPreparedReason {
    fn label(self) -> &'static str {
        match self {
            NotPreparedReason::NoVersion => "nessuna versione",
            NotPreparedReason::RememberedMissing => "quella ricordata non c'è",
            NotPreparedReason::NotReady => "non segnata pronta",
            NotPreparedReason::AlreadyPrepared => "già chiesta poco fa",
            NotPreparedReason::WaitingLimits => "in attesa (pausa iniziale o limiti)",
        }
    }
}

impl PrepareResult {
    fn label(self) -> &'static str {
        match self {
            PrepareResult::Ready => "pronta",
            PrepareResult::Failed => "fallita",
            PrepareResult::Cancelled => "annullata",
            PrepareResult::NotSuitable => "indirizzo non adatto",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PrepState {
    InProgress,
    Ready,
    Failed,
    Cancelled,
    NotSuitable,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ChoiceValue {
    version: u32,
    ready: ServerReady,
    marked: bool,
    address: AddressClass,
}

struct ItemEntry {
    number: u32,
    started: Instant,
    list_asked_at: Option<Instant>,
    last_choice: Option<ChoiceValue>,
    last_not_prepared: Option<NotPreparedReason>,
    prep: HashMap<u32, PrepState>,
    prep_started_this_opening: bool,
}

impl ItemEntry {
    fn new(number: u32, started: Instant) -> Self {
        Self {
            number,
            started,
            list_asked_at: None,
            last_choice: None,
            last_not_prepared: None,
            prep: HashMap::new(),
            prep_started_this_opening: false,
        }
    }
}

struct PendingPrep {
    item_id: String,
    version: u32,
    number: u32,
    item_started: Instant,
    started: Instant,
}

struct ActiveVideo {
    number: u32,
    item_started: Instant,
    started: Instant,
    opened: bool,
    first_picture: bool,
    errored: bool,
}

struct State {
    next_number: u32,
    items: HashMap<String, ItemEntry>,
    pending: HashMap<u64, PendingPrep>,
    active_video: Option<ActiveVideo>,
    current_sheet: Option<String>,
}

impl State {
    fn new() -> Self {
        Self {
            next_number: 0,
            items: HashMap::new(),
            pending: HashMap::new(),
            active_video: None,
            current_sheet: None,
        }
    }

    fn item_mut(&mut self, id: &str, now: Instant) -> &mut ItemEntry {
        if !self.items.contains_key(id) {
            self.next_number += 1;
            let number = self.next_number;
            self.items.insert(id.to_string(), ItemEntry::new(number, now));
        }
        self.items.get_mut(id).expect("just inserted")
    }

    fn start_sheet(&mut self, id: &str, now: Instant) -> (u32, Instant) {
        self.next_number += 1;
        let number = self.next_number;
        let previous = self.items.remove(id);
        let mut entry = ItemEntry::new(number, now);
        if let Some(previous) = previous {
            entry.prep = previous.prep;
        }
        self.items.insert(id.to_string(), entry);
        self.current_sheet = Some(id.to_string());
        (number, now)
    }
}

struct TimingInner {
    tx: Sender<String>,
    state: Mutex<State>,
}

/// Recorder for the steps from opening a title sheet to the first video picture.
pub struct StartTiming {
    inner: Option<TimingInner>,
}

impl StartTiming {
    /// A recorder that does nothing: every call returns at once and allocates nothing.
    pub fn off() -> Self {
        Self { inner: None }
    }

    /// Writes the timing log to `path` from a single background writer thread.
    pub fn to_file(path: impl AsRef<Path>, prepare_ahead: bool) -> Self {
        let path = path.as_ref().to_path_buf();
        let header = format!(
            "--- StreamFast {}, preparazione {} ---",
            env!("CARGO_PKG_VERSION"),
            if prepare_ahead { "accesa" } else { "spenta" }
        );
        let (tx, rx) = mpsc::channel::<String>();
        thread::spawn(move || {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let over = std::fs::metadata(&path)
                .map(|m| m.len() > MAX_FILE_BYTES)
                .unwrap_or(false);
            let file = if over {
                OpenOptions::new().write(true).truncate(true).open(&path)
            } else {
                OpenOptions::new().create(true).append(true).open(&path)
            };
            let Ok(mut file) = file else {
                for _ in rx.iter() {}
                return;
            };
            let _ = writeln!(file, "{header}");
            let _ = file.flush();
            for line in rx.iter() {
                let _ = writeln!(file, "{line}");
                let _ = file.flush();
            }
        });
        Self {
            inner: Some(TimingInner {
                tx,
                state: Mutex::new(State::new()),
            }),
        }
    }

    pub fn is_off(&self) -> bool {
        self.inner.is_none()
    }

    fn emit(&self, inner: &TimingInner, number: u32, started: Instant, now: Instant, text: &str) {
        let ms = now.saturating_duration_since(started).as_millis();
        let _ = inner.tx.send(format!("[{number}] +{ms} ms  {text}"));
    }

    /// A sheet was opened: new number and start, replacing any previous session of the item.
    pub fn sheet_opened(&self, item_id: &str, now: Instant) {
        let Some(inner) = &self.inner else {
            return;
        };
        let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let (number, started) = st.start_sheet(item_id, now);
        self.emit(inner, number, started, now, "scheda aperta");
    }

    /// A series sheet was opened: the episode's clock starts when it becomes the target.
    pub fn series_sheet_opened(&self) {
        let Some(inner) = &self.inner else {
            return;
        };
        let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        st.current_sheet = None;
    }

    /// The prepared item of a series (an episode) became the target.
    pub fn target_became(&self, item_id: &str, now: Instant) {
        let Some(inner) = &self.inner else {
            return;
        };
        let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.current_sheet.as_deref() == Some(item_id) {
            return;
        }
        let (number, started) = st.start_sheet(item_id, now);
        self.emit(inner, number, started, now, "scheda aperta");
    }

    pub fn list_asked(&self, item_id: &str, source: ListSource, now: Instant) {
        let Some(inner) = &self.inner else {
            return;
        };
        let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let entry = st.item_mut(item_id, now);
        entry.list_asked_at = Some(now);
        let (number, started) = (entry.number, entry.started);
        let text = format!("versioni chieste ({})", source.label());
        self.emit(inner, number, started, now, &text);
    }

    pub fn list_arrived(&self, item_id: &str, count: usize, now: Instant) {
        let Some(inner) = &self.inner else {
            return;
        };
        let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let entry = st.item_mut(item_id, now);
        let waited = entry
            .list_asked_at
            .take()
            .map(|t| now.saturating_duration_since(t).as_millis())
            .unwrap_or(0);
        let (number, started) = (entry.number, entry.started);
        let text = format!("versioni arrivate: {count}, attesa {waited} ms");
        self.emit(inner, number, started, now, &text);
    }

    pub fn list_failed(&self, item_id: &str, now: Instant) {
        let Some(inner) = &self.inner else {
            return;
        };
        let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let entry = st.item_mut(item_id, now);
        let waited = entry
            .list_asked_at
            .take()
            .map(|t| now.saturating_duration_since(t).as_millis())
            .unwrap_or(0);
        let (number, started) = (entry.number, entry.started);
        let text = format!("versioni non arrivate: errore, attesa {waited} ms");
        self.emit(inner, number, started, now, &text);
    }

    pub fn riproduci_pressed(&self, item_id: &str, state: RiproduciState, now: Instant) {
        let Some(inner) = &self.inner else {
            return;
        };
        let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let entry = st.item_mut(item_id, now);
        let (number, started) = (entry.number, entry.started);
        let text = format!("Riproduci premuto: {}", state.label());
        self.emit(inner, number, started, now, &text);
    }

    pub fn prepare_choice(
        &self,
        item_id: &str,
        version: u32,
        ready: ServerReady,
        marked_in_title: bool,
        address: AddressClass,
        now: Instant,
    ) {
        let Some(inner) = &self.inner else {
            return;
        };
        let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let entry = st.item_mut(item_id, now);
        let value = ChoiceValue {
            version,
            ready,
            marked: marked_in_title,
            address,
        };
        if entry.last_choice == Some(value) {
            return;
        }
        entry.last_choice = Some(value);
        let (number, started) = (entry.number, entry.started);
        let text = format!(
            "da preparare: versione {version}, pronta per il server: {}, segnata nel titolo: {}, indirizzo: {}",
            ready.label(),
            yes_no(marked_in_title),
            address.label(),
        );
        self.emit(inner, number, started, now, &text);
    }

    pub fn not_prepared(&self, item_id: &str, reason: NotPreparedReason, now: Instant) {
        let Some(inner) = &self.inner else {
            return;
        };
        let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let entry = st.item_mut(item_id, now);
        if reason == NotPreparedReason::AlreadyPrepared && entry.prep_started_this_opening {
            return;
        }
        if entry.last_not_prepared == Some(reason) {
            return;
        }
        entry.last_not_prepared = Some(reason);
        let (number, started) = (entry.number, entry.started);
        let text = format!("non preparata: {}", reason.label());
        self.emit(inner, number, started, now, &text);
    }

    pub fn preparation_started(&self, item_id: &str, version: u32, prep_key: u64, now: Instant) {
        let Some(inner) = &self.inner else {
            return;
        };
        let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let entry = st.item_mut(item_id, now);
        entry.prep.insert(version, PrepState::InProgress);
        entry.prep_started_this_opening = true;
        let (number, started) = (entry.number, entry.started);
        st.pending.insert(
            prep_key,
            PendingPrep {
                item_id: item_id.to_string(),
                version,
                number,
                item_started: started,
                started: now,
            },
        );
        self.emit(inner, number, started, now, "preparazione iniziata");
    }

    pub fn preparation_finished(&self, prep_key: u64, result: PrepareResult, now: Instant) {
        let Some(inner) = &self.inner else {
            return;
        };
        let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(pending) = st.pending.remove(&prep_key) else {
            return;
        };
        let state = match result {
            PrepareResult::Ready => PrepState::Ready,
            PrepareResult::Failed => PrepState::Failed,
            PrepareResult::Cancelled => PrepState::Cancelled,
            PrepareResult::NotSuitable => PrepState::NotSuitable,
        };
        if let Some(entry) = st.items.get_mut(&pending.item_id) {
            entry.prep.insert(pending.version, state);
        }
        let duration = now.saturating_duration_since(pending.started).as_millis();
        let text = format!(
            "preparazione finita: {}, durata {duration} ms",
            result.label()
        );
        self.emit(
            inner,
            pending.number,
            pending.item_started,
            now,
            &text,
        );
    }

    pub fn video_started(
        &self,
        item_id: &str,
        version: u32,
        address: AddressClass,
        prepare_ahead: bool,
        resumed: bool,
        now: Instant,
    ) {
        let Some(inner) = &self.inner else {
            return;
        };
        let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let entry = st.item_mut(item_id, now);
        let prep_label = if !prepare_ahead {
            "spenta"
        } else {
            match entry.prep.get(&version) {
                Some(PrepState::Ready) => "sì",
                Some(PrepState::InProgress) => "in corso",
                _ => "no",
            }
        };
        let (number, started) = (entry.number, entry.started);
        let text = format!(
            "video avviato: versione {version}, indirizzo: {}, preparata: {prep_label}, ripresa da metà: {}",
            address.label(),
            yes_no(resumed),
        );
        self.emit(inner, number, started, now, &text);
        st.active_video = Some(ActiveVideo {
            number,
            item_started: started,
            started: now,
            opened: false,
            first_picture: false,
            errored: false,
        });
    }

    pub fn player_progress(&self, played: bool, first_picture: bool, error: bool, now: Instant) {
        let Some(inner) = &self.inner else {
            return;
        };
        let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(video) = st.active_video.as_mut() else {
            return;
        };
        if !video.opened && played {
            video.opened = true;
            let ms = now.saturating_duration_since(video.started).as_millis();
            let text = format!("file aperto dopo {ms} ms");
            self.emit(inner, video.number, video.item_started, now, &text);
        }
        if !video.first_picture && video.opened && first_picture {
            video.first_picture = true;
            let ms = now.saturating_duration_since(video.started).as_millis();
            let text = format!("prima immagine dopo {ms} ms");
            self.emit(inner, video.number, video.item_started, now, &text);
        }
        if !video.errored && error {
            video.errored = true;
            let ms = now.saturating_duration_since(video.started).as_millis();
            let text = format!("errore del player dopo {ms} ms");
            self.emit(inner, video.number, video.item_started, now, &text);
        }
    }

    pub fn player_left(&self, now: Instant) {
        let Some(inner) = &self.inner else {
            return;
        };
        let mut st = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(video) = st.active_video.take() else {
            return;
        };
        if !video.first_picture {
            let ms = now.saturating_duration_since(video.started).as_millis();
            let text = format!("chiuso prima della prima immagine dopo {ms} ms");
            self.emit(inner, video.number, video.item_started, now, &text);
        }
    }
}

fn yes_no(value: bool) -> &'static str {
    if value {
        "sì"
    } else {
        "no"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "streamfast_t20c2_{tag}_{}_{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn wait_for_content(path: &Path, needle: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let text = fs::read_to_string(path).unwrap_or_default();
            if text.contains(needle) {
                return text;
            }
            if Instant::now() >= deadline {
                panic!("timeout waiting for {needle:?} in {text:?}");
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn header(prepare_ahead: bool) -> String {
        format!(
            "--- StreamFast {}, preparazione {} ---",
            env!("CARGO_PKG_VERSION"),
            if prepare_ahead { "accesa" } else { "spenta" }
        )
    }

    #[test]
    fn full_sequence_lines_are_exact_with_invented_instants() {
        let dir = temp_dir("full");
        let path = dir.join("tempi.log");
        let t = StartTiming::to_file(&path, true);
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);

        t.sheet_opened("m1", at(0));
        t.list_asked("m1", ListSource::Ahead, at(100));
        t.list_arrived("m1", 24, at(3205));
        t.prepare_choice("m1", 1, ServerReady::Unknown, true, AddressClass::Playback, at(3300));
        t.preparation_started("m1", 1, 7, at(3300));
        t.preparation_finished(7, PrepareResult::Ready, at(4805));
        t.riproduci_pressed("m1", RiproduciState::AlreadyArrived, at(5000));
        t.video_started("m1", 1, AddressClass::Playback, true, false, at(5100));
        t.player_progress(true, false, false, at(6310));
        t.player_progress(true, true, false, at(6390));

        let content = wait_for_content(&path, "prima immagine dopo 1290 ms");
        let expected = format!(
            "{}\n\
             [1] +0 ms  scheda aperta\n\
             [1] +100 ms  versioni chieste (in anticipo)\n\
             [1] +3205 ms  versioni arrivate: 24, attesa 3105 ms\n\
             [1] +3300 ms  da preparare: versione 1, pronta per il server: non detto, segnata nel titolo: sì, indirizzo: riproduzione AIOStreams\n\
             [1] +3300 ms  preparazione iniziata\n\
             [1] +4805 ms  preparazione finita: pronta, durata 1505 ms\n\
             [1] +5000 ms  Riproduci premuto: versioni già arrivate\n\
             [1] +5100 ms  video avviato: versione 1, indirizzo: riproduzione AIOStreams, preparata: sì, ripresa da metà: no\n\
             [1] +6310 ms  file aperto dopo 1210 ms\n\
             [1] +6390 ms  prima immagine dopo 1290 ms\n",
            header(true)
        );
        assert_eq!(content, expected);
        drop(t);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_titles_interleaved_keep_their_numbers_and_clock() {
        let dir = temp_dir("interleaved");
        let path = dir.join("tempi.log");
        let t = StartTiming::to_file(&path, true);
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);

        t.sheet_opened("a", at(0));
        t.sheet_opened("b", at(10));
        t.list_asked("a", ListSource::Ahead, at(100));
        t.list_asked("b", ListSource::Ahead, at(110));
        t.list_arrived("a", 5, at(400));
        t.list_arrived("b", 7, at(610));

        let content = wait_for_content(&path, "versioni arrivate: 7, attesa 500 ms");
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(lines[0], header(true));
        assert_eq!(lines[1], "[1] +0 ms  scheda aperta");
        assert_eq!(lines[2], "[2] +0 ms  scheda aperta");
        assert_eq!(lines[3], "[1] +100 ms  versioni chieste (in anticipo)");
        assert_eq!(lines[4], "[2] +100 ms  versioni chieste (in anticipo)");
        assert_eq!(lines[5], "[1] +400 ms  versioni arrivate: 5, attesa 300 ms");
        assert_eq!(lines[6], "[2] +600 ms  versioni arrivate: 7, attesa 500 ms");
        drop(t);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reopening_restarts_clock_with_new_number_and_unknown_event_creates_item() {
        let dir = temp_dir("reopen");
        let path = dir.join("tempi.log");
        let t = StartTiming::to_file(&path, true);
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);

        t.sheet_opened("a", at(0));
        t.list_asked("a", ListSource::Ahead, at(100));
        t.sheet_opened("a", at(500));
        t.list_asked("a", ListSource::Ahead, at(650));
        t.riproduci_pressed("unknown", RiproduciState::ToAsk, at(700));

        let content = wait_for_content(&path, "Riproduci premuto: versioni da chiedere");
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(lines[0], header(true));
        assert_eq!(lines[1], "[1] +0 ms  scheda aperta");
        assert_eq!(lines[2], "[1] +100 ms  versioni chieste (in anticipo)");
        assert_eq!(lines[3], "[2] +0 ms  scheda aperta");
        assert_eq!(lines[4], "[2] +150 ms  versioni chieste (in anticipo)");
        assert_eq!(lines[5], "[3] +0 ms  Riproduci premuto: versioni da chiedere");
        drop(t);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_value_repeated_for_many_frames_gives_one_line_and_changes_once() {
        let dir = temp_dir("dedup");
        let path = dir.join("tempi.log");
        let t = StartTiming::to_file(&path, true);
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);

        t.sheet_opened("m", at(0));
        for i in 0..200 {
            t.not_prepared("m", NotPreparedReason::WaitingLimits, at(i));
            t.prepare_choice(
                "m",
                1,
                ServerReady::Yes,
                true,
                AddressClass::Playback,
                at(i),
            );
        }
        t.prepare_choice("m", 2, ServerReady::No, false, AddressClass::Proxy, at(300));
        t.not_prepared("m", NotPreparedReason::AlreadyPrepared, at(300));
        // A distinct last line tells when every earlier line has been written.
        t.list_asked("m", ListSource::Ahead, at(400));

        let content = wait_for_content(&path, "versioni chieste (in anticipo)");
        assert_eq!(content.matches("da preparare:").count(), 2);
        assert_eq!(content.matches("non preparata:").count(), 2);
        assert_eq!(
            content.matches("da preparare: versione 1, pronta per il server: sì, segnata nel titolo: sì, indirizzo: riproduzione AIOStreams").count(),
            1
        );
        assert_eq!(content.matches("non preparata: in attesa (pausa iniziale o limiti)").count(), 1);
        assert!(content.contains("da preparare: versione 2, pronta per il server: no, segnata nel titolo: no, indirizzo: proxy AIOStreams"));
        assert!(content.contains("non preparata: già chiesta poco fa"));
        drop(t);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_over_one_megabyte_is_emptied_before_the_header() {
        let dir = temp_dir("big");
        let path = dir.join("tempi.log");
        fs::write(&path, vec![b'x'; 1024 * 1024 + 1]).unwrap();

        let t = StartTiming::to_file(&path, false);
        t.sheet_opened("m", Instant::now());
        let content = wait_for_content(&path, "scheda aperta");
        assert!(content.starts_with(&format!("{}\n", header(false))));
        assert!(!content.contains('x'), "old content kept: {} bytes", content.len());
        assert_eq!(content.lines().count(), 2);
        drop(t);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unwritable_path_does_nothing_and_does_not_panic() {
        let dir = temp_dir("unwritable");
        let t = StartTiming::to_file(&dir, true);
        let now = Instant::now();
        t.sheet_opened("m", now);
        t.list_asked("m", ListSource::Ahead, now);
        t.list_arrived("m", 1, now);
        t.video_started("m", 1, AddressClass::Playback, true, false, now);
        t.player_progress(true, true, false, now);
        t.player_left(now);
        thread::sleep(Duration::from_millis(80));
        assert!(dir.is_dir());
        assert!(fs::read_dir(&dir).unwrap().next().is_none());
        drop(t);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn off_returns_at_once_and_creates_no_file() {
        let dir = temp_dir("off");
        let t = StartTiming::off();
        assert!(t.is_off());
        let now = Instant::now();
        t.sheet_opened("m", now);
        t.list_asked("m", ListSource::Ahead, now);
        t.list_arrived("m", 1, now);
        t.list_failed("m", now);
        t.prepare_choice("m", 1, ServerReady::Yes, true, AddressClass::Playback, now);
        t.not_prepared("m", NotPreparedReason::NoVersion, now);
        t.preparation_started("m", 1, 1, now);
        t.preparation_finished(1, PrepareResult::Ready, now);
        t.riproduci_pressed("m", RiproduciState::ToAsk, now);
        t.video_started("m", 1, AddressClass::Playback, true, false, now);
        t.player_progress(true, true, true, now);
        t.player_left(now);
        thread::sleep(Duration::from_millis(50));
        assert!(fs::read_dir(&dir).unwrap().next().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn all_other_texts_and_states_are_exact() {
        let dir = temp_dir("texts");
        let path = dir.join("tempi.log");
        let t = StartTiming::to_file(&path, false);
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);

        t.sheet_opened("x", at(0));
        t.list_asked("x", ListSource::FromPlay, at(10));
        t.list_failed("x", at(8013));
        for reason in [
            NotPreparedReason::NoVersion,
            NotPreparedReason::RememberedMissing,
            NotPreparedReason::NotReady,
            NotPreparedReason::AlreadyPrepared,
            NotPreparedReason::WaitingLimits,
        ] {
            t.not_prepared("x", reason, at(8100));
        }
        t.prepare_choice("x", 1, ServerReady::No, false, AddressClass::Proxy, at(8200));
        t.prepare_choice("x", 1, ServerReady::Yes, true, AddressClass::Server, at(8201));
        t.prepare_choice("x", 2, ServerReady::Yes, true, AddressClass::External, at(8202));
        t.prepare_choice("x", 3, ServerReady::Yes, true, AddressClass::Other, at(8203));
        t.preparation_started("x", 2, 20, at(8300));
        t.preparation_finished(20, PrepareResult::Failed, at(8400));
        t.preparation_started("x", 3, 21, at(8500));
        t.preparation_finished(21, PrepareResult::Cancelled, at(8600));
        t.preparation_started("x", 3, 22, at(8700));
        t.preparation_finished(22, PrepareResult::NotSuitable, at(8800));
        t.video_started("x", 2, AddressClass::Proxy, true, true, at(9000));
        t.player_progress(false, false, true, at(9050));
        t.player_left(at(9100));
        t.video_started("x", 3, AddressClass::Server, true, false, at(9200));
        t.player_progress(true, false, false, at(9300));
        t.player_left(at(9400));
        t.preparation_started("x", 4, 23, at(9500));
        t.video_started("x", 4, AddressClass::Playback, true, false, at(9600));

        let content = wait_for_content(&path, "video avviato: versione 4, indirizzo: riproduzione AIOStreams, preparata: in corso, ripresa da metà: no");
        let expected = format!(
            "{}\n\
             [1] +0 ms  scheda aperta\n\
             [1] +10 ms  versioni chieste (da Riproduci)\n\
             [1] +8013 ms  versioni non arrivate: errore, attesa 8003 ms\n\
             [1] +8100 ms  non preparata: nessuna versione\n\
             [1] +8100 ms  non preparata: quella ricordata non c'è\n\
             [1] +8100 ms  non preparata: non segnata pronta\n\
             [1] +8100 ms  non preparata: già chiesta poco fa\n\
             [1] +8100 ms  non preparata: in attesa (pausa iniziale o limiti)\n\
             [1] +8200 ms  da preparare: versione 1, pronta per il server: no, segnata nel titolo: no, indirizzo: proxy AIOStreams\n\
             [1] +8201 ms  da preparare: versione 1, pronta per il server: sì, segnata nel titolo: sì, indirizzo: server\n\
             [1] +8202 ms  da preparare: versione 2, pronta per il server: sì, segnata nel titolo: sì, indirizzo: esterno\n\
             [1] +8203 ms  da preparare: versione 3, pronta per il server: sì, segnata nel titolo: sì, indirizzo: altro\n\
             [1] +8300 ms  preparazione iniziata\n\
             [1] +8400 ms  preparazione finita: fallita, durata 100 ms\n\
             [1] +8500 ms  preparazione iniziata\n\
             [1] +8600 ms  preparazione finita: annullata, durata 100 ms\n\
             [1] +8700 ms  preparazione iniziata\n\
             [1] +8800 ms  preparazione finita: indirizzo non adatto, durata 100 ms\n\
             [1] +9000 ms  video avviato: versione 2, indirizzo: proxy AIOStreams, preparata: no, ripresa da metà: sì\n\
             [1] +9050 ms  errore del player dopo 50 ms\n\
             [1] +9100 ms  chiuso prima della prima immagine dopo 100 ms\n\
             [1] +9200 ms  video avviato: versione 3, indirizzo: server, preparata: no, ripresa da metà: no\n\
             [1] +9300 ms  file aperto dopo 100 ms\n\
             [1] +9400 ms  chiuso prima della prima immagine dopo 200 ms\n\
             [1] +9500 ms  preparazione iniziata\n\
             [1] +9600 ms  video avviato: versione 4, indirizzo: riproduzione AIOStreams, preparata: in corso, ripresa da metà: no\n",
            header(false)
        );
        assert_eq!(content, expected);
        drop(t);
        let _ = fs::remove_dir_all(&dir);
    }
}
