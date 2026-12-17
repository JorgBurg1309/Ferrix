//! ferrix-core for Ferrix for Android, through UniFFI (Kotlin bindings).
//! The app keeps one `Core`; it is thread-safe, as WebView asks about requests off the UI thread.
#![allow(
    // UniFFI passes arguments by value (owned Strings and Vecs from Kotlin).
    clippy::needless_pass_by_value,
    // Exported functions are called from Kotlin, which has no must_use.
    clippy::must_use_candidate,
    // Product names (UniFFI, WebView) in prose.
    clippy::doc_markdown,
    // Counts and limits from Kotlin are small.
    clippy::cast_possible_truncation
)]

use ferrix_core::blocker::{Blocker, FILTER_CACHE, SharedBlocker};
use ferrix_core::bookmark_html;
use ferrix_core::bookmarks::Bookmarks;
use ferrix_core::history::History;
use ferrix_core::omnibox::{self, Known};
use ferrix_core::storage::{Storage, flush_writes, now_ms};
use ferrix_core::url_util::{self, SearchEngine};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

uniffi::setup_scaffolding!();

#[cfg(all(target_os = "android", feature = "servo"))]
mod servo_android;

/// A history entry, bookmark or top site.
#[derive(uniffi::Record, Debug, Clone, PartialEq)]
pub struct Page {
    pub url: String,
    pub title: String,
    /// Last visit or bookmark creation (ms since 1970).
    pub time: i64,
    pub visits: u32,
}

/// An address bar suggestion row; `kind` is search, url, history or bookmark.
#[derive(uniffi::Record, Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub kind: String,
    pub title: String,
    pub url: String,
    pub target: String,
}

/// A search engine the settings offer.
#[derive(uniffi::Record, Debug, Clone, PartialEq)]
pub struct Engine {
    pub id: String,
    pub name: String,
}

/// An open (non-private) tab, saved so tabs come back after the app was closed. `guid` and
/// `last_used` (ms) make the list mergeable with other devices later.
#[derive(uniffi::Record, Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OpenTab {
    pub guid: String,
    pub url: String,
    pub title: String,
    /// Tab group name, empty when the tab is in no group.
    pub group: String,
    pub last_used: i64,
}

const TABS_FILE: &str = "tabs.json";

#[derive(uniffi::Object)]
pub struct Core {
    storage: Storage,
    history: Mutex<History>,
    bookmarks: Mutex<Bookmarks>,
    blocker: SharedBlocker,
}

fn engine(id: &str) -> SearchEngine {
    SearchEngine::from_id(id).unwrap_or_default()
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The URL to open for what was typed in the address bar (a search when it is no address).
#[uniffi::export]
pub fn resolve_input(input: String, engine_id: String) -> Option<String> {
    url_util::resolve_input(&input, engine(&engine_id))
}

/// Whether typed text may go to the search engine for suggestions: never an address.
#[uniffi::export]
pub fn wants_remote(typed: String) -> bool {
    omnibox::wants_remote(&typed)
}

/// Where the search engine's suggestions for `query` come from.
#[uniffi::export]
pub fn suggest_url(query: String, engine_id: String) -> String {
    engine(&engine_id).suggest_url(&query)
}

#[uniffi::export]
pub fn search_engines() -> Vec<Engine> {
    SearchEngine::ALL
        .iter()
        .map(|e| Engine {
            id: e.id().to_string(),
            name: e.name().to_string(),
        })
        .collect()
}

/// A new sync id, for a new tab.
#[uniffi::export]
pub fn new_guid() -> String {
    ferrix_core::storage::new_guid()
}

/// The phrases of a suggestions response.
#[uniffi::export]
pub fn parse_suggestions(body: Vec<u8>, query: String) -> Vec<String> {
    omnibox::parse_remote(&body, &query)
}

/// The site a URL belongs to (host without "www."), as Bead's per-site switch uses it.
#[uniffi::export]
pub fn site_key(url: String) -> Option<String> {
    url_util::site_key(&url)
}

#[uniffi::export]
impl Core {
    /// Opens the profile in `data_dir`; Bead's filter lists load on a background thread
    /// (compiled once, then read from a cache in `data_dir`).
    #[uniffi::constructor]
    pub fn new(data_dir: String, bead: bool, allowed_sites: Vec<String>) -> Arc<Self> {
        let dir = PathBuf::from(data_dir);
        let storage = Storage::on_disk(&dir);
        let blocker = Blocker::new(bead, &allowed_sites);
        blocker.load_bundled(dir.join(FILTER_CACHE), true);
        Arc::new(Core {
            history: Mutex::new(History::load(&storage)),
            bookmarks: Mutex::new(Bookmarks::load(&storage)),
            storage,
            blocker,
        })
    }

    /// Wait for pending writes (call when the app goes to the background).
    pub fn flush(&self) {
        flush_writes();
    }

    pub fn load_tabs(&self) -> Vec<OpenTab> {
        self.storage.load(TABS_FILE)
    }

    pub fn save_tabs(&self, tabs: Vec<OpenTab>) {
        if let Err(e) = self.storage.save(TABS_FILE, &tabs) {
            eprintln!("[tabs] save failed: {e}");
        }
    }

    // Bead

    pub fn bead_ready(&self) -> bool {
        self.blocker.ready()
    }

    pub fn set_bead(&self, private: bool, on: bool) {
        self.blocker.set_enabled(private, on);
    }

    pub fn allow_site(&self, private: bool, site: String, allow: bool) {
        self.blocker.allow_site(private, &site, allow);
    }

    pub fn site_allowed(&self, private: bool, site: String) -> bool {
        self.blocker.site_allowed(private, &site)
    }

    /// The page a tab shows now: its requests are checked against it.
    pub fn set_page(&self, tab: u64, url: String) {
        self.blocker.set_page(tab, &url);
    }

    pub fn forget_tab(&self, tab: u64) {
        self.blocker.forget_tab(tab);
    }

    /// Whether a request of a tab should be blocked; `kind` is an adblock request type
    /// (document, script, image, stylesheet, xmlhttprequest, other, ...).
    pub fn should_block(&self, private: bool, tab: u64, url: String, kind: String) -> bool {
        self.blocker.should_block(private, tab, &url, &kind)
    }

    pub fn blocked_count(&self, tab: u64) -> u32 {
        self.blocker.blocked_count(tab)
    }

    /// CSS hiding the page's ad elements, if Bead knows any.
    pub fn hiding_css(&self, private: bool, page: String) -> Option<String> {
        self.blocker.hiding_css(private, &page)
    }

    // History (private tabs do not call these)

    pub fn record_visit(&self, url: String, title: String) {
        let mut h = lock(&self.history);
        if h.record_visit(&url, &title, now_ms()) {
            h.save(&self.storage);
        }
    }

    pub fn set_title(&self, url: String, title: String) {
        let mut h = lock(&self.history);
        if h.set_title(&url, &title) {
            h.save(&self.storage);
        }
    }

    /// History matching every word of `query`, most recent first.
    pub fn history(&self, query: String, limit: u32) -> Vec<Page> {
        lock(&self.history)
            .search(&query, limit as usize)
            .into_iter()
            .map(|e| Page {
                url: e.url.clone(),
                title: e.title.clone(),
                time: e.last_visit,
                visits: e.visit_count,
            })
            .collect()
    }

    pub fn remove_history(&self, url: String) {
        let mut h = lock(&self.history);
        if h.remove(&[url]) > 0 {
            h.save(&self.storage);
        }
    }

    pub fn clear_history(&self) {
        let mut h = lock(&self.history);
        h.clear();
        h.save(&self.storage);
    }

    /// Most visited sites, for the new tab page's tiles.
    pub fn top_sites(&self, n: u32) -> Vec<Page> {
        lock(&self.history)
            .top_sites(n as usize, &[])
            .into_iter()
            .map(|t| Page {
                url: t.url,
                title: t.title,
                time: 0,
                visits: 0,
            })
            .collect()
    }

    // Bookmarks

    pub fn bookmarks(&self) -> Vec<Page> {
        lock(&self.bookmarks)
            .items()
            .iter()
            .map(|b| Page {
                url: b.url.clone(),
                title: b.title.clone(),
                time: b.created,
                visits: 0,
            })
            .collect()
    }

    pub fn is_bookmarked(&self, url: String) -> bool {
        lock(&self.bookmarks).is_bookmarked(&url)
    }

    pub fn add_bookmark(&self, title: String, url: String) {
        let mut b = lock(&self.bookmarks);
        b.add(&title, &url, None, now_ms());
        b.save(&self.storage);
    }

    pub fn remove_bookmark(&self, url: String) {
        let mut b = lock(&self.bookmarks);
        if b.remove_url(&url) {
            b.save(&self.storage);
        }
    }

    /// Adds the links of a bookmarks HTML file; returns how many were new.
    pub fn import_bookmarks(&self, html: String) -> u32 {
        let mut b = lock(&self.bookmarks);
        let n = b.import(&bookmark_html::parse(&html), now_ms());
        b.save(&self.storage);
        n as u32
    }

    /// All bookmarks as a bookmarks HTML file, as other browsers import it.
    pub fn export_bookmarks(&self) -> String {
        bookmark_html::export(lock(&self.bookmarks).items(), now_ms())
    }

    /// Address bar suggestions for `typed`: history and bookmarks, and the search
    /// engine's phrases in `remote` (fetched from `suggest_url`).
    pub fn suggest(
        &self,
        typed: String,
        remote: Vec<String>,
        engine_id: String,
    ) -> Vec<Suggestion> {
        let h = lock(&self.history);
        let b = lock(&self.bookmarks);
        let mut known: Vec<Known> = h
            .entries()
            .iter()
            .map(|e| Known {
                url: &e.url,
                title: &e.title,
                visits: e.visit_count,
                bookmarked: b.is_bookmarked(&e.url),
                favicon: None,
            })
            .collect();
        let in_history: std::collections::HashSet<&str> =
            h.entries().iter().map(|e| e.url.as_str()).collect();
        known.extend(
            b.items()
                .iter()
                .filter(|i| !in_history.contains(i.url.as_str()))
                .map(|i| Known {
                    url: &i.url,
                    title: &i.title,
                    visits: 0,
                    bookmarked: true,
                    favicon: None,
                }),
        );
        // No inline completion: on a phone the first row is tapped, not completed with Enter.
        omnibox::suggest(&typed, &known, &remote, engine(&engine_id), false)
            .rows
            .into_iter()
            .map(|s| Suggestion {
                kind: s.kind.id().to_string(),
                title: s.title,
                url: s.url,
                target: s.target,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_round_trip() {
        let dir = std::env::temp_dir().join(format!("ferrix-android-test-{}", std::process::id()));
        let core = Core::new(dir.to_string_lossy().into(), true, vec![]);
        core.record_visit("https://example.com/".into(), "Example".into());
        core.add_bookmark("Rust".into(), "https://rust-lang.org/".into());
        assert_eq!(core.history(String::new(), 10).len(), 1);
        assert!(core.is_bookmarked("https://rust-lang.org/".into()));
        let rows = core.suggest("exa".into(), vec![], "duckduckgo".into());
        assert!(rows.iter().any(|r| r.target == "https://example.com/"));
        let html = core.export_bookmarks();
        core.remove_bookmark("https://rust-lang.org/".into());
        assert_eq!(core.import_bookmarks(html), 1);
        assert_eq!(
            resolve_input("rust".into(), "google".into()).unwrap(),
            "https://www.google.com/search?q=rust"
        );
        let tab = OpenTab {
            guid: new_guid(),
            url: "https://example.com/".into(),
            title: "Example".into(),
            group: String::new(),
            last_used: 1,
        };
        core.save_tabs(vec![tab.clone()]);
        core.flush();
        assert_eq!(core.load_tabs(), vec![tab]);
        assert!(search_engines().iter().any(|e| e.id == "duckduckgo"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

// ---------------------------------------------------------------------------------------------
// Servo (experimental second engine). The functions exist in every build so the Kotlin API is
// the same; without the `servo` feature (and on the host) they do nothing and `servo_available`
// is false. All of them run on the app's main thread.

/// What a Servo tab shows, reported to the app when it changes.
#[allow(clippy::struct_excessive_bools, reason = "a plain record for Kotlin")]
#[derive(uniffi::Record, Debug, Clone, PartialEq)]
pub struct ServoState {
    pub url: String,
    pub title: String,
    /// Loading, when `loading_known` (load status events); other reports leave it as it was.
    pub loading: bool,
    pub loading_known: bool,
    pub can_back: bool,
    pub can_forward: bool,
    pub blocked: u32,
}

/// The app's side of Servo (implemented in Kotlin).
#[uniffi::export(callback_interface)]
pub trait ServoHost: Send + Sync {
    /// From any thread: Servo has work; call `servo_spin` on the main thread soon.
    fn wake(&self);
    fn changed(&self, tab: u64, state: ServoState);
    /// A text field got focus: show the soft keyboard for its type (text, password, number,
    /// email, url, tel, search…); empty: hide it.
    fn keyboard(&self, tab: u64, kind: String);
}

pub use servo_api::*;

/// The exported functions; without Servo their arguments go unused.
#[cfg_attr(not(all(target_os = "android", feature = "servo")), allow(unused_variables))]
mod servo_api {
    use super::{Arc, Core, ServoHost};
    #[cfg(all(target_os = "android", feature = "servo"))]
    use super::servo_android as s;

    /// Whether this build has Servo.
    #[uniffi::export]
    pub fn servo_available() -> bool {
        cfg!(all(target_os = "android", feature = "servo"))
    }

    #[uniffi::export]
    pub fn servo_init(host: Box<dyn ServoHost>, core: Arc<Core>) {
        #[cfg(all(target_os = "android", feature = "servo"))]
        s::init(Arc::from(host), core);
    }

    #[uniffi::export]
    pub fn servo_spin() {
        #[cfg(all(target_os = "android", feature = "servo"))]
        s::spin();
    }

    /// Shows `tab` in `window` (an `ANativeWindow*` from `ServoView.nativeWindow`, kept until `servo_close`).
    #[uniffi::export]
    pub fn servo_open(tab: u64, window: u64, width: u32, height: u32, scale: f32, url: String) -> bool {
        #[cfg(all(target_os = "android", feature = "servo"))]
        return s::open(tab, window, width, height, scale, &url);
        #[cfg(not(all(target_os = "android", feature = "servo")))]
        false
    }

    #[uniffi::export]
    pub fn servo_resize(tab: u64, width: u32, height: u32) {
        #[cfg(all(target_os = "android", feature = "servo"))]
        s::resize(tab, width, height);
    }

    #[uniffi::export]
    pub fn servo_close(tab: u64) {
        #[cfg(all(target_os = "android", feature = "servo"))]
        s::close(tab);
    }

    #[uniffi::export]
    pub fn servo_load(tab: u64, url: String) {
        #[cfg(all(target_os = "android", feature = "servo"))]
        s::load(tab, &url);
    }

    #[uniffi::export]
    pub fn servo_back(tab: u64) {
        #[cfg(all(target_os = "android", feature = "servo"))]
        s::back(tab);
    }

    #[uniffi::export]
    pub fn servo_forward(tab: u64) {
        #[cfg(all(target_os = "android", feature = "servo"))]
        s::forward(tab);
    }

    #[uniffi::export]
    pub fn servo_reload(tab: u64) {
        #[cfg(all(target_os = "android", feature = "servo"))]
        s::reload(tab);
    }

    /// A touch point in surface pixels; `kind` 0 down, 1 move, 2 up, 3 cancel.
    #[uniffi::export]
    pub fn servo_touch(tab: u64, kind: u8, id: i32, x: f32, y: f32) {
        #[cfg(all(target_os = "android", feature = "servo"))]
        s::touch(tab, kind, id, x, y);
    }

    #[uniffi::export]
    pub fn servo_text(tab: u64, text: String) {
        #[cfg(all(target_os = "android", feature = "servo"))]
        s::text(tab, &text);
    }

    /// A named key ("Backspace", "Enter", ...).
    #[uniffi::export]
    pub fn servo_key(tab: u64, name: String) {
        #[cfg(all(target_os = "android", feature = "servo"))]
        s::key(tab, &name);
    }
}

/// JNI for `app.ferrix.ServoView`: the `ANativeWindow*` of a `Surface` (UniFFI cannot pass Java
/// objects), and its release.
#[cfg(target_os = "android")]
mod jni_window {
    use std::ffi::c_void;

    #[link(name = "android")]
    unsafe extern "C" {
        fn ANativeWindow_fromSurface(env: *mut c_void, surface: *mut c_void) -> *mut c_void;
        fn ANativeWindow_release(window: *mut c_void);
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_app_ferrix_ServoView_nativeWindow(env: *mut c_void, _class: *mut c_void, surface: *mut c_void) -> i64 {
        // Safety: called by the JVM with a valid env and Surface.
        unsafe { ANativeWindow_fromSurface(env, surface) as i64 }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_app_ferrix_ServoView_releaseWindow(_env: *mut c_void, _class: *mut c_void, window: i64) {
        if window != 0 {
            // Safety: a window from nativeWindow, released once.
            unsafe { ANativeWindow_release(window as *mut c_void) }
        }
    }
}
