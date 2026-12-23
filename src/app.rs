// SPDX-License-Identifier: GPL-3.0-or-later
//! Application state and event handling: windows, tabs, profiles and the
//! routing of IPC messages / webview events.

use crate::automation;
use crate::download_hook::{self, DownloadEvent};
use crate::downloads::{self, DownloadState};
use crate::internal_pages;
use crate::ipc::{self, Msg};
use crate::profile::Profile;
use crate::session::Session;
use crate::settings::Theme;
use crate::storage::Storage;
use crate::tab_groups::{GroupId, TabGroup};
use crate::url_util::{self, NEW_TAB_URL, SearchEngine};
use crate::window::{BrowserWindow, FindState, Tab, TabId, js_call, step_zoom};
use serde_json::json;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use tao::dpi::LogicalSize;
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::platform::windows::WindowExtWindows;
use tao::window::{Fullscreen, WindowBuilder, WindowId};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;
use windows::Win32::Foundation::HWND;
use wry::WebViewExtWindows;
use wry::{
    NewWindowResponse, PageLoadEvent, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
};

const CHROME_HTML: &str = include_str!("../ui/shell.html");
const SHORTCUTS_JS: &str = include_str!("../ui/shortcuts.js");
const CONTENT_JS: &str = include_str!("../ui/content.js");
const FIND_JS: &str = include_str!("../ui/find.js");
const MENU_HTML: &str = include_str!("../ui/menu.html");
const MENU_W: f64 = 300.0;
const TAB_MENU_HTML: &str = include_str!("../ui/tabmenu.html");
const EXT_MENU_HTML: &str = include_str!("../ui/extmenu.html");
/// Runs in an extension's pop-up: its size, and which tab is "the active one" (each page is a
/// window of its own to the engine, so the pop-up would find itself).
const EXT_POPUP_JS: &str = include_str!("../ui/extpopup.js");
const TAB_MENU_W: f64 = 250.0;
const TAB_MENU_H: f64 = 360.0;
const PAGE_MENU_HTML: &str = include_str!("../ui/pagemenu.html");
const PAGE_MENU_W: f64 = 260.0;
/// Page menu body padding + border (top and bottom).
const PAGE_MENU_PAD: f64 = 14.0;
const GROUP_MENU_HTML: &str = include_str!("../ui/groupmenu.html");
const GROUP_MENU_W: f64 = 270.0;
const GROUP_MENU_H: f64 = 214.0;
const MENU_H: f64 = 500.0;
const HOVERCARD_HTML: &str = include_str!("../ui/hovercard.html");
const HOVERCARD_W: f64 = 280.0;
/// Space between the hover card's edge and its picture (ui/hovercard.html #thumb margin).
const HOVERCARD_INSET: f64 = 4.0;
/// Height of the hover card's text part, and of the picture (16:9 of the width).
const HOVERCARD_TEXT_H: f64 = 62.0;
const HOVERCARD_THUMB_H: f64 = 158.0;
const SITE_INFO_HTML: &str = include_str!("../ui/siteinfo.html");
const SITE_INFO_W: f64 = 320.0;
const SITE_INFO_H: f64 = 118.0;
const PERMISSION_HTML: &str = include_str!("../ui/permission.html");
const PERMISSION_W: f64 = 340.0;
const PERMISSION_H: f64 = 132.0;
const POPUPS_INFO_HTML: &str = include_str!("../ui/popups.html");
const DL_PANEL_HTML: &str = include_str!("../ui/dlpanel.html");
const DL_PANEL_W: f64 = 360.0;
/// Title, footer and padding of the downloads panel; each row adds `DL_PANEL_ROW_H`.
const DL_PANEL_H: f64 = 96.0;
const DL_PANEL_ROW_H: f64 = 56.0;
/// Downloads shown in the panel (newest first).
const DL_PANEL_MAX: usize = 5;
const POPUPS_INFO_W: f64 = 340.0;
/// Pop-ups panel without its list rows.
const POPUPS_INFO_H: f64 = 124.0;
/// The ad blocker row of the site info popup.
const SITE_INFO_BLOCKER_H: f64 = 58.0;
const OMNI_HTML: &str = include_str!("../ui/omnibox.html");
/// Suggestion row height and the dropdown's vertical padding (ui/omnibox.html).
const OMNI_ROW_H: f64 = 38.0;
const OMNI_PAD: f64 = 6.0;
const TAB_SEARCH_HTML: &str = include_str!("../ui/tabsearch.html");
const TAB_SEARCH_W: f64 = 480.0;
const TAB_SEARCH_H: f64 = 460.0;
/// Recently closed tabs offered by tab search.
const TAB_SEARCH_CLOSED_MAX: usize = 10;
/// Recently closed tabs listed in the menu, and the height each adds.
const MENU_CLOSED_MAX: usize = 5;
const MENU_CLOSED_ROW_H: f64 = 32.0;
/// Section header + separator above the recently closed rows.
const MENU_CLOSED_HEAD_H: f64 = 37.0;

/// A Servo page's request for a pop-up tab (nothing without Servo).
#[cfg(feature = "servo-engine")]
pub type OpenerRequest = servo::CreateNewWebViewRequest;
#[cfg(not(feature = "servo-engine"))]
pub type OpenerRequest = std::convert::Infallible;

/// Events posted from webview callbacks to the event loop.
#[derive(Debug)]
pub enum UserEvent {
    /// Device sync: something arrived or changed (`sync_service`).
    Sync(crate::sync_service::SyncEvent),
    ChromeIpc {
        window: WindowId,
        body: String,
    },
    PopupIpc {
        window: WindowId,
        body: String,
    },
    ContentIpc {
        tab: TabId,
        url: String,
        body: String,
    },
    /// Window `to`'s tab strip layout, with the pointer where a tab (or the group `group`) from
    /// window `from` was let go (`None`: it could not be measured; it goes to
    /// the end).
    TabDropLayout {
        from: WindowId,
        to: WindowId,
        tab: TabId,
        group: Option<GroupId>,
        layout: Option<crate::tab_drop::Layout>,
    },
    /// Memory saver: time to look for background tabs to suspend.
    MemoryTick,
    /// Memory saver: a suspend attempt finished.
    TabSuspended {
        tab: TabId,
        ok: bool,
    },
    /// A tab started/stopped playing sound or was (un)muted.
    Audio {
        tab: TabId,
        playing: bool,
        muted: bool,
    },
    /// Show the next waiting permission prompt of a window, if any.
    PermissionNext {
        window: WindowId,
    },
    /// A site asks for a permission (`kind`: WebView2's permission kind); answer with
    /// `wv2::finish_permission(id, ..)`.
    PermissionRequest {
        tab: TabId,
        id: u64,
        url: String,
        kind: i32,
    },
    /// Cookies and site data were cleared before closing the last window (or it took too
    /// long): close it now.
    ClearedOnExit {
        window: WindowId,
    },
    /// List the sites with cookies again (after deleting one).
    SiteDataRelist {
        window: WindowId,
        tab: TabId,
    },
    /// The sites with cookies, for a settings page.
    SiteDataList {
        tab: TabId,
        sites: Vec<crate::site_data::SiteEntry>,
    },
    /// Right-click in a page: show the page menu.
    PageMenu(crate::page_menu::Request),
    /// The engine listed the extensions for a ferrix://extensions tab (None: not supported).
    ExtensionsListed {
        tab: TabId,
        list: Option<Vec<crate::wv2::ExtensionInfo>>,
    },
    /// An extension was installed (or not) for a ferrix://extensions tab.
    ExtensionAdded {
        tab: TabId,
        path: PathBuf,
        result: Result<crate::wv2::ExtensionInfo, String>,
    },
    /// An extension was removed / turned on or off: list again.
    ExtensionChanged {
        tab: TabId,
        ok: bool,
    },
    /// Ferrix was started again: open what it was given.
    OtherInstance(crate::single_instance::Request),
    /// A page screenshot is ready (None: it failed).
    Screenshot {
        tab: TabId,
        png: Option<Vec<u8>>,
    },
    /// HTTPS-only mode stopped a navigation to http address `from`: load `to` instead.
    HttpsUpgrade {
        tab: TabId,
        from: String,
        to: String,
    },
    /// The search engine answered with suggestions for `text`.
    RemoteSuggestions {
        window: WindowId,
        text: String,
        phrases: Vec<String>,
    },
    /// Capture a tab's page for its hover card, if it is on screen.
    CaptureThumb {
        tab: TabId,
    },
    /// A picture of a tab's page was captured (`data:` URL), for its hover card.
    Thumbnail {
        tab: TabId,
        data: String,
    },
    /// A navigation failed (connection or certificate error): show the error page.
    NavError {
        tab: TabId,
        url: String,
        status: i32,
        /// False for statuses that downloads and stopped loads also report: the app
        /// looks again a moment later (see `nav_errors::needs_recheck`).
        checked: bool,
    },
    PageLoad {
        tab: TabId,
        started: bool,
        url: String,
    },
    TitleChanged {
        tab: TabId,
        title: String,
    },
    Navigating {
        tab: TabId,
        url: String,
    },
    NewWindowRequest {
        tab: TabId,
        url: String,
    },
    /// A page asked to close its window (`window.close()` in a pop-up).
    CloseRequest {
        tab: TabId,
    },
    /// An extension from the store is unpacked in its folder, or why not.
    StoreFetched {
        tab: TabId,
        id: String,
        result: Result<PathBuf, String>,
    },
    /// The answer to "Check for updates" for the settings page in `tab`.
    UpdateChecked {
        tab: TabId,
        result: Result<Option<crate::update::Update>, String>,
    },
    UpdateDownloaded {
        tab: TabId,
        result: Result<PathBuf, String>,
    },
    /// Windows checked who asked to export the passwords.
    PasswordsUnlocked {
        tab: TabId,
        result: Result<bool, String>,
    },
    /// A page went into or out of fullscreen (a video's button).
    PageFullscreen {
        tab: TabId,
        on: bool,
    },
    Download(DownloadEvent),
    Automation(automation::Command),
    /// Servo has work for the UI thread.
    #[cfg(feature = "servo-engine")]
    ServoWake,
    /// A Servo page asked for a new tab (pop-up); its request waits in the opener tab.
    #[cfg(feature = "servo-engine")]
    ServoNewWebView {
        tab: TabId,
    },
    /// A Servo page asked for a dialog or file picker (`servo_engine::answer_controls`).
    #[cfg(feature = "servo-engine")]
    ServoControl {
        tab: TabId,
    },
    /// A Servo tab asks for the document of a Ferrix page: answer with its first data
    /// (`servo_engine::answer_page`).
    #[cfg(feature = "servo-engine")]
    ServoPageRequest {
        tab: TabId,
        page: String,
        id: u64,
    },
    /// A Servo tab could not load `url` (`reason`: Servo's text): show Ferrix's error page.
    #[cfg(feature = "servo-engine")]
    ServoNetError {
        tab: TabId,
        url: String,
        reason: String,
    },
    /// The page's address or history changed (engines without per-event callbacks).
    #[cfg(feature = "servo-engine")]
    EngineChanged {
        tab: TabId,
    },
    /// The page has a (new) icon.
    #[cfg(feature = "servo-engine")]
    EngineFavicon {
        tab: TabId,
        data: String,
    },
    /// The engine stopped working for this tab.
    #[cfg(feature = "servo-engine")]
    EngineCrashed {
        tab: TabId,
        reason: String,
    },
    /// A link on one of Ferrix's own pages in a Servo tab leads to a web page: open it in the
    /// engine web pages use (the page itself did not navigate).
    #[cfg(feature = "servo-engine")]
    LeaveInternal {
        tab: TabId,
        url: String,
    },
    /// A Servo tab started one of Ferrix's own pages a while ago: fall back to WebView2 if the
    /// page has not reported `pageReady` (it did not start, or its bridge does not work).
    #[cfg(feature = "servo-engine")]
    InternalPageCheck {
        tab: TabId,
        url: String,
    },
    /// A browser shortcut pressed in a page the engine does not run our scripts in.
    #[cfg(feature = "servo-engine")]
    EngineShortcut {
        tab: TabId,
        name: String,
    },
    /// The user clicked into such a page.
    #[cfg(feature = "servo-engine")]
    EngineClicked {
        tab: TabId,
    },
}

/// A running download and where it lives.
#[derive(Debug, Clone, Copy)]
struct DownloadOp {
    private: bool,
    /// Id in the profile's download list.
    id: u64,
    /// Tab whose webview performs the download.
    tab: TabId,
}

pub struct App {
    proxy: EventLoopProxy<UserEvent>,
    /// The pop-up request the next content webview answers (it then loads nothing itself).
    new_window: Option<crate::wv2::NewWindow>,
    /// Servo failed on one of Ferrix's own pages this session: draw them with WebView2 from now on.
    servo_internal_failed: bool,
    /// Servo tabs showing one of Ferrix's own pages that has not reported `pageReady` yet.
    servo_page_pending: std::collections::HashSet<TabId>,
    /// While a Ferrix page's first data is collected for its document (`initial_page_data`): the
    /// tab and the messages `send_to_tab` would have sent it.
    page_capture: std::cell::RefCell<Option<(TabId, Vec<serde_json::Value>)>>,
    /// When a tab started loading a Ferrix page (ms since 1970), until it reports `pageDrawn`.
    page_started: HashMap<TabId, f64>,
    /// The session to restore once the first window's browser UI is ready (`startup`).
    pending_restore: Option<(WindowId, Vec<crate::session::SessionWindow>)>,
    pub windows: HashMap<WindowId, BrowserWindow>,
    profile: Profile,
    private_profile: Option<Profile>,
    /// Geometry for the next window built (session restore): bounds and maximized.
    next_geometry: Option<(Option<[f64; 4]>, bool)>,
    web_context: WebContext,
    /// Throwaway WebView2 folder for private windows (InPrivate on top), so a
    /// private session never touches the user's profile. Deleted at exit.
    private_context: Option<(WebContext, PathBuf)>,
    /// The shared engine environment of normal [0] and private [1] webviews.
    envs: [Option<ICoreWebView2Environment>; 2],
    /// Background deletions of private data folders (joined at exit).
    pending_cleanups: Vec<std::thread::JoinHandle<()>>,
    next_tab_id: TabId,
    next_group_id: GroupId,
    /// The window whose popup is the tab search (and the one where it closed last).
    tab_search_open: Option<WindowId>,
    /// The window whose downloads panel is open.
    dl_panel_open: Option<WindowId>,
    tab_search_closed: Option<WindowId>,
    /// Hosts whose invalid certificate the user accepted (this session).
    decisions: crate::nav_errors::SharedDecisions,
    /// Marker file: cookies and site data must be cleared (the last exit did not finish it).
    clear_marker: PathBuf,
    data_dir: PathBuf,
    /// The newer release "Check for updates" found.
    update: Option<crate::update::Update>,
    /// What became of the passwords imported before this start (shown in Settings).
    password_import: Option<String>,
    /// Clear cookies and site data as soon as a webview exists (see `clear_marker`).
    clear_at_start: bool,
    /// The ad and tracker blocker (shared with the webviews' request hooks).
    blocker: crate::blocker::SharedBlocker,
    /// Hosts that failed with a certificate error this session, with the error status.
    cert_bad: HashMap<(bool, String), i32>,
    /// Latest search suggestion request; older ones in flight give up.
    suggest_gen: std::sync::Arc<std::sync::atomic::AtomicU64>,
    token: String,
    /// Recently closed tabs (window privacy, url) for Ctrl+Shift+T.
    closed_tabs: crate::closed_tabs::ClosedTabs,
    /// Where downloads are saved (shared with the download hooks).
    download_dir: Rc<RefCell<PathBuf>>,
    /// Open normal windows changed since the session was last saved.
    session_dirty: bool,
    /// Live download operations by operation id.
    download_ops: HashMap<u64, DownloadOp>,
    /// Closed tabs whose (hidden) webview still hosts running downloads.
    parked: Vec<(WindowId, Tab)>,
    /// Window that most recently had focus.
    last_focused: Option<WindowId>,
    /// Device sync (normal profile only; None in a private-only start).
    sync: Option<crate::sync_service::SyncService>,
    /// The pairing QR code on screen: (SVG, text).
    sync_qr: Option<(String, String)>,
    /// User agent for web pages (engine default with our brand token).
    user_agent: Option<String>,
}

/// A fresh folder for one private session's WebView2 data.
fn new_private_data_dir() -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    std::env::temp_dir().join(format!(
        "Ferrix-private-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ))
}

/// WebView2 browser processes exit asynchronously; retry deletion for a few seconds.
fn remove_dir_with_retry(dir: &std::path::Path) {
    for _ in 0..30 {
        if !dir.exists() || std::fs::remove_dir_all(dir).is_ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    eprintln!("[private] could not delete {}", dir.display());
}

/// Remove private-data folders left behind by earlier runs that crashed.
pub fn cleanup_stale_private_dirs() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    let own = format!("Ferrix-private-{}-", std::process::id());
    for e in entries.flatten() {
        let p = e.path();
        let stale = p
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("Ferrix-private-") && !n.starts_with(&own));
        if stale {
            // Fails harmlessly if another running instance still uses it.
            let _ = std::fs::remove_dir_all(&p);
        }
    }
}

fn random_token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for i in 0..2u8 {
        let mut h = RandomState::new().build_hasher();
        h.write_u8(i);
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        h.write_u32(std::process::id());
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

/// Both URLs are on the same host.
fn same_host(a: &str, b: &str) -> bool {
    host_of(a).is_some_and(|h| host_of(b).as_deref() == Some(h.as_str()))
}

/// Host name of a URL.
fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
}

/// Initialization script for content webviews.
pub fn page_init_script(token: &str) -> String {
    SHORTCUTS_JS.replace("__RB_TOKEN__", token).replace(
        "/*@@EXTRA@@*/",
        &CONTENT_JS.replace("/*@@FIND@@*/", &crate::design_tokens::inline(FIND_JS)),
    )
}

/// How long one of Ferrix's own pages may take in Servo to report `pageReady` before it is
/// reloaded in WebView2.
#[cfg(feature = "servo-engine")]
const INTERNAL_PAGE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(6);

/// Initialization script for the browser-UI webview.
pub fn chrome_init_script(token: &str) -> String {
    SHORTCUTS_JS.replace("__RB_TOKEN__", token)
}

impl App {
    /// `private_only`: the session starts with a private window only (`--private`), so it must
    /// not write to the profile.
    pub fn new(proxy: EventLoopProxy<UserEvent>, data_dir: PathBuf, private_only: bool) -> App {
        let profile = Profile::load(Storage::on_disk(&data_dir));
        let download_dir = profile
            .settings
            .download_dir
            .as_ref()
            .map_or_else(downloads::default_download_dir, PathBuf::from);
        // Before the first webview: the engine must not have its password store open.
        let password_import = crate::password_import::apply(&data_dir);
        crate::update::clean(&data_dir);
        let web_context = WebContext::new(Some(data_dir.join("webview2")));
        let decisions: crate::nav_errors::SharedDecisions = Default::default();
        if let Ok(mut d) = decisions.lock() {
            d.https_only = [profile.settings.https_only; 2];
        }
        let blocker = crate::blocker::Blocker::new(
            profile.settings.block_ads,
            &profile.settings.adblock_allowed,
        );
        blocker.set_privacy_signals(false, profile.settings.privacy_signals);
        blocker.set_privacy_signals(true, profile.settings.privacy_signals);
        blocker.load_bundled(data_dir.join(crate::blocker::FILTER_CACHE), !private_only);
        blocker.load_stats(profile.storage.load(crate::blocker::STATS_FILE));
        let clear_marker = data_dir.join("clear-site-data.pending");
        let mut app = App {
            clear_at_start: clear_marker.exists(),
            servo_internal_failed: false,
            servo_page_pending: Default::default(),
            page_capture: std::cell::RefCell::default(),
            page_started: HashMap::new(),
            pending_restore: None,
            clear_marker,
            data_dir: data_dir.clone(),
            update: None,
            password_import,
            blocker,
            proxy,
            new_window: None,
            windows: HashMap::new(),
            profile,
            private_profile: None,
            next_geometry: None,
            web_context,
            private_context: None,
            envs: [None, None],
            pending_cleanups: Vec::new(),
            next_tab_id: 1,
            next_group_id: 0,
            tab_search_open: None,
            dl_panel_open: None,
            suggest_gen: Default::default(),
            decisions,
            cert_bad: HashMap::new(),
            tab_search_closed: None,
            token: random_token(),
            closed_tabs: Default::default(),
            download_dir: Rc::new(RefCell::new(download_dir)),
            download_ops: HashMap::new(),
            parked: Vec::new(),
            session_dirty: false,
            last_focused: None,
            user_agent: None,
            sync: None,
            sync_qr: None,
        };
        if !private_only {
            app.sync_start(&data_dir);
        }
        app
    }

    fn profile(&self, private: bool) -> &Profile {
        if private {
            self.private_profile.as_ref().unwrap_or(&self.profile)
        } else {
            &self.profile
        }
    }

    fn profile_mut(&mut self, private: bool) -> &mut Profile {
        if private {
            if self.private_profile.is_none() {
                self.private_profile = Some(Profile::private_from(&self.profile));
            }
            self.private_profile.as_mut().unwrap()
        } else {
            &mut self.profile
        }
    }

    /// A webview builder for normal or private webviews. All webviews of a kind share one engine
    /// environment: the first one creates it, the others reuse it (`remember_env`).
    fn builder<'a>(
        normal: &'a mut WebContext,
        private_ctx: &'a mut Option<(WebContext, PathBuf)>,
        envs: &[Option<ICoreWebView2Environment>; 2],
        private: bool,
    ) -> WebViewBuilder<'a> {
        let b = WebViewBuilder::new_with_web_context(Self::context(normal, private_ctx, private));
        match &envs[usize::from(private)] {
            Some(env) => b.with_environment(env.clone()),
            None => b,
        }
    }

    /// Keep the engine environment of the first webview of a kind for the next ones.
    fn remember_env(&mut self, private: bool, webview: &WebView) {
        let slot = &mut self.envs[usize::from(private)];
        if slot.is_none() {
            *slot = crate::wv2::environment(webview);
        }
    }

    /// The WebView2 context for normal or private webviews (created on first use).
    fn context<'a>(
        normal: &'a mut WebContext,
        private_ctx: &'a mut Option<(WebContext, PathBuf)>,
        private: bool,
    ) -> &'a mut WebContext {
        if private {
            &mut private_ctx
                .get_or_insert_with(|| {
                    let dir = new_private_data_dir();
                    (WebContext::new(Some(dir.clone())), dir)
                })
                .0
        } else {
            normal
        }
    }

    /// Delete the private WebView2 folder once no private window is left.
    /// `wait`: block until deleted (at exit) instead of deleting in the background.
    pub fn cleanup_private_data(&mut self, wait: bool) {
        if let Some((ctx, dir)) = self.private_context.take() {
            self.envs[1] = None;
            drop(ctx);
            if wait {
                remove_dir_with_retry(&dir);
            } else {
                self.pending_cleanups
                    .push(std::thread::spawn(move || remove_dir_with_retry(&dir)));
            }
        }
        if wait {
            for h in self.pending_cleanups.drain(..) {
                let _ = h.join();
            }
        }
    }

    fn is_private(&self, wid: WindowId) -> bool {
        self.windows.get(&wid).is_some_and(|w| w.private)
    }

    fn window_of_tab(&self, tab: TabId) -> Option<WindowId> {
        self.windows
            .iter()
            .find(|(_, w)| w.tabs.iter().any(|t| t.id == tab))
            .map(|(id, _)| *id)
    }

    fn homepage_real(&self, private: bool) -> String {
        url_util::internal_to_real(&self.profile(private).settings.homepage)
    }

    // ------------------------------------------------------------------
    // windows
    // ------------------------------------------------------------------

    /// Open a browser window with the given (real) URLs, or the homepage.
    pub fn open_window(
        &mut self,
        target: &EventLoopWindowTarget<UserEvent>,
        private: bool,
        urls: Vec<String>,
    ) -> Option<WindowId> {
        let wid = self.build_window(target, private, None)?;
        let urls = if urls.is_empty() {
            vec![self.homepage_real(private)]
        } else {
            urls
        };
        for (i, u) in urls.into_iter().enumerate() {
            self.create_tab(wid, &u, None, i == 0);
        }
        self.after_change(wid);
        Some(wid)
    }

    /// Create an empty browser window (chrome UI only, no tabs yet).
    /// `pos` = logical screen position of the outer window.
    fn build_window(
        &mut self,
        target: &EventLoopWindowTarget<UserEvent>,
        private: bool,
        pos: Option<(f64, f64)>,
    ) -> Option<WindowId> {
        if private {
            self.profile_mut(true);
        }
        let (bounds, maximized) = self.next_geometry.take().unwrap_or((None, false));
        let mut builder = WindowBuilder::new()
            .with_title(if private {
                "Ferrix (Private)"
            } else {
                "Ferrix"
            })
            .with_inner_size(LogicalSize::new(1280.0, 820.0))
            // The window icons are set by `frame::install` (exact sizes for the DPI).
            .with_min_inner_size(LogicalSize::new(480.0, 300.0));
        if let Some((x, y)) = pos {
            builder = builder.with_position(tao::dpi::LogicalPosition::new(x, y));
        }
        // Shown only once the custom frame is on (below): a window shown at once flashes a
        // standard title bar and the default frame color before the frame and Mica apply.
        builder = builder.with_visible(false);
        let window = builder
            .build(target)
            .map_err(|e| eprintln!("[app] window creation failed: {e}"))
            .ok()?;
        let wid = window.id();
        crate::perf::mark(crate::perf::Mark::Window);
        let dark = private || self.dark_for(private, &window);
        let mica = crate::frame::install(HWND(window.hwnd() as _), dark, private);
        if let Some([x, y, w, h]) = bounds {
            let sf = window.scale_factor();
            crate::frame::set_outer_bounds(
                HWND(window.hwnd() as _),
                (x * sf) as i32,
                (y * sf) as i32,
                (w * sf) as i32,
                (h * sf) as i32,
            );
        }
        if maximized {
            window.set_maximized(true);
        }
        window.set_visible(true);

        let proxy = self.proxy.clone();
        let theme = self.wry_theme();
        let chrome = Self::builder(
            &mut self.web_context,
            &mut self.private_context,
            &self.envs,
            private,
        )
        // Same for every webview: they share one engine environment (ferrix://extensions).
        .with_browser_extensions_enabled(true)
        .with_html(crate::internal_pages::compose(CHROME_HTML))
        .with_initialization_script(chrome_init_script(&self.token))
        .with_ipc_handler(move |req| {
            let _ = proxy.send_event(UserEvent::ChromeIpc {
                window: wid,
                body: req.into_body(),
            });
        })
        // The UI webview never navigates anywhere.
        .with_navigation_handler(|url| !(url.starts_with("http") || url.starts_with("file")))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_hotkeys_zoom(false)
        .with_incognito(private)
        .with_theme(theme)
        // Transparent so the Mica backdrop shows through the command bar and tab shelf.
        .with_transparent(mica)
        .with_background_color(if mica {
            (0, 0, 0, 0)
        } else {
            let (r, g, b) = crate::window::backdrop_rgb(dark, private);
            (r, g, b, 255)
        })
        .build_as_child(&window)
        .map_err(|e| eprintln!("[app] chrome webview failed: {e}"))
        .ok()?;
        self.remember_env(private, &chrome);
        if self.user_agent.is_none() {
            self.user_agent = crate::wv2::default_user_agent(&chrome)
                .map(|ua| crate::wv2::branded_user_agent(&ua));
        }

        if self.clear_at_start && !private {
            // The last exit did not finish clearing cookies and site data.
            self.clear_at_start = false;
            let marker = self.clear_marker.clone();
            crate::wv2::clear_all_site_data(&chrome, move || {
                let _ = std::fs::remove_file(marker);
            });
        }
        let bw = BrowserWindow {
            window,
            chrome,
            tabs: Default::default(),
            private,
            fullscreen: false,
            page_fullscreen: None,
            before_fullscreen: None,
            find: FindState::default(),
            chrome_ready: false,
            pending_tabs: Vec::new(),
            show_bookmarks_bar: self.profile(private).settings.show_bookmarks_bar,
            bookmarks_bar_laid_out: Default::default(),
            pending_chrome_js: Vec::new(),
            popup: None,
            popup_closed_at: None,
            vertical_tabs: self.profile(private).settings.vertical_tabs,
            mica,
            groups: Vec::new(),
            hovercard: None,
            hovercard_tab: None,
            omni: None,
            omni_rows: Vec::new(),
            omni_query: None,
            omni_remote: (String::new(), Vec::new()),
            ntp_query: None,
            page_menu: None,
            perm_queue: Default::default(),
            clearing_site_data: false,
            perm_open: None,
        };
        bw.layout();
        self.windows.insert(wid, bw);
        self.last_focused = Some(wid);
        Some(wid)
    }

    /// Another window (same kind, normal or private) whose tab shelf/sidebar is under
    /// the logical screen point; with the point in that window's client coordinates.
    fn tab_drop_target(&self, from: WindowId, x: f64, y: f64) -> Option<(WindowId, f64, f64)> {
        let private = self.windows.get(&from)?.private;
        self.windows
            .iter()
            .filter(|(id, w)| **id != from && w.private == private && !w.fullscreen)
            .filter(|(_, w)| w.window.is_visible() && !w.window.is_minimized())
            .find_map(|(id, w)| {
                let sf = w.window.scale_factor();
                let origin = w.window.inner_position().ok()?.to_logical::<f64>(sf);
                let size = w.window.inner_size().to_logical::<f64>(sf);
                let (cx, cy) = (x - origin.x, y - origin.y);
                crate::window::in_tab_drop_zone(
                    cx,
                    cy,
                    size.width,
                    size.height,
                    w.top_inset(),
                    w.vertical_tabs,
                )
                .then_some((*id, cx, cy))
            })
    }

    /// A tab (or the group `group`) was dragged out of its strip and released at
    /// logical screen (`x`, `y`): move it into the window under the pointer, or into a new
    /// window there.
    fn drop_tab_outside(
        &mut self,
        target: &EventLoopWindowTarget<UserEvent>,
        wid: WindowId,
        (id, group): (TabId, Option<GroupId>),
        x: f64,
        y: f64,
    ) {
        if let Some((dst, cx, cy)) = self.tab_drop_target(wid, x, y) {
            // Ask the target's tab strip for its layout with the pointer there; the drop is
            // decided from it (`tab_drop`) when it comes back as `UserEvent::TabDropLayout`.
            let proxy = self.proxy.clone();
            let js = format!("JSON.stringify(rb.dragLayout({cx},{cy}))");
            let _ = self.windows[&dst]
                .chrome
                .evaluate_script_with_callback(&js, move |r| {
                    // The result is the JSON text of a JSON string.
                    let layout = serde_json::from_str::<String>(&r)
                        .ok()
                        .and_then(|s| serde_json::from_str(&s).ok());
                    let _ = proxy.send_event(UserEvent::TabDropLayout {
                        from: wid,
                        to: dst,
                        tab: id,
                        group,
                        layout,
                    });
                });
        } else if let Some(gid) = group {
            let ids = self.group_tabs(wid, gid);
            // As with a window's only tab: a group that is the whole window stays.
            if ids.is_empty() || self.windows[&wid].tabs.len() == ids.len() {
                return;
            }
            let g = self.windows[&wid].groups.iter().find(|g| g.id == gid).cloned();
            let active = self.windows[&wid].active_tab().map(|t| t.id);
            if let (Some(g), Some(to)) = (g, self.detach_tab(target, wid, ids[0], x, y)) {
                self.move_group_to_window(wid, to, g, &ids, 0, active);
            }
        } else {
            self.detach_tab(target, wid, id, x, y);
        }
    }

    fn group_tabs(&self, wid: WindowId, gid: GroupId) -> Vec<TabId> {
        self.windows.get(&wid).map_or_else(Vec::new, |w| {
            w.tabs
                .iter()
                .filter(|t| t.group == Some(gid))
                .map(|t| t.id)
                .collect()
        })
    }

    /// Move a group with its tabs `ids` to `index` in another window, where it is open. Tabs
    /// already there stay. `active`: the source window's active tab before the move; shown in
    /// the new window if it is one of the group's, else the group's first tab is.
    fn move_group_to_window(
        &mut self,
        from: WindowId,
        to: WindowId,
        mut group: crate::tab_groups::TabGroup,
        ids: &[TabId],
        index: usize,
        active: Option<TabId>,
    ) {
        for (k, id) in ids.iter().enumerate() {
            self.move_tab_to_window(from, to, *id, index + k, None);
        }
        let Some(w) = self.windows.get_mut(&to) else {
            return;
        };
        for t in w.tabs.iter_mut().filter(|t| ids.contains(&t.id)) {
            t.group = Some(group.id);
        }
        group.collapsed = false;
        w.groups.push(group);
        let show = active.filter(|a| ids.contains(a)).unwrap_or(ids[0]);
        if let Some(i) = w.tab_index(show) {
            self.activate_index(to, i);
        }
    }

    /// Move a tab (live webview) from one window into another at `index`. It leaves its
    /// group; in the target window it joins a group only by `tab_groups::drop_group` (dropped
    /// inside that group's range, or at its edge where the target strip showed `group`).
    fn move_tab_to_window(
        &mut self,
        from: WindowId,
        to: WindowId,
        id: TabId,
        index: usize,
        group: Option<GroupId>,
    ) {
        if from == to || !self.windows.contains_key(&to) {
            return;
        }
        let Some(w) = self.windows.get_mut(&from) else {
            return;
        };
        let Some(idx) = w.tab_index(id) else {
            return;
        };
        let was_active = idx == w.tabs.active_index();
        let Some(mut tab) = w.tabs.remove(idx) else {
            return;
        };
        tab.group = None;
        let source_empty = w.tabs.is_empty();
        let dw = self.windows.get_mut(&to).expect("checked above");
        tab.engine.reparent(dw.window.hwnd());
        let pinned = tab.pinned;
        let index = if pinned {
            index.min(dw.pinned_count())
        } else {
            index.clamp(dw.pinned_count(), dw.tabs.len())
        };
        if !pinned {
            tab.group = crate::tab_groups::drop_group(&dw.group_seq(), index, group);
            if let Some(g) = tab.group.and_then(|g| dw.group_mut(g)) {
                g.collapsed = false;
            }
        }
        dw.tabs.insert(index, tab);
        dw.layout();
        self.activate_index(to, index);
        if let Some(dw) = self.windows.get(&to) {
            dw.window.set_focus();
        }
        if source_empty {
            self.close_window(from);
        } else if was_active {
            let a = self.windows[&from].tabs.active_index();
            self.activate_index(from, a);
        } else {
            self.after_change(from);
        }
        self.session_dirty = true;
    }

    /// Move a tab (with its live webview, history and zoom) into a new window
    /// placed under the cursor at logical screen position (`x`, `y`).
    fn detach_tab(
        &mut self,
        target: &EventLoopWindowTarget<UserEvent>,
        wid: WindowId,
        id: TabId,
        x: f64,
        y: f64,
    ) -> Option<WindowId> {
        let w = self.windows.get_mut(&wid)?;
        if w.tabs.len() < 2 || w.fullscreen {
            return None;
        }
        let private = w.private;
        let idx = w.tab_index(id)?;
        let was_active = idx == w.tabs.active_index();
        let mut tab = w.tabs.remove(idx)?;
        let old_group = tab.group.take();
        if was_active {
            let a = w.tabs.active_index();
            self.activate_index(wid, a);
        } else {
            self.after_change(wid);
        }
        // Put the new window's tab strip roughly under the cursor.
        let Some(nid) = self.build_window(target, private, Some((x - 120.0, y - 18.0))) else {
            // Could not create a window: put the tab back where it was.
            if let Some(w) = self.windows.get_mut(&wid) {
                tab.group = old_group;
                w.tabs.insert(idx, tab);
                w.sync_visibility();
            }
            self.after_change(wid);
            return None;
        };
        let nw = self.windows.get_mut(&nid).expect("window just built");
        tab.engine.reparent(nw.window.hwnd());
        nw.tabs.insert(0, tab);
        nw.layout();
        self.activate_index(nid, 0);
        self.session_dirty = true;
        Some(nid)
    }

    pub fn close_window(&mut self, wid: WindowId) {
        let Some(private) = self.windows.get(&wid).map(|w| w.private) else {
            return;
        };
        let last_normal = !private && self.windows.values().filter(|w| !w.private).count() == 1;
        if last_normal && self.profile.settings.clear_on_exit {
            let w = self.windows.get_mut(&wid).expect("checked above");
            if w.clearing_site_data {
                if w.window.is_visible() {
                    return; // already on its way out
                }
            } else {
                // Clear cookies and site data first; the window closes when that is done
                // (or after 5 s). The marker makes the next start finish it if we die now.
                w.clearing_site_data = true;
                w.window.set_visible(false);
                let _ = std::fs::write(&self.clear_marker, b"");
                let p1 = self.proxy.clone();
                crate::wv2::clear_all_site_data(&w.chrome, move || {
                    let _ = p1.send_event(UserEvent::ClearedOnExit { window: wid });
                });
                let p2 = self.proxy.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    let _ = p2.send_event(UserEvent::ClearedOnExit { window: wid });
                });
                return;
            }
        }
        if !private {
            if self.windows.values().filter(|w| !w.private).count() == 1 {
                // Last normal window: remember its tabs for the next start.
                self.snapshot_session().save(&self.profile.storage);
                self.session_dirty = false;
            } else {
                self.session_dirty = true;
            }
        }
        let Some(mut w) = self.windows.remove(&wid) else {
            return;
        };
        // Webviews with running downloads move (hidden) to another window so the
        // downloads survive; without another window they are interrupted.
        let mut keep: Vec<Tab> = Vec::new();
        let mut index = 0;
        while let Some(t) = w.tabs.remove(0) {
            if t.has_document {
                self.closed_tabs.push(
                    w.private,
                    &t.url,
                    &t.display_title(),
                    t.favicon.clone(),
                    index,
                    crate::storage::now_ms(),
                );
            }
            index += 1;
            if self.download_ops.values().any(|o| o.tab == t.id) {
                keep.push(t);
            }
        }
        let (mine, others): (Vec<_>, Vec<_>) = std::mem::take(&mut self.parked)
            .into_iter()
            .partition(|(pw, _)| *pw == wid);
        self.parked = others;
        keep.extend(mine.into_iter().map(|(_, t)| t));
        if let Some((hid, host)) = self.windows.iter().next() {
            let hwnd = host.window.hwnd();
            for t in keep {
                t.engine.reparent(hwnd);
                t.engine.set_visible(false);
                self.parked.push((*hid, t));
            }
        } else {
            drop(keep);
        }
        drop(w);
        if !self.windows.values().any(|w| w.private) {
            // Last private window closed: discard everything from the private session.
            self.private_profile = None;
            self.closed_tabs.clear(true);
            self.cleanup_private_data(false);
        }
    }

    fn menu_state(&self, wid: WindowId) -> serde_json::Value {
        let w = &self.windows[&wid];
        json!({
            "dark": self.is_dark(wid),
            "private": w.private,
            "zoom": w.active_tab().map_or(1.0, |t| t.zoom),
            "bookmarksBar": w.show_bookmarks_bar,
            "verticalTabs": w.vertical_tabs,
            "theme": self.profile.settings.theme.id(),
            "closed": self.closed_json(w.private, MENU_CLOSED_MAX),
            // Items the active tab's engine cannot do are greyed out with this reason.
            "unsupported": w.active_tab().map(|t| {
                let caps = t.engine.caps();
                ["devtools", "print", "savePage", "viewSource", "pictureInPicture"]
                    .into_iter()
                    .filter(|a| !crate::engine::action_supported(a, &caps))
                    .collect::<Vec<_>>()
            }),
            "unsupportedReason": w.active_tab()
                .and_then(|t| crate::engine::unsupported_reason(t.engine.kind(), false)),
        })
    }

    /// Toggle the ⋮ menu. `x`,`y`: bottom-right corner of the menu button (logical px).
    fn toggle_menu(&mut self, wid: WindowId, x: f64, y: f64) {
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        if w.popup.is_some() {
            self.close_menu(wid);
            return;
        }
        // The click on ⋮ blurred (and closed) the open menu just before this message.
        if w.popup_closed_at
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(300))
        {
            return;
        }
        let closed = self.closed_tabs.recent(w.private, MENU_CLOSED_MAX).len();
        let menu_h = MENU_H
            + if closed > 0 {
                MENU_CLOSED_HEAD_H + closed as f64 * MENU_CLOSED_ROW_H
            } else {
                0.0
            };
        let html = crate::internal_pages::compose(MENU_HTML)
            .replace("__STATE__", &self.menu_state(wid).to_string());
        self.open_popup(wid, html, x, y, MENU_W, menu_h, true);
    }

    /// Show a popup (menu) webview at client position (`x`, `y`); `anchor_right`: `x`
    /// is the popup's right edge instead of its left edge. Kept inside the window.
    #[allow(clippy::too_many_arguments)]
    fn open_popup(
        &mut self,
        wid: WindowId,
        html: String,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        anchor_right: bool,
    ) {
        self.open_popup_page(wid, Ok(html), x, y, width, height, anchor_right);
    }

    /// `open_popup` with a document of Ferrix (`Ok`), or a page of an extension: its address and a
    /// script to run in it. An extension's page can only tell its size.
    #[allow(clippy::too_many_arguments)]
    fn open_popup_page(
        &mut self,
        wid: WindowId,
        page: Result<String, (String, String)>,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        anchor_right: bool,
    ) {
        self.hide_hovercard(wid);
        self.hide_omni(wid);
        if self.dl_panel_open == Some(wid) {
            self.dl_panel_open = None;
        }
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        let private = w.private;
        let size = w
            .window
            .inner_size()
            .to_logical::<f64>(w.window.scale_factor());
        let x0 = if anchor_right { x - width } else { x };
        let left = x0.clamp(0.0, (size.width - width).max(0.0));
        let top = y.min((size.height - height).max(0.0)).max(0.0);
        let theme = self.wry_theme();
        let proxy = self.proxy.clone();
        let background = self.popup_background(wid);
        let (owner, sf) = (w.hwnd(), w.window.scale_factor());
        let (web_context, private_context, envs) =
            (&mut self.web_context, &mut self.private_context, &self.envs);
        let popup = crate::float::Floating::new(owner, true, |host| {
            let ours = page.is_ok();
            let links = proxy.clone();
            let builder = Self::builder(web_context, private_context, envs, private)
                // Same for every webview: they share one engine environment (ferrix://extensions).
                .with_browser_extensions_enabled(true);
            match page {
                Ok(html) => builder.with_html(crate::float::mark_document(&html)),
                Err((url, js)) => builder.with_url(url).with_initialization_script(js),
            }
                .with_ipc_handler(move |req| {
                    let body = req.into_body();
                    if ours || matches!(Msg::parse(&body), Some((Msg::PopupSize { .. }, _))) {
                        let _ = proxy.send_event(UserEvent::PopupIpc { window: wid, body });
                    }
                })
                .with_navigation_handler(|url| {
                    !(url.starts_with("http") || url.starts_with("file"))
                })
                .with_new_window_req_handler(move |url, _| {
                    // A link in an extension's pop-up opens in a tab.
                    if !ours && url.starts_with("http") {
                        let body = json!({"cmd": "openUrl", "url": url, "newTab": true}).to_string();
                        let _ = links.send_event(UserEvent::ChromeIpc { window: wid, body });
                    }
                    NewWindowResponse::Deny
                })
                .with_browser_accelerator_keys(false)
                .with_default_context_menus(false)
                .with_hotkeys_zoom(false)
                .with_incognito(private)
                .with_theme(theme)
                // Opaque, in its own window: Windows draws the corners and the shadow (float.rs).
                .with_background_color(background)
                .with_focused(true)
                .build_as_child(host)
        });
        match popup {
            Ok(p) => {
                p.place(sf, left, top, width, height);
                p.set_visible(true);
                if let Some(w) = self.windows.get_mut(&wid) {
                    w.popup = Some(p);
                }
                if self.tab_search_open == Some(wid) {
                    self.tab_search_open = None;
                }
            }
            Err(e) => eprintln!("[menu] popup failed: {e}"),
        }
    }

    /// Resize the open popup to `h` (CSS px), keeping it inside the window; it scrolls when the
    /// window is too short.
    fn fit_popup_height(&mut self, wid: WindowId, h: f64) {
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        let Some(p) = w.popup.as_ref() else {
            return;
        };
        let sf = w.window.scale_factor();
        let size = w.window.inner_size().to_logical::<f64>(sf);
        // `h` is the panel's height.
        let (x, y, width, cur) = p.rect();
        let height = h.ceil().clamp(40.0, (size.height - y - 8.0).max(120.0));
        if (height - cur).abs() < 1.0 {
            return;
        }
        p.place(sf, x, y, width, height);
    }

    /// The installed extensions for the toolbar and its list; none in private windows.
    fn extension_items(&self, wid: WindowId) -> serde_json::Value {
        if self.is_private(wid) {
            return json!([]);
        }
        let s = &self.profile(false).settings;
        let items = s.extension_folders.iter().filter_map(|(id, dir)| {
            let b = crate::extension_store::button(std::path::Path::new(dir))?;
            Some(json!({"id": id, "name": b.name, "icon": b.icon,
                "pinned": s.pinned_extensions.contains(id),
                "at": s.pinned_extensions.iter().position(|p| p == id)}))
        });
        items.collect()
    }

    fn push_extensions(&mut self) {
        let all: Vec<WindowId> = self.windows.keys().copied().collect();
        for wid in all {
            let items = self.extension_items(wid);
            if let Some(w) = self.windows.get_mut(&wid) {
                w.chrome_js(js_call("rb.extensions", &items));
            }
        }
    }

    /// Open an extension's pop-up under its toolbar button (`at`: right edge and top).
    fn open_extension(&mut self, wid: WindowId, id: &str, at: Option<(f64, f64)>) {
        let Some(w) = self.windows.get(&wid).filter(|w| !w.private) else {
            return;
        };
        let was_open = w.popup.is_some()
            || w.popup_closed_at
                .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(300));
        let page = w.active_tab().map(|t| t.url.clone()).unwrap_or_default();
        let width = w.window.inner_size().to_logical::<f64>(w.window.scale_factor()).width;
        self.close_menu(wid);
        // A second click on the button closes it.
        if at.is_some() && was_open {
            return;
        }
        let folder = self.profile(false).settings.extension_folders.get(id);
        let Some(b) =
            folder.and_then(|f| crate::extension_store::button(std::path::Path::new(f)))
        else {
            return;
        };
        let Some(popup) = b.popup else {
            self.notice(wid, &format!("{} works by itself: it has nothing to open", b.name));
            return;
        };
        let url = crate::extensions::page_url(id, &popup);
        let js = EXT_POPUP_JS.replace("__PAGE__", &json!(page).to_string());
        let (x, y) = at.unwrap_or((width - 90.0, 44.0));
        self.open_popup_page(wid, Err((url, js)), x, y, 380.0, 420.0, true);
    }

    /// Give the keyboard back to the active page (after a popup that belongs to it).
    fn focus_page(&self, wid: WindowId) {
        if let Some(t) = self.windows.get(&wid).and_then(|w| w.active_tab()) {
            t.engine.focus();
        }
    }

    fn close_menu(&mut self, wid: WindowId) {
        let page_popup = self
            .windows
            .get(&wid)
            .is_some_and(|w| w.popup.is_some() && (w.page_menu.is_some() || w.perm_open.is_some()));
        // A page menu closed without a choice: let the engine know.
        if let Some(req) = self.windows.get_mut(&wid).and_then(|w| w.page_menu.take()) {
            crate::wv2::finish_page_menu(req.tab, None);
        }
        // A permission prompt closed without an answer: no for now (asked again next time).
        let dismissed = self
            .windows
            .get_mut(&wid)
            .filter(|w| w.popup.is_some())
            .and_then(|w| w.perm_open.take());
        if let Some(p) = dismissed {
            for id in p.ids {
                crate::wv2::finish_permission(id, false);
            }
            let proxy = self.proxy.clone();
            // The next request (if any) once this popup is gone.
            let _ = proxy.send_event(UserEvent::PermissionNext { window: wid });
        }
        if let Some(w) = self.windows.get_mut(&wid)
            && w.popup.take().is_some()
        {
            w.popup_closed_at = Some(std::time::Instant::now());
            self.tab_search_closed = None;
            if self.dl_panel_open == Some(wid) {
                self.dl_panel_open = None;
            }
            if self.tab_search_open == Some(wid) {
                self.tab_search_open = None;
                self.tab_search_closed = Some(wid);
            }
        }
        if page_popup {
            self.focus_page(wid);
        }
    }

    fn update_menu(&self, wid: WindowId) {
        if let Some(p) = self.windows.get(&wid).and_then(|w| w.popup.as_ref()) {
            let _ = p.evaluate_script(&js_call("menuState", &self.menu_state(wid)));
        }
    }

    pub fn on_resized(&mut self, wid: WindowId) {
        self.close_menu(wid);
        self.hide_hovercard(wid);
        self.hide_omni(wid);
        if let Some(w) = self.windows.get_mut(&wid) {
            w.layout();
            // Minimized or restored: hide or show the page.
            w.sync_visibility();
        }
        // Caption-button bounds and the maximized state change with the size.
        self.push_state(wid);
    }

    pub fn on_focused(&mut self, wid: WindowId) {
        self.last_focused = Some(wid);
    }

    // ------------------------------------------------------------------
    // tabs
    // ------------------------------------------------------------------

    fn build_content_webview(
        &mut self,
        wid: WindowId,
        tab: TabId,
        url: &str,
        visible: bool,
    ) -> Option<WebView> {
        let w = self.windows.get(&wid)?;
        let private = w.private;
        let rect = w.content_rect();
        let theme = self.wry_theme();
        let background = self.page_background(wid, url);
        let p_ipc = self.proxy.clone();
        let p_load = self.proxy.clone();
        let p_title = self.proxy.clone();
        let p_nav = self.proxy.clone();
        let p_new = self.proxy.clone();
        let certs = self.decisions.clone();
        let blk = self.blocker.clone();
        let spell_check = self.profile(private).settings.spell_check;
        let mut builder = Self::builder(
            &mut self.web_context,
            &mut self.private_context,
            &self.envs,
            private,
        )
        // Same for every webview: they share one engine environment (ferrix://extensions).
        .with_browser_extensions_enabled(true);
        if let Some(ua) = &self.user_agent {
            builder = builder.with_user_agent(ua);
        }
        let new_window = self.new_window.take();
        if new_window.is_none() {
            builder = builder.with_url(url);
        }
        let webview = builder
            .with_bounds(rect)
            .with_visible(visible)
            .with_focused(visible)
            .with_initialization_script(page_init_script(&self.token))
            .with_initialization_script(crate::privacy_signals::init_script(
                self.blocker.privacy_signals(private),
            ))
            .with_initialization_script(crate::spellcheck::script(spell_check))
            .with_custom_protocol(url_util::INTERNAL_SCHEME.into(), move |_id, req| {
                internal_pages::handle(req, private)
            })
            .with_ipc_handler(move |req| {
                let url = req.uri().to_string();
                let _ = p_ipc.send_event(UserEvent::ContentIpc {
                    tab,
                    url,
                    body: req.into_body(),
                });
            })
            .with_on_page_load_handler(move |ev, url| {
                let _ = p_load.send_event(UserEvent::PageLoad {
                    tab,
                    started: matches!(ev, PageLoadEvent::Started),
                    url,
                });
            })
            .with_document_title_changed_handler(move |title| {
                let _ = p_title.send_event(UserEvent::TitleChanged { tab, title });
            })
            .with_navigation_handler(move |url| {
                // Requests from now on come from this page (for the blocker).
                blk.set_page(tab, &url);
                // A site whose invalid certificate the user stopped allowing: warn again.
                if let Some(status) = host_of(&url)
                    .and_then(|h| certs.lock().ok().and_then(|d| d.blocked(private, &h)))
                {
                    let _ = p_nav.send_event(UserEvent::NavError {
                        tab,
                        url,
                        status,
                        checked: true,
                    });
                    return false;
                }
                // HTTPS-only mode: try the secure address instead.
                if let Some(to) = certs.lock().ok().and_then(|d| d.upgrade(private, &url)) {
                    let _ = p_nav.send_event(UserEvent::HttpsUpgrade { tab, from: url, to });
                    return false;
                }
                let _ = p_nav.send_event(UserEvent::Navigating { tab, url });
                true
            })
            .with_new_window_req_handler(move |url, _features| {
                let _ = p_new.send_event(UserEvent::NewWindowRequest { tab, url });
                NewWindowResponse::Deny
            })
            .with_browser_accelerator_keys(false)
            .with_hotkeys_zoom(false)
            .with_devtools(true)
            .with_incognito(private)
            .with_theme(theme)
            .with_background_color(background)
            .build_as_child(&w.window)
            .map_err(|e| eprintln!("[app] content webview failed: {e}"))
            .ok()?;
        self.remember_env(private, &webview);
        let dir = self.download_dir.clone();
        let hooked = download_hook::attach(&webview, tab, self.proxy.clone(), move |suggested| {
            let name = suggested.file_name().map_or_else(
                || "download".into(),
                |n| downloads::strip_dup_suffix(&n.to_string_lossy()),
            );
            let dir = downloads::normalize_dir(&dir.borrow());
            let _ = std::fs::create_dir_all(&dir);
            downloads::unique_path(&dir, &name, std::path::Path::exists)
        });
        if let Err(e) = hooked {
            eprintln!("[app] download hook failed: {e}");
        }
        if let Err(e) = crate::nav_errors::attach(&webview, tab, self.proxy.clone()) {
            eprintln!("[app] navigation hook failed: {e}");
        }
        if let Err(e) = crate::nav_errors::attach_cert(&webview, private, self.decisions.clone()) {
            eprintln!("[app] certificate hook failed: {e}");
        }
        if let Err(e) = crate::wv2::attach_blocker(&webview, tab, private, self.blocker.clone()) {
            eprintln!("[app] blocker hook failed: {e}");
        }
        {
            let st = &self.profile(private).settings;
            crate::wv2::set_autofill(&webview, st.save_passwords, st.autofill);
        }
        if let Err(e) = crate::wv2::attach_permissions(&webview, tab, self.proxy.clone()) {
            eprintln!("[app] permission hook failed: {e}");
        }
        if let Err(e) = crate::wv2::attach_new_window_gesture(&webview, tab) {
            eprintln!("[app] pop-up hook failed: {e}");
        }
        if let Err(e) = crate::wv2::attach_close_request(&webview, tab, self.proxy.clone()) {
            eprintln!("[app] close hook failed: {e}");
        }
        if let Err(e) = crate::wv2::attach_fullscreen(&webview, tab, self.proxy.clone()) {
            eprintln!("[app] fullscreen hook failed: {e}");
        }
        if let Some(request) = new_window {
            request.open_in(&webview);
        }
        if let Err(e) = crate::wv2::attach_context_menu(&webview, tab, self.proxy.clone()) {
            eprintln!("[app] context menu hook failed: {e}");
        }
        if let Err(e) = crate::wv2::attach_audio(&webview, tab, self.proxy.clone()) {
            eprintln!("[app] audio hook failed: {e}");
        }
        crate::wv2::attach_save_as(&webview, tab);
        Some(webview)
    }

    /// Create a tab loading `url` (real URL). `index` None = append at end.
    pub fn create_tab(
        &mut self,
        wid: WindowId,
        url: &str,
        index: Option<usize>,
        activate: bool,
    ) -> Option<TabId> {
        let kind = self.engine_for(url, self.is_private(wid));
        self.create_tab_with(wid, url, index, activate, kind, None)
    }

    /// Tell the page server which new tab background to start new tab pages with.
    pub fn apply_newtab_look(&self) {
        let s = &self.profile.settings;
        internal_pages::set_newtab_look(s.newtab_background != "plain", s.newtab_animated);
    }

    /// Load what Servo's first tab needs from the GPU side off the UI thread, while the window
    /// and its UI start (only when Servo will be used: Ferrix pages or the default engine).
    #[cfg_attr(not(feature = "servo-engine"), allow(clippy::unused_self))]
    pub fn warm_up_engines(&self) {
        #[cfg(feature = "servo-engine")]
        {
            let s = &self.profile.settings;
            if s.servo_internal_pages || s.default_engine == crate::engine::EngineKind::Servo {
                crate::servo_engine::warm_up_gpu();
            }
        }
    }

    /// The engine for a new tab: Ferrix's own pages use Servo (setting "Render Ferrix pages with
    /// Servo", see `internal_engine`), private windows WebView2; web pages the default engine.
    fn engine_for(&self, url: &str, private: bool) -> crate::engine::EngineKind {
        use crate::engine::{EngineKind, engine_allowed};
        if url_util::is_internal(url) {
            return crate::engine::internal_engine(
                self.profile.settings.servo_internal_pages,
                private,
                self.servo_internal_failed,
            );
        }
        let default = self.profile.settings.default_engine;
        if engine_allowed(default, url, private) {
            default
        } else {
            EngineKind::WebView2
        }
    }

    /// Build a tab's engine (and its page).
    #[cfg_attr(not(feature = "servo-engine"), allow(unused_variables))]
    fn build_engine(
        &mut self,
        wid: WindowId,
        tab: TabId,
        url: &str,
        activate: bool,
        kind: crate::engine::EngineKind,
        opener: Option<OpenerRequest>,
    ) -> Option<Box<dyn crate::engine::Engine>> {
        self.start_page_timer(tab, url);
        #[cfg(feature = "servo-engine")]
        if kind == crate::engine::EngineKind::Servo {
            use crate::engine::Engine;
            let w = self.windows.get(&wid)?;
            let start = match opener {
                Some(req) => crate::servo_engine::Start::Opener(req),
                None => crate::servo_engine::Start::Url(url),
            };
            let dark = self.is_dark(wid);
            let result = crate::servo_engine::ServoTab::create(
                w.window.hwnd(),
                tab,
                w.private,
                start,
                w.window.scale_factor(),
                dark,
                &self.proxy,
                self.blocker.clone(),
            );
            match result {
                Ok(st) => {
                    st.set_bounds(w.content_rect());
                    st.set_visible(activate);
                    return Some(Box::new(st));
                }
                Err(e) => {
                    // Fall back to WebView2 rather than failing to open the tab.
                    eprintln!("[servo] could not open a Servo tab ({e}); using WebView2");
                }
            }
        }
        let webview = self.build_content_webview(wid, tab, url, activate)?;
        Some(Box::new(webview))
    }

    /// Create a tab rendered by `kind` (`opener`: a Servo pop-up request it is the answer to).
    pub fn create_tab_with(
        &mut self,
        wid: WindowId,
        url: &str,
        index: Option<usize>,
        activate: bool,
        kind: crate::engine::EngineKind,
        opener: Option<OpenerRequest>,
    ) -> Option<TabId> {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let engine = self.build_engine(wid, id, url, activate, kind, opener)?;
        let w = self.windows.get_mut(&wid)?;
        // New tabs never go into the pinned section.
        let index = index.map(|i| i.max(w.pinned_count()));
        let tab = Tab {
            id,
            engine,
            url: url.to_string(),
            title: String::new(),
            favicon: None,
            loading: true,
            zoom: 1.0,
            can_back: false,
            can_forward: false,
            recorded_url: String::new(),
            has_document: false,
            error_url: None,
            cert_error: false,
            error_at: None,
            error_pending: false,
            error_status: 0,
            upgraded: None,
            quiet_at: None,
            view_source: url.starts_with("view-source:"),
            blocked_popups: Vec::new(),
            readerable: false,
            reader: false,
            pinned: false,
            muted: false,
            audible: false,
            hidden_since: Some(std::time::Instant::now()),
            suspended: false,
            form_dirty: false,
            group: None,
            thumb: None,
        };
        let idx = w.tabs.insert(index.unwrap_or(usize::MAX), tab);
        if activate || w.tabs.len() == 1 {
            self.activate_index(wid, idx);
        }
        Some(id)
    }

    fn activate_index(&mut self, wid: WindowId, idx: usize) {
        self.activate_index_focus(wid, idx, true);
    }

    /// Give the active tab the keyboard focus: the address bar on an empty page, else the page.
    fn focus_active(&mut self, wid: WindowId) {
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        let focus_address = w.active_tab().is_some_and(|t| t.display_url().is_empty());
        if focus_address {
            let _ = w.chrome.focus();
            w.chrome_js("rb.focusAddress()".into());
        } else if let Some(t) = w.active_tab() {
            t.engine.focus();
        }
    }

    /// `focus`: false while the tab is held in the tab strip (a press that may become a drag);
    /// the strip keeps the keyboard focus until the press ends.
    fn activate_index_focus(&mut self, wid: WindowId, idx: usize, focus: bool) {
        // The tab that stops being shown: a fresh picture for its hover card, while it is visible.
        if let Some(w) = self.windows.get(&wid)
            && w.tabs.active_index() != idx
            && let Some(t) = w.active_tab().filter(|t| !t.loading)
        {
            self.capture_thumb(t.id, t.engine.as_ref());
        }
        self.close_menu(wid);
        self.hide_hovercard(wid);
        self.hide_omni(wid);
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        if w.find.open && w.tabs.active_index() != idx {
            // The find bar belongs to the tab it was opened on.
            if let Some(t) = w.active_tab() {
                t.engine.eval("window.__rbFindClear && __rbFindClear()");
            }
            w.find = FindState::default();
            w.layout();
        }
        w.tabs.activate(idx);
        // A tab inside a collapsed group is shown by expanding the group.
        if let Some(g) = w.tabs.get(idx).and_then(|t| t.group)
            && let Some(g) = w.group_mut(g)
        {
            g.collapsed = false;
        }
        w.sync_visibility();
        if focus {
            self.focus_active(wid);
        }
        self.after_change(wid);
    }

    pub fn close_tab(&mut self, wid: WindowId, id: TabId) {
        self.page_started.remove(&id);
        self.hide_hovercard(wid);
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(idx) = w.tab_index(id) else {
            return;
        };
        let was_active = idx == w.tabs.active_index();
        self.blocker.forget_tab(id);
        // Its permission requests go unanswered: no.
        w.perm_queue.retain(|p| {
            if p.tab == id {
                p.ids
                    .iter()
                    .for_each(|i| crate::wv2::finish_permission(*i, false));
            }
            p.tab != id
        });
        let tab = w.tabs.remove(idx);
        if let Some(t) = tab {
            if t.has_document {
                self.closed_tabs.push(
                    w.private,
                    &t.url,
                    &t.display_title(),
                    t.favicon.clone(),
                    idx,
                    crate::storage::now_ms(),
                );
            }
            if self.download_ops.values().any(|o| o.tab == id) {
                // Keep the webview alive (hidden) so its downloads can finish.
                t.engine.set_visible(false);
                self.parked.push((wid, t));
            }
        }
        let (private, empty) = (w.private, w.tabs.is_empty());
        self.closed_changed(private);
        if empty {
            self.close_window(wid);
            return;
        }
        if was_active {
            let a = self.windows[&wid].tabs.active_index();
            self.activate_index(wid, a);
        } else {
            self.after_change(wid);
        }
    }

    /// Record the tab's current page in history (normal windows only).
    /// `visit` = a page finished loading; otherwise only title/favicon are updated.
    fn update_history(&mut self, wid: WindowId, tab: TabId, visit: bool) {
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        if w.private {
            return;
        }
        let Some(t) = w.tab_mut(tab) else {
            return;
        };
        if t.error_url.is_some() {
            return; // failed loads are not history
        }
        let (url, title, favicon) = (t.url.clone(), t.title.clone(), t.favicon.clone());
        let new_visit = visit && t.recorded_url != url;
        if new_visit {
            t.recorded_url = url.clone();
        }
        let h = &mut self.profile.history;
        let mut changed = false;
        if new_visit {
            changed |= h.record_visit(&url, &title, crate::storage::now_ms());
        } else {
            changed |= h.set_title(&url, &title);
        }
        changed |= h.set_favicon(&url, favicon.as_deref());
        if changed {
            self.profile.history_dirty = true;
        }
    }

    /// Keep bookmark favicons fresh from open tabs.
    fn update_bookmark_favicon(&mut self, wid: WindowId, tab: TabId) {
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        let private = w.private;
        let Some(t) = w.tabs.iter().find(|t| t.id == tab) else {
            return;
        };
        let (url, fav) = (t.url.clone(), t.favicon.clone());
        let p = self.profile_mut(private);
        if p.bookmarks.set_favicon(&url, fav.as_deref()) {
            let changes = p.save_bookmarks();
            if !private {
                self.sync_local(ferrix_core::sync::engine::BOOKMARKS, changes);
            }
            self.refresh_bookmarks(private);
        }
    }

    fn bookmarks_json(&self, private: bool) -> serde_json::Value {
        let items: Vec<_> = self
            .profile(private)
            .bookmarks
            .items()
            .iter()
            .map(|b| {
                json!({"id": b.id, "title": b.title, "url": url_util::real_to_display(&b.url), "favicon": b.favicon})
            })
            .collect();
        json!({"type": "bookmarks", "items": items})
    }

    /// After bookmarks change: save, then update every window/page of that profile.
    fn bookmarks_changed(&mut self, private: bool) {
        let changes = self.profile_mut(private).save_bookmarks();
        if !private {
            self.sync_local(ferrix_core::sync::engine::BOOKMARKS, changes);
        }
        self.refresh_bookmarks(private);
    }

    fn refresh_bookmarks(&mut self, private: bool) {
        let wids: Vec<_> = self
            .windows
            .iter()
            .filter(|(_, w)| w.private == private)
            .map(|(id, _)| *id)
            .collect();
        let msg = self.bookmarks_json(private);
        for wid in wids {
            self.push_state(wid);
            let pages: Vec<TabId> = self.windows[&wid]
                .tabs
                .iter()
                .filter(|t| url_util::internal_page_name(&t.url).as_deref() == Some("bookmarks"))
                .map(|t| t.id)
                .collect();
            for tab in pages {
                self.send_to_tab(tab, msg.clone());
            }
        }
    }

    /// Ctrl+D / star: bookmark the active page, or remove the bookmark.
    fn toggle_bookmark(&mut self, wid: WindowId) {
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        let private = w.private;
        let Some(t) = w.active_tab() else {
            return;
        };
        let (url, title, fav) = (t.url.clone(), t.display_title(), t.favicon.clone());
        if t.display_url().is_empty() {
            return; // nothing to bookmark on the new tab page
        }
        let p = self.profile_mut(private);
        if !p.bookmarks.remove_url(&url) {
            p.bookmarks
                .add(&title, &url, fav.as_deref(), crate::storage::now_ms());
        }
        self.bookmarks_changed(private);
    }

    fn set_bookmarks_bar(&mut self, show: bool) {
        self.profile.settings.show_bookmarks_bar = show;
        self.profile.save_settings();
        if let Some(p) = self.private_profile.as_mut() {
            p.settings.show_bookmarks_bar = show;
        }
        let wids: Vec<_> = self.windows.keys().copied().collect();
        for wid in wids {
            if let Some(w) = self.windows.get_mut(&wid) {
                w.show_bookmarks_bar = show;
                w.layout();
            }
            self.push_state(wid);
        }
    }

    /// Tabs in the sidebar (true) or on the shelf, for every window.
    fn set_vertical_tabs(&mut self, on: bool) {
        self.profile.settings.vertical_tabs = on;
        self.profile.save_settings();
        if let Some(p) = self.private_profile.as_mut() {
            p.settings.vertical_tabs = on;
        }
        let wids: Vec<_> = self.windows.keys().copied().collect();
        for wid in wids {
            if let Some(w) = self.windows.get_mut(&wid) {
                w.vertical_tabs = on;
                w.layout();
            }
            self.push_state(wid);
        }
    }

    /// Drop a parked webview once none of its downloads are running.
    fn release_parked(&mut self, tab: TabId) {
        if !self.download_ops.values().any(|o| o.tab == tab) {
            self.parked.retain(|(_, t)| t.id != tab);
        }
    }

    fn download_json(d: &downloads::Download) -> serde_json::Value {
        json!({
            "id": d.id, "url": d.url, "path": d.path, "filename": d.filename,
            "state": d.state, "receivedBytes": d.received_bytes, "totalBytes": d.total_bytes,
            "started": d.started, "finished": d.finished, "error": d.error,
            "exists": d.state != DownloadState::Completed || std::path::Path::new(&d.path).exists(),
        })
    }

    fn downloads_json(&self, private: bool) -> serde_json::Value {
        let items: Vec<_> = self
            .profile(private)
            .downloads
            .items()
            .iter()
            .map(Self::download_json)
            .collect();
        json!({"type": "downloads", "items": items})
    }

    fn windows_of(&self, private: bool) -> Vec<WindowId> {
        self.windows
            .iter()
            .filter(|(_, w)| w.private == private)
            .map(|(id, _)| *id)
            .collect()
    }

    /// Update ferrix://downloads pages (one item, or the whole list).
    fn refresh_downloads(&mut self, private: bool, item: Option<u64>) {
        self.update_downloads_panel(private);
        let msg = match item.and_then(|id| self.profile(private).downloads.get(id)) {
            Some(d) => json!({"type": "downloadUpdate", "item": Self::download_json(d)}),
            None => self.downloads_json(private),
        };
        for wid in self.windows_of(private) {
            let pages: Vec<TabId> = self.windows[&wid]
                .tabs
                .iter()
                .filter(|t| url_util::internal_page_name(&t.url).as_deref() == Some("downloads"))
                .map(|t| t.id)
                .collect();
            for tab in pages {
                self.send_to_tab(tab, msg.clone());
            }
        }
    }

    fn push_state_all(&mut self, private: bool) {
        for wid in self.windows_of(private) {
            self.push_state(wid);
        }
    }

    /// Command-line inputs (addresses, search words, file paths) as addresses to load, searching
    /// with the profile's search engine.
    pub fn resolve_inputs(&self, inputs: &[String], private: bool) -> Vec<String> {
        let engine = self.profile(private).settings.search_engine;
        inputs
            .iter()
            .filter_map(|i| url_util::resolve_input(i, engine))
            .collect()
    }

    /// Ferrix was started again (a link clicked in another app, the Start menu...): links open
    /// as new tabs in the last used window, which comes to the front; no links opens a new
    /// window; `--private` opens a private window.
    fn open_from_other_instance(
        &mut self,
        target: &EventLoopWindowTarget<UserEvent>,
        r: crate::single_instance::Request,
    ) {
        let urls = self.resolve_inputs(&r.inputs, r.private);
        debug_log!("[instance] request from another start: {urls:?}");
        let wid = self
            .last_focused
            .filter(|w| self.windows.get(w).is_some_and(|w| !w.private))
            .or_else(|| {
                self.windows
                    .iter()
                    .find(|(_, w)| !w.private)
                    .map(|(id, _)| *id)
            });
        match wid {
            Some(wid) if !r.private && !urls.is_empty() => {
                for url in &urls {
                    self.create_tab(wid, url, None, true);
                }
                if let Some(w) = self.windows.get(&wid) {
                    w.window.set_minimized(false);
                    w.window.set_focus();
                }
            }
            _ => {
                self.open_window(target, r.private, urls);
            }
        }
    }

    /// Write a page screenshot into the download folder and list it under downloads.
    fn save_screenshot(&mut self, tab: TabId, png: Option<Vec<u8>>) {
        let Some(wid) = self.window_of_tab(tab) else {
            return;
        };
        let private = self.is_private(wid);
        let url = self
            .windows
            .get(&wid)
            .and_then(|w| w.tab(tab))
            .map_or_default(|t| t.url.clone());
        let saved = png.and_then(|png| {
            let dir = downloads::normalize_dir(&self.download_dir.borrow());
            std::fs::create_dir_all(&dir).ok()?;
            let name = crate::screenshot::file_name_now();
            let path = downloads::unique_path(&dir, &name, std::path::Path::exists);
            std::fs::write(&path, &png).ok()?;
            Some((path, png.len() as u64))
        });
        let text = if let Some((path, size)) = saved {
            debug_log!("[screenshot] saved {}", path.display());
            let p = self.profile_mut(private);
            let id = p
                .downloads
                .add_completed(&url, &path, size, crate::storage::now_ms());
            p.downloads_dirty = true;
            p.downloads_seen = true;
            self.push_state_all(private);
            self.refresh_downloads(private, Some(id));
            "Screenshot saved to downloads"
        } else {
            eprintln!("[screenshot] failed");
            "Could not take a screenshot"
        };
        if let Some(w) = self.windows.get_mut(&wid) {
            w.chrome_js(js_call("rb.notice", &json!(text)));
        }
    }

    fn on_download(&mut self, ev: DownloadEvent) {
        let now = crate::storage::now_ms();
        match ev {
            DownloadEvent::Started {
                tab,
                id: op,
                url,
                path,
                total,
            } => {
                let wid = self.window_of_tab(tab);
                let private = wid.is_some_and(|w| self.is_private(w));
                if let Some(t) = wid
                    .and_then(|w| self.windows.get_mut(&w))
                    .and_then(|w| w.tab_mut(tab))
                {
                    t.quiet_at = Some(std::time::Instant::now());
                }
                let p = self.profile_mut(private);
                let did = p.downloads.start(&url, &path, total, now);
                p.downloads_dirty = true;
                p.downloads_seen = true;
                self.download_ops.insert(
                    op,
                    DownloadOp {
                        private,
                        id: did,
                        tab,
                    },
                );
                if let Some(wid) = wid {
                    let w = self.windows.get_mut(&wid).unwrap();
                    let close =
                        w.tabs.len() > 1 && w.tabs.iter().any(|t| t.id == tab && !t.has_document);
                    if close {
                        // The tab was opened only for this download (e.g. target=_blank).
                        self.close_tab(wid, tab);
                    } else if let Some(t) = w.tab_mut(tab) {
                        // The page stays; undo the optimistic address-bar URL.
                        if let Some(u) = t.engine.url() {
                            t.url = u;
                        }
                        t.loading = false;
                    }
                }
                self.push_state_all(private);
                self.refresh_downloads(private, Some(did));
            }
            DownloadEvent::Progress {
                id: op,
                received,
                total,
            } => {
                if let Some(&DownloadOp { private, id, .. }) = self.download_ops.get(&op) {
                    self.profile_mut(private)
                        .downloads
                        .progress(id, received, total);
                    self.refresh_downloads(private, Some(id));
                    self.push_download_progress(private);
                }
            }
            DownloadEvent::Paused { id: op, paused } => {
                if let Some(&DownloadOp { private, id, .. }) = self.download_ops.get(&op) {
                    self.profile_mut(private).downloads.set_paused(id, paused);
                    self.refresh_downloads(private, Some(id));
                    self.push_download_progress(private);
                }
            }
            DownloadEvent::Finished {
                id: op,
                completed,
                cancelled,
                path,
                reason,
            } => {
                if let Some(DownloadOp {
                    private,
                    id: did,
                    tab,
                }) = self.download_ops.remove(&op)
                {
                    self.release_parked(tab);
                    let state = if completed {
                        DownloadState::Completed
                    } else if cancelled {
                        DownloadState::Cancelled
                    } else {
                        DownloadState::Failed
                    };
                    let p = self.profile_mut(private);
                    p.downloads.finish(did, state, path.as_deref(), reason, now);
                    p.downloads_dirty = true;
                    self.push_state_all(private);
                    self.refresh_downloads(private, Some(did));
                }
            }
        }
    }

    /// Save changed stores to disk.
    pub fn flush(&mut self) {
        for (doc, changes) in self.profile.flush() {
            self.sync_local(&doc, changes);
        }
        if let Some(days) = self.blocker.take_stats()
            && let Err(e) = self.profile.storage.save(crate::blocker::STATS_FILE, &days)
        {
            eprintln!("[blocker] saving stats failed: {e}");
        }
        if self.session_dirty {
            self.session_dirty = false;
            if self.windows.values().any(|w| !w.private) {
                self.snapshot_session().save(&self.profile.storage);
            }
            self.sync_tabs();
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.profile.is_dirty() || self.session_dirty || self.blocker.stats_dirty()
    }

    /// Tabs of all open normal (non-private) windows.
    fn snapshot_session(&self) -> Session {
        let mut s = Session::default();
        for w in self.windows.values().filter(|w| !w.private) {
            let urls: Vec<String> = w.tabs.iter().map(|t| t.url.clone()).collect();
            let seq = w.group_seq();
            if let Some(sw) = s.push_window(&urls, w.tabs.active_index(), w.pinned_count(), &seq) {
                sw.groups = w
                    .groups
                    .iter()
                    .filter(|g| sw.tab_groups.contains(&Some(g.id)))
                    .cloned()
                    .collect();
                (sw.bounds, sw.maximized) = w.geometry();
            }
        }
        s
    }

    /// Memory saver: a timer asks `memory_tick` to look for tabs to suspend, only while some
    /// background tab may still need it (`memory_saver::arm`): no wake-ups when nothing can sleep.
    fn start_memory_saver(&self) {
        let proxy = self.proxy.clone();
        let minutes = self.profile.settings.memory_saver_minutes;
        // The interval follows the setting at startup; a changed setting still applies at the next
        // check (at most a minute late).
        let every =
            crate::memory_saver::check_interval(crate::memory_saver::timeout(minutes.max(1)));
        crate::memory_saver::start_timer(every, move || {
            proxy.send_event(UserEvent::MemoryTick).is_ok()
        });
        crate::memory_saver::arm(true);
    }

    /// Show a tab's page in another engine (same tab: place, group and pin stay).
    fn switch_engine(&mut self, wid: WindowId, id: TabId, kind: crate::engine::EngineKind) {
        let Some(t) = self.windows.get(&wid).and_then(|w| w.tab(id)) else {
            return;
        };
        let url = t.error_url.clone().unwrap_or_else(|| t.url.clone());
        if t.engine.kind() == kind
            || !crate::engine::engine_allowed(kind, &url, self.is_private(wid))
        {
            return;
        }
        let active = self.windows[&wid].active_tab().map(|t| t.id) == Some(id);
        let Some(engine) = self.build_engine(wid, id, &url, active, kind, None) else {
            return;
        };
        if let Some(w) = self.windows.get_mut(&wid) {
            if let Some(t) = w.tab_mut(id) {
                t.engine = engine;
                t.loading = true;
                t.error_url = None;
                t.error_status = 0;
                t.cert_error = false;
                t.readerable = false;
                t.reader = false;
                t.zoom = 1.0;
                t.favicon = None;
                t.thumb = None;
                t.has_document = false;
            }
            w.layout();
            w.sync_visibility();
        }
        debug_log!("[engine] tab {id} now uses {}", kind.label());
        self.after_change(wid);
        if active && let Some(t) = self.windows.get(&wid).and_then(|w| w.tab(id)) {
            t.engine.focus();
        }
    }

    /// One of Ferrix's own pages did not work in Servo (`why`): reload it in WebView2, and draw
    /// them with WebView2 for the rest of the session.
    #[cfg(feature = "servo-engine")]
    fn servo_internal_fallback(&mut self, wid: WindowId, tab: TabId, url: &str, why: &str) {
        eprintln!("[servo] {url} failed in Servo ({why}); reloaded in WebView2");
        self.servo_internal_failed = true;
        self.servo_page_pending.remove(&tab);
        if let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(tab)) {
            t.url = url.to_string();
            t.error_url = None;
        }
        self.switch_engine(wid, tab, crate::engine::EngineKind::WebView2);
    }

    /// Close every remaining tab and window (before the engines shut down at exit).
    #[cfg(feature = "servo-engine")]
    pub fn drop_all_tabs(&mut self) {
        self.parked.clear();
        self.windows.clear();
    }

    /// A Servo page opened a pop-up: give it a Servo tab next to the opener.
    #[cfg(feature = "servo-engine")]
    fn open_servo_popup(&mut self, opener: TabId) {
        let Some(wid) = self.window_of_tab(opener) else {
            return;
        };
        let Some(req) = self.windows[&wid]
            .tab(opener)
            .and_then(|t| t.engine.servo())
            .and_then(super::servo_engine::ServoTab::take_new_webview_request)
        else {
            return;
        };
        let index = self.windows[&wid].tab_index(opener).map(|i| i + 1);
        self.create_tab_with(
            wid,
            "about:blank",
            index,
            true,
            crate::engine::EngineKind::Servo,
            Some(req),
        );
    }

    /// The engine of a tab stopped working (phase 3, S3.11): the tab switches to WebView2 and
    /// shows a friendly page that offers to open the address there (or to try Servo again).
    #[cfg(feature = "servo-engine")]
    fn on_engine_crashed(&mut self, tab: TabId, reason: &str) {
        eprintln!("[engine] tab {tab} crashed: {reason}");
        let Some(wid) = self.window_of_tab(tab) else {
            return;
        };
        let Some(t) = self.windows.get(&wid).and_then(|w| w.tab(tab)) else {
            return;
        };
        if url_util::is_internal(&t.url) {
            let url = t.url.clone();
            self.servo_internal_fallback(wid, tab, &url, reason);
            return;
        }
        let url = t.error_url.clone().unwrap_or_else(|| t.url.clone());
        let active = self.windows[&wid].active_tab().map(|t| t.id) == Some(tab);
        let blank = "about:blank";
        let Some(engine) = self.build_engine(
            wid,
            tab,
            blank,
            active,
            crate::engine::EngineKind::WebView2,
            None,
        ) else {
            return;
        };
        if let Some(w) = self.windows.get_mut(&wid) {
            if let Some(t) = w.tab_mut(tab) {
                t.engine = engine;
            }
            w.layout();
            w.sync_visibility();
        }
        self.show_error_page(tab, &url, crate::nav_errors::ENGINE_FAILED_STATUS);
    }

    fn memory_tick(&mut self) {
        let timeout = crate::memory_saver::timeout(self.profile.settings.memory_saver_minutes);
        if timeout.is_none() {
            // Off: no more checks until the setting is turned on again.
            crate::memory_saver::arm(false);
            return;
        }
        let now = std::time::Instant::now();
        let mut todo = Vec::new();
        let mut later = false;
        for w in self.windows.values() {
            let active = w.tabs.active().map(|t| t.id);
            let minimized = w.window.is_minimized();
            for t in w.tabs.iter() {
                let state = crate::memory_saver::TabState {
                    visible: Some(t.id) == active && !minimized,
                    hidden_since: t.hidden_since,
                    suspended: t.suspended,
                    audible: t.audible,
                    form_dirty: t.form_dirty,
                    loading: t.loading,
                    devtools: false,
                    trivial: !t.has_document || !t.engine.caps().suspend,
                };
                if crate::memory_saver::should_suspend(&state, timeout, now)
                    // Checked last: it looks through the top-level windows.
                    && !t.engine.devtools_open()
                {
                    todo.push(t.id);
                } else if crate::memory_saver::may_suspend_later(&state) {
                    later = true;
                }
            }
        }
        // Tabs asked to sleep now count too: if suspending one fails, the next check tries again.
        crate::memory_saver::arm(later || !todo.is_empty());
        for id in todo {
            let Some(t) = self
                .window_of_tab(id)
                .and_then(|wid| self.windows.get(&wid)?.tab(id))
            else {
                continue;
            };
            let Some(wv) = t.engine.wv2() else { continue };
            let proxy = self.proxy.clone();
            crate::wv2::try_suspend(wv, move |ok| {
                let _ = proxy.send_event(UserEvent::TabSuspended { tab: id, ok });
            });
        }
    }

    /// Open the startup windows: command-line URLs, the restored session, or the homepage.
    /// Returns false if no window could be opened.
    pub fn startup(
        &mut self,
        target: &EventLoopWindowTarget<UserEvent>,
        private: bool,
        urls: Vec<String>,
    ) -> bool {
        self.start_memory_saver();
        let windows = Session::load(&self.profile.storage).windows;
        let screens: Vec<[f64; 4]> = target
            .available_monitors()
            .map(|m| {
                let sf = m.scale_factor();
                let p = m.position().to_logical::<f64>(sf);
                let z = m.size().to_logical::<f64>(sf);
                [p.x, p.y, z.width, z.height]
            })
            .collect();
        // The first window opens as it was closed, whatever it shows (a link, the homepage).
        self.next_geometry = windows
            .first()
            .map(|w| (w.usable_bounds(&screens), w.maximized));
        if urls.is_empty() && !private && self.profile.settings.restore_session {
            // A first window with a tab in Servo is filled once its browser UI is ready: Servo
            // starts on the UI thread, and starting it here held the UI up.
            if let Some(first) = windows.first()
                && first
                    .tabs
                    .iter()
                    .any(|u| self.engine_for(u, false) != crate::engine::EngineKind::WebView2)
            {
                if let Some(wid) = self.build_window(target, false, None) {
                    self.pending_restore = Some((wid, windows));
                    return true;
                }
                return false;
            }
            let opened = self.restore_windows(target, None, windows, &screens);
            if opened {
                return true;
            }
        }
        // A first tab in Servo opens once the browser UI is ready: Servo has to start on the UI
        // thread, and starting it here held the UI up by about 150 ms.
        let urls = if urls.is_empty() {
            vec![self.homepage_real(private)]
        } else {
            urls
        };
        if self.engine_for(&urls[0], private) != crate::engine::EngineKind::WebView2 {
            let Some(wid) = self.build_window(target, private, None) else {
                return false;
            };
            if let Some(w) = self.windows.get_mut(&wid) {
                w.pending_tabs = urls;
            }
            return true;
        }
        self.open_window(target, private, urls).is_some()
    }

    /// Open the windows of a saved session; `first`: an already built window for the first one.
    /// Returns whether any window opened.
    fn restore_windows(
        &mut self,
        target: &EventLoopWindowTarget<UserEvent>,
        first: Option<WindowId>,
        windows: Vec<crate::session::SessionWindow>,
        screens: &[[f64; 4]],
    ) -> bool {
        let mut opened = first.is_some();
        for (i, sw) in windows.into_iter().enumerate() {
            let pinned = sw.pinned;
            let tab_count = sw.tabs.len();
            let wid = if let Some(wid) = first.filter(|_| i == 0) {
                for (j, u) in sw.tabs.iter().enumerate() {
                    self.create_tab(wid, u, None, j == 0);
                }
                self.after_change(wid);
                Some(wid)
            } else {
                self.next_geometry = Some((sw.usable_bounds(screens), sw.maximized));
                self.open_window(target, false, sw.tabs.clone())
            };
            if let Some(wid) = wid {
                opened = true;
                // Group ids are given out again so they stay unique in this run.
                let ids: Vec<(GroupId, GroupId)> = sw
                    .groups
                    .iter()
                    .map(|g| {
                        self.next_group_id += 1;
                        (g.id, self.next_group_id)
                    })
                    .collect();
                let new_id = |old: GroupId| ids.iter().find(|p| p.0 == old).map(|p| p.1);
                if let Some(w) = self.windows.get_mut(&wid) {
                    for i in 0..pinned.min(w.tabs.len()) {
                        if let Some(t) = w.tabs.get_mut(i) {
                            t.pinned = true;
                        }
                    }
                    if w.tabs.len() == tab_count {
                        for (i, g) in sw.tab_groups.iter().enumerate() {
                            if let Some(t) = w.tabs.get_mut(i)
                                && !t.pinned
                            {
                                t.group = g.and_then(new_id);
                            }
                        }
                        w.groups = sw
                            .groups
                            .iter()
                            .filter_map(|g| {
                                Some(TabGroup {
                                    id: new_id(g.id)?,
                                    name: crate::tab_groups::sanitize_name(&g.name),
                                    color: crate::tab_groups::sanitize_color(&g.color),
                                    collapsed: g.collapsed,
                                })
                            })
                            .collect();
                        w.prune_groups();
                    }
                }
                if let Some(w) = self.windows.get(&wid)
                    && sw.active < w.tabs.len()
                {
                    self.activate_index(wid, sw.active);
                }
            }
        }
        opened
    }

    fn history_json(&self, private: bool, query: &str) -> serde_json::Value {
        const LIMIT: usize = 1000;
        let h = &self.profile(private).history;
        let results = h.search(query, LIMIT + 1);
        let truncated = results.len() > LIMIT;
        let entries: Vec<_> = results
            .into_iter()
            .take(LIMIT)
            .map(|e| {
                json!({
                    "url": e.url, "title": e.title, "favicon": e.favicon,
                    "visitCount": e.visit_count, "lastVisit": e.last_visit,
                })
            })
            .collect();
        json!({"type": "history", "query": query, "entries": entries, "truncated": truncated})
    }

    /// Open an internal page in a new tab, or switch to it if already open.
    fn open_internal(&mut self, wid: WindowId, page: &str) {
        let real = url_util::internal_to_real(&format!("ferrix://{page}"));
        let existing = self.windows.get(&wid).and_then(|w| {
            w.tabs
                .position(|t| url_util::internal_page_name(&t.url).as_deref() == Some(page))
        });
        match existing {
            Some(idx) => self.activate_index(wid, idx),
            None => {
                self.create_tab(wid, &real, None, true);
            }
        }
    }

    // ------------------------------------------------------------------
    // state -> UI
    // ------------------------------------------------------------------

    /// Refresh window title, UI state and layout after anything changed.
    fn after_change(&mut self, wid: WindowId) {
        if !self.is_private(wid) {
            self.session_dirty = true;
        }
        if let Some(w) = self.windows.get_mut(&wid) {
            w.prune_groups();
            // The tab with the fullscreen video was closed, or another one is shown.
            if w.page_fullscreen.is_some() && w.page_fullscreen != w.active_tab().map(|t| t.id) {
                self.toggle_fullscreen(wid);
            }
        }
        self.push_state(wid);
        if let Some(w) = self.windows.get(&wid) {
            w.update_title();
        }
        // The active tab may have a permission request waiting.
        self.show_permission_prompt(wid);
    }

    /// The page is from a host whose certificate failed this session (and loads only
    /// because the user accepted it, or over a connection opened before revoking that).
    fn cert_bypassed(&self, private: bool, url: &str) -> bool {
        host_of(url).is_some_and(|h| self.cert_bad.contains_key(&(private, h)))
    }

    fn security_of(&self, private: bool, t: &Tab) -> crate::nav_errors::Security {
        crate::nav_errors::security(
            &t.display_url(),
            t.error_url.as_ref().map(|_| t.cert_error),
            self.cert_bypassed(private, &t.url),
        )
    }

    /// Site info popup under the security indicator: connection state, and (for a
    /// certificate the user accepted) a way to take that back.
    fn open_site_info(&mut self, wid: WindowId, x: f64, y: f64) {
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        if w.popup.is_some() {
            self.close_menu(wid);
            return;
        }
        if w.popup_closed_at
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(300))
        {
            return;
        }
        let Some(t) = w.active_tab() else {
            return;
        };
        let display = t.display_url();
        let security = self.security_of(w.private, t);
        // The blocker row, for web pages while the blocker is on.
        let site = url_util::site_key(&t.url).filter(|_| self.blocker.enabled(w.private));
        let state = json!({
            "security": security.id(),
            "host": url_util::host_for_display(&display),
            "dark": self.is_dark(wid),
            "private": w.private,
            "blocker": site.as_ref().map(|s| json!({
                "on": !self.blocker.site_allowed(w.private, s),
                "blocked": self.blocker.blocked_count(t.id),
            })),
        });
        let mut height = match security {
            crate::nav_errors::Security::CertBypassed => SITE_INFO_H + 44.0,
            _ => SITE_INFO_H,
        };
        if site.is_some() {
            height += SITE_INFO_BLOCKER_H;
        }
        let html =
            crate::internal_pages::compose(SITE_INFO_HTML).replace("__STATE__", &state.to_string());
        self.open_popup(wid, html, x, y, SITE_INFO_W, height, false);
    }

    /// Turn the blocker on (`block`) or off for a site, remember it, and update open
    /// settings pages.
    fn set_site_blocking(&mut self, private: bool, site: &str, block: bool) {
        if site.is_empty() {
            return;
        }
        self.blocker.allow_site(private, site, !block);
        if !private && self.private_profile.is_none() {
            self.blocker.allow_site(true, site, !block);
        }
        let list = &mut self.profile_mut(private).settings.adblock_allowed;
        list.retain(|s| s != site);
        if !block {
            list.push(site.to_string());
            list.sort();
        }
        self.profile(private).save_settings();
        if !private {
            self.sync_settings_changed();
        }
        self.push_state_all(private);
        self.refresh_settings_pages(private);
    }

    /// A site asks for a permission: answer from the stored decision, or ask the user.
    fn on_permission_request(&mut self, tab: TabId, id: u64, url: &str, kind: i32) {
        use crate::permissions::{Decision, Kind, Pending};
        let kind = Kind::from_webview2(kind);
        let (Some(wid), Some(origin)) =
            (self.window_of_tab(tab), crate::permissions::origin_of(url))
        else {
            crate::wv2::finish_permission(id, false);
            return;
        };
        if let Some(d) = self
            .profile(self.is_private(wid))
            .permissions
            .get(&origin, kind)
        {
            crate::wv2::finish_permission(id, d == Decision::Allow);
        } else {
            if let Some(w) = self.windows.get_mut(&wid) {
                let p = Pending {
                    ids: vec![id],
                    tab,
                    origin: origin.clone(),
                    kind,
                };
                // Another request for what the open prompt asks joins it.
                match &mut w.perm_open {
                    Some(o) if o.tab == tab && o.origin == origin && o.kind == kind => {
                        o.ids.push(id);
                    }
                    _ => crate::permissions::enqueue(&mut w.perm_queue, p),
                }
            }
            self.show_permission_prompt(wid);
        }
    }

    /// Ask about the first waiting request of the active tab (one prompt at a time).
    fn show_permission_prompt(&mut self, wid: WindowId) {
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        if w.perm_open.is_some() || w.popup.is_some() || w.fullscreen {
            return;
        }
        let active = w.active_tab().map(|t| t.id);
        let Some(pos) = w.perm_queue.iter().position(|p| Some(p.tab) == active) else {
            return;
        };
        w.perm_open = w.perm_queue.remove(pos);
        // The browser UI answers with where the site icon is (Msg::PermissionAnchor).
        w.chrome_js("rb.permAnchor()".into());
    }

    fn open_permission_prompt(&mut self, wid: WindowId, x: f64, y: f64) {
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        let Some(p) = w.perm_open.clone() else {
            return;
        };
        if w.popup.is_some() {
            return;
        }
        let state = json!({
            "host": url_util::host_for_display(&p.origin),
            "ask": p.kind.ask(),
            "icon": p.kind.icon(),
            "dark": self.is_dark(wid),
            "private": w.private,
        });
        let html = crate::internal_pages::compose(PERMISSION_HTML)
            .replace("__STATE__", &state.to_string());
        self.open_popup(wid, html, x, y, PERMISSION_W, PERMISSION_H, false);
        // open_popup closes other popups (and with them a prompt): keep this one.
        if let Some(w) = self.windows.get_mut(&wid) {
            if w.popup.is_some() {
                w.perm_open = Some(p);
            } else {
                for id in p.ids {
                    crate::wv2::finish_permission(id, false);
                }
            }
        }
    }

    /// The user answered the prompt: remember it for the site and tell the page.
    fn answer_permission(&mut self, wid: WindowId, allow: bool) {
        use crate::permissions::Decision;
        let Some(p) = self.windows.get_mut(&wid).and_then(|w| w.perm_open.take()) else {
            return;
        };
        self.close_menu(wid);
        let private = self.is_private(wid);
        let decision = if allow {
            Decision::Allow
        } else {
            Decision::Block
        };
        self.profile_mut(private)
            .permissions
            .set(&p.origin, p.kind, Some(decision));
        self.profile(private).save_permissions();
        for id in p.ids {
            crate::wv2::finish_permission(id, allow);
        }
        self.focus_page(wid);
        // Other requests of the same site for the same thing get the same answer.
        if let Some(w) = self.windows.get_mut(&wid) {
            let (same, rest): (Vec<_>, Vec<_>) = w
                .perm_queue
                .drain(..)
                .partition(|q| q.origin == p.origin && q.kind == p.kind);
            w.perm_queue = rest.into();
            for q in same {
                for id in q.ids {
                    crate::wv2::finish_permission(id, allow);
                }
            }
        }
        self.refresh_settings_pages(private);
        self.show_permission_prompt(wid);
    }

    /// The newest downloads for the downloads panel.
    fn dl_panel_items(&self, private: bool) -> Vec<serde_json::Value> {
        self.profile(private)
            .downloads
            .items()
            .iter()
            .take(DL_PANEL_MAX)
            .map(Self::download_json)
            .collect()
    }

    /// The downloads panel under the toolbar button (right edge at `x`).
    fn open_downloads_panel(&mut self, wid: WindowId, x: f64, y: f64) {
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        if w.popup.is_some() {
            self.close_menu(wid);
            return;
        }
        // The click on the button blurred (and closed) the open panel just before this message.
        if w.popup_closed_at
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(300))
        {
            return;
        }
        let private = w.private;
        let items = self.dl_panel_items(private);
        let rows = items.len().max(1) as f64;
        let state = json!({"items": items, "dark": self.is_dark(wid), "private": private});
        let html =
            crate::internal_pages::compose(DL_PANEL_HTML).replace("__STATE__", &state.to_string());
        self.open_popup(
            wid,
            html,
            x,
            y,
            DL_PANEL_W,
            DL_PANEL_H + DL_PANEL_ROW_H * rows,
            true,
        );
        self.dl_panel_open = Some(wid);
    }

    /// Update the progress ring on the downloads buttons (cheaper than a full state push).
    fn push_download_progress(&mut self, private: bool) {
        let js = js_call(
            "rb.dlProgress",
            &json!(self.profile(private).downloads.toolbar_progress()),
        );
        for wid in self.windows_of(private) {
            if let Some(w) = self.windows.get_mut(&wid) {
                w.chrome_js(js.clone());
            }
        }
    }

    /// Keep an open downloads panel current.
    fn update_downloads_panel(&self, private: bool) {
        let Some(wid) = self.dl_panel_open else {
            return;
        };
        if let Some(p) = self
            .windows
            .get(&wid)
            .filter(|w| w.private == private)
            .and_then(|w| w.popup.as_ref())
        {
            let _ = p.evaluate_script(&js_call("dlState", &json!(self.dl_panel_items(private))));
        }
    }

    /// The "pop-ups blocked" panel under the address bar indicator.
    fn open_popups_info(&mut self, wid: WindowId, x: f64, y: f64) {
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        if w.popup.is_some() {
            self.close_menu(wid);
            return;
        }
        let Some(t) = w.active_tab() else {
            return;
        };
        let state = json!({
            "urls": t.blocked_popups,
            "site": url_util::site_key(&t.url),
            "dark": self.is_dark(wid),
            "private": w.private,
        });
        let rows = t.blocked_popups.len().min(5) as f64;
        let height = POPUPS_INFO_H + 32.0 * rows;
        let html = crate::internal_pages::compose(POPUPS_INFO_HTML)
            .replace("__STATE__", &state.to_string());
        self.open_popup(wid, html, x, y, POPUPS_INFO_W, height, true);
    }

    /// A choice in the pop-ups panel: "open:<index>" or "allow" (always, for the site).
    fn popups_action(
        &mut self,
        _target: &EventLoopWindowTarget<UserEvent>,
        wid: WindowId,
        action: &str,
    ) {
        let private = self.is_private(wid);
        let Some(t) = self.windows.get(&wid).and_then(|w| w.active_tab()) else {
            return;
        };
        let (tab, opener) = (t.id, t.url.clone());
        if let Some(i) = action
            .strip_prefix("open:")
            .and_then(|i| i.parse::<usize>().ok())
        {
            let url = self
                .windows
                .get_mut(&wid)
                .and_then(|w| w.tab_mut(tab))
                .and_then(|t| (i < t.blocked_popups.len()).then(|| t.blocked_popups.remove(i)));
            if let Some(url) = url {
                let idx = self.windows[&wid].tab_index(tab).map(|i| i + 1);
                self.create_tab(wid, &url, idx, true);
            }
        } else if action == "allow" {
            if let Some(site) = url_util::site_key(&opener) {
                self.set_setting(private, "popupsAllow", &json!(site));
            }
            let urls = self
                .windows
                .get_mut(&wid)
                .and_then(|w| w.tab_mut(tab))
                .map_or_default(|t| std::mem::take(&mut t.blocked_popups));
            // Open what was blocked, like the site had been allowed all along.
            let mut idx = self.windows[&wid].tab_index(tab).map(|i| i + 1);
            for url in urls {
                self.create_tab(wid, &url, idx, false);
                idx = idx.map(|i| i + 1);
            }
        }
        self.after_change(wid);
    }

    /// Ask the engine for the installed extensions, for a ferrix://extensions tab.
    /// The WebView2 that browser-data calls (extensions, cookies) for a tab go through: the tab's
    /// own, or for a Servo tab (one of Ferrix's pages drawn by Servo) the window's toolbar, which
    /// uses the same WebView2 profile.
    fn data_webview(&self, tab: TabId) -> Option<&wry::WebView> {
        let w = &self.windows[&self.window_of_tab(tab)?];
        Some(w.tab(tab)?.engine.wv2().unwrap_or(&w.chrome))
    }

    fn list_extensions(&self, tab: TabId) {
        let proxy = self.proxy.clone();
        let Some(wv) = self.data_webview(tab) else {
            let _ = proxy.send_event(UserEvent::ExtensionsListed { tab, list: None });
            return;
        };
        crate::wv2::list_extensions(wv, move |list| {
            let _ = proxy.send_event(UserEvent::ExtensionsListed { tab, list });
        });
    }

    /// Send the extensions list (with what their manifests say) to a ferrix://extensions tab.
    fn send_extensions(&mut self, tab: TabId, list: Option<Vec<crate::wv2::ExtensionInfo>>) {
        let folders = &self.profile(false).settings.extension_folders;
        // Only what the user added here: the engine also reports its own built-in components.
        let items: Vec<_> = list
            .iter()
            .flatten()
            .filter(|e| folders.contains_key(&e.id))
            .map(|e| {
                let folder = folders.get(&e.id).cloned();
                let m = folder
                    .as_deref()
                    .and_then(|f| crate::extensions::check_folder(std::path::Path::new(f)).ok())
                    .unwrap_or_default();
                json!({
                    "id": e.id, "name": e.name, "enabled": e.enabled,
                    "version": m.version, "description": m.description,
                    "folder": folder, "options": m.options.is_some(),
                })
            })
            .collect();
        self.send_to_tab(
            tab,
            json!({"type": "extensions", "supported": list.is_some(), "items": items}),
        );
    }

    /// Install an unpacked extension (after checking its manifest).
    /// Tell the page in `tab` how adding an extension went. A web page (the store) learns
    /// nothing: the window says it.
    fn extension_answer(&mut self, tab: TabId, msg: serde_json::Value) {
        let Some(wid) = self.window_of_tab(tab) else {
            return;
        };
        let internal = self.windows[&wid]
            .tab(tab)
            .is_some_and(|t| url_util::is_internal(&t.url));
        if internal {
            self.send_to_tab(tab, msg);
            self.list_extensions(tab);
        } else {
            let text = match (msg["ok"] == true, msg["name"].as_str(), msg["error"].as_str()) {
                (true, Some(name), _) => format!("Added {name}"),
                (_, _, Some(e)) => format!("Could not add the extension: {e}"),
                _ => return,
            };
            self.notice(wid, &text);
        }
    }

    /// Get an extension from the store (in the background), then `store_fetched`.
    fn store_add(&mut self, wid: WindowId, tab: TabId, id: String) {
        self.notice(wid, "Getting the extension\u{2026}");
        let (proxy, dir) = (self.proxy.clone(), self.data_dir.clone());
        let engine = crate::wv2::runtime_version().unwrap_or_default();
        std::thread::spawn(move || {
            let result = crate::extension_store::fetch(&dir, &id, &engine);
            let _ = proxy.send_event(UserEvent::StoreFetched { tab, id, result });
        });
    }

    /// Ask with what the extension can do, then add it.
    fn store_fetched(&mut self, tab: TabId, id: &str, result: Result<PathBuf, String>) {
        let dir = match result {
            Ok(dir) => dir,
            Err(e) => {
                self.extension_answer(tab, json!({"type": "extensionAdded", "ok": false, "error": e}));
                return;
            }
        };
        let owner = self
            .window_of_tab(tab)
            .and_then(|wid| self.windows.get(&wid))
            .map(|w| HWND(w.window.hwnd() as _));
        let yes = match (owner, crate::extension_store::describe(&dir)) {
            (Some(owner), Some((name, asks))) => {
                let what = if asks.is_empty() {
                    "It asks for no special access.".to_string()
                } else {
                    format!("It can:\n\u{2022} {}", asks.join("\n\u{2022} "))
                };
                let text = format!("Add \u{201c}{name}\u{201d} to Ferrix?\n\n{what}");
                crate::win_dialogs::message(owner, "Add extension", &text, true)
            }
            _ => false,
        };
        if yes {
            self.add_extension(tab, dir);
        } else {
            // What was unpacked goes; a version in use stays.
            let used = self.profile(false).settings.extension_folders.get(id).cloned();
            crate::extension_store::clean(&self.data_dir, id, used.map(PathBuf::from).as_deref());
        }
    }

    /// A short note over the page, under the toolbar.
    fn notice(&mut self, wid: WindowId, text: &str) {
        if let Some(w) = self.windows.get_mut(&wid) {
            w.chrome_js(js_call("rb.notice", &json!(text)));
        }
    }

    fn send_update(&self, tab: TabId, text: &str, busy: bool) {
        let version = self.update.as_ref().map(|u| &u.version);
        self.send_to_tab(
            tab,
            json!({"type": "update", "text": text, "version": version, "busy": busy}),
        );
    }

    fn add_extension(&mut self, tab: TabId, path: PathBuf) {
        if let Err(e) = crate::extensions::check_folder(&path) {
            self.extension_answer(tab, json!({"type": "extensionAdded", "ok": false, "error": e}));
            return;
        }
        let proxy = self.proxy.clone();
        let p2 = path.clone();
        let Some(wv) = self.data_webview(tab) else {
            return;
        };
        crate::wv2::add_extension(wv, &path, move |result| {
            let _ = proxy.send_event(UserEvent::ExtensionAdded {
                tab,
                path: p2,
                result,
            });
        });
    }

    /// Send the sites that have cookies to a (settings) tab.
    fn list_site_data(&self, _wid: WindowId, tab: TabId) {
        let proxy = self.proxy.clone();
        let Some(wv) = self.data_webview(tab) else {
            return;
        };
        crate::wv2::list_cookie_domains(wv, move |domains| {
            let sites = crate::site_data::group(&domains);
            let _ = proxy.send_event(UserEvent::SiteDataList { tab, sites });
        });
    }

    /// Send the current settings to every open settings page of this profile.
    fn refresh_settings_pages(&mut self, private: bool) {
        let tabs: Vec<TabId> = self
            .windows
            .values()
            .filter(|w| w.private == private)
            .flat_map(|w| w.tabs.iter())
            .filter(|t| url_util::internal_page_name(&t.url).as_deref() == Some("settings"))
            .map(|t| t.id)
            .collect();
        let msg = self.settings_json(private);
        for t in tabs {
            self.send_to_tab(t, msg.clone());
        }
    }

    /// Site info popup: the blocker toggle for the active tab's site (reloads the page).
    fn toggle_site_blocking(&mut self, wid: WindowId) {
        let private = self.is_private(wid);
        let Some((tab, site)) = self
            .windows
            .get(&wid)
            .and_then(|w| w.active_tab())
            .and_then(|t| Some((t.id, url_util::site_key(&t.url)?)))
        else {
            return;
        };
        let block = self.blocker.site_allowed(private, &site);
        self.set_site_blocking(private, &site, block);
        // Bypass the cache: cached ad scripts would not pass the blocker.
        if let Some(t) = self.windows.get(&wid).and_then(|w| w.tab(tab))
            && let Some(wv) = t.engine.wv2()
        {
            crate::wv2::reload_ignoring_cache(wv);
        }
    }

    /// Stop accepting the invalid certificate of the active tab's site and show the
    /// warning again. (WebView2 may keep using an already open connection to the site
    /// for a while; the address bar keeps saying "Not secure" for it this session.)
    fn revoke_cert(&mut self, wid: WindowId) {
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        let private = w.private;
        let Some(t) = w.active_tab() else {
            return;
        };
        let (tab, url) = (t.id, t.url.clone());
        let Some(host) = host_of(&url) else {
            return;
        };
        let status = self
            .cert_bad
            .get(&(private, host.clone()))
            .copied()
            .unwrap_or(5);
        if let Ok(mut d) = self.decisions.lock() {
            d.revoke(private, &host, status);
        }
        self.show_error_page(tab, &url, status);
    }

    fn push_state(&mut self, wid: WindowId) {
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        // Going to or from a new tab can show or hide the bookmarks bar.
        if w.bookmarks_bar_laid_out.get() != w.bookmarks_bar_visible() {
            w.layout();
        }
        let private = w.private;
        let profile = self.profile(private);
        let active = w.active_tab();
        let state = json!({
            "tabs": w.tabs_json(),
            "groups": w.groups.iter().map(super::tab_groups::TabGroup::json).collect::<Vec<_>>(),
            "activeId": active.map(|t| t.id),
            "url": active.map_or_default(super::window::Tab::display_url),
            "security": active.map_or("none", |t| self.security_of(private, t).id()),
            "canBack": active.is_some_and(|t| t.can_back),
            "canForward": active.is_some_and(|t| t.can_forward),
            "loading": active.is_some_and(|t| t.loading),
            "zoom": active.map_or(1.0, |t| t.zoom),
            "popupsBlocked": active.map_or(0, |t| t.blocked_popups.len()),
            "readerable": active.is_some_and(|t| (t.readerable || t.reader) && crate::reader::available_for(&t.url)),
            "reader": active.is_some_and(|t| t.reader),
            // Address bar badge: which engine draws the page (shown for Servo).
            "pageEngine": active.map(|t| t.engine.kind()),
            "bookmarked": active.is_some_and(|t| profile.bookmarks.is_bookmarked(&t.url)),
            "bookmarks": profile.bookmarks.items().iter().map(|b| json!({
                "id": b.id, "title": b.title, "url": url_util::real_to_display(&b.url), "favicon": b.favicon,
            })).collect::<Vec<_>>(),
            "showBookmarksBar": w.bookmarks_bar_visible(),
            "private": private,
            "dark": self.is_dark(wid),
            "engineName": profile.settings.search_engine.name(),
            "find": {
                "open": w.find.open,
                "query": w.find.query,
                "count": w.find.count,
                "index": w.find.index,
            },
            "frame": {
                "mica": w.mica,
                "maximized": w.window.is_maximized(),
                "topInset": w.top_inset(),
                "fullscreen": w.fullscreen,
            },
            "verticalTabs": w.vertical_tabs,
            "showHome": profile.settings.show_home_button,
            // WebView2 / Servo switch (builds with Servo only): the active tab's engine, and
            // why the other one can't open this page (Ferrix pages, private windows).
            "engineSwitch": crate::engine::EngineKind::Servo.available().then(|| {
                use crate::engine::{EngineKind, engine_allowed};
                let page = active.map_or("", |t| t.error_url.as_deref().unwrap_or(&t.url));
                let current = active.map_or(EngineKind::WebView2, |t| t.engine.kind());
                let other = if current == EngineKind::Servo { EngineKind::WebView2 } else { EngineKind::Servo };
                let can = active.is_some() && engine_allowed(other, page, private);
                json!({
                    "current": current,
                    "can": can,
                    "reason": if can { "" } else if private { "Private windows always use WebView2" }
                        else { "Servo can't open this page" },
                })
            }),
            // Bead (the blocker) pill: requests blocked on this page, or off for this site.
            "bead": {
                "on": self.blocker.enabled(private),
                "site": active.and_then(|t| url_util::site_key(&t.url)).is_some(),
                "allowed": active
                    .and_then(|t| url_util::site_key(&t.url))
                    .is_some_and(|s| self.blocker.site_allowed(private, &s)),
                "blocked": active.map_or(0, |t| self.blocker.blocked_count(t.id)),
            },
            "downloadsVisible": profile.downloads_seen || profile.downloads.active_count() > 0,
            "downloadsActive": profile.downloads.active_count(),
            "downloadsProgress": profile.downloads.toolbar_progress(),
        });
        let js = js_call("rb.setState", &state);
        if let Some(w) = self.windows.get_mut(&wid) {
            w.chrome_js(js);
        }
    }

    /// Send a message to the page in a tab (internal pages listen via `rbReceive`).
    /// Write the saved passwords to a file the user picks. Returns what to tell them, `None` when
    /// they picked no file.
    fn export_passwords(&self, tab: TabId) -> Option<String> {
        let w = self.windows.get(&self.window_of_tab(tab)?)?;
        let (logins, unreadable) = match crate::password_import::saved(&self.data_dir) {
            Ok(found) => found,
            Err(e) => return Some(format!("The saved passwords could not be read ({e}).")),
        };
        let left_out = match unreadable {
            0 => String::new(),
            n => format!(" Left out because they could not be decrypted: {n}."),
        };
        if logins.is_empty() {
            return Some(format!("No passwords to export.{left_out}"));
        }
        let owner = HWND(w.window.hwnd() as _);
        let path = crate::win_dialogs::save_file(owner, "Ferrix passwords.csv", "csv")?;
        Some(match std::fs::write(&path, crate::password_import::to_csv(&logins)) {
            Ok(()) => format!(
                "Passwords exported: {}.{left_out} Delete the file when you are done: anyone who opens it can read your passwords.",
                logins.len()
            ),
            Err(e) => format!("The file could not be saved ({e})."),
        })
    }

    fn send_to_tab(&self, tab: TabId, mut msg: serde_json::Value) {
        let Some(wid) = self.window_of_tab(tab) else {
            return;
        };
        let w = &self.windows[&wid];
        if let Some(obj) = msg.as_object_mut() {
            obj.insert("theme".into(), json!(self.page_theme(wid)));
        }
        // Answers being collected for a page's document (`initial_page_data`).
        if let Some((t, replies)) = self.page_capture.borrow_mut().as_mut()
            && *t == tab
        {
            replies.push(msg);
            return;
        }
        if let Some(t) = w.tabs.iter().find(|t| t.id == tab) {
            t.engine
                .eval(&format!("window.rbReceive && window.rbReceive({msg})"));
        }
    }

    /// The answers to a Ferrix page's first requests (`internal_pages::initial_requests`), as a
    /// JSON array of `{req, replies}`, for its document (Servo): the page draws complete without
    /// asking. A request without an answer yet (none come later: the list holds only requests
    /// answered at once) is left out, and the page asks for it itself.
    #[cfg(feature = "servo-engine")]
    fn initial_page_data(
        &mut self,
        target: &EventLoopWindowTarget<UserEvent>,
        tab: TabId,
        page: &str,
    ) -> String {
        let Some(wid) = self.window_of_tab(tab) else {
            return "[]".into();
        };
        let mut out = Vec::new();
        for req in crate::internal_pages::initial_requests(page) {
            let Some((msg, _)) = Msg::parse(req) else {
                continue;
            };
            *self.page_capture.borrow_mut() = Some((tab, Vec::new()));
            self.handle_msg(target, wid, Some(tab), msg);
            let replies = self
                .page_capture
                .borrow_mut()
                .take()
                .map_or_default(|(_, r)| r);
            if !replies.is_empty() {
                let req: serde_json::Value = serde_json::from_str(req).unwrap_or_default();
                out.push(json!({"req": req, "replies": replies}));
            }
        }
        serde_json::Value::Array(out).to_string()
    }

    // ------------------------------------------------------------------
    // navigation
    // ------------------------------------------------------------------

    // ------------------------------------------------------------------
    // settings & theme
    // ------------------------------------------------------------------

    fn is_dark(&self, wid: WindowId) -> bool {
        let Some(w) = self.windows.get(&wid) else {
            return false;
        };
        self.dark_for(w.private, &w.window)
    }

    fn dark_for(&self, private: bool, window: &tao::window::Window) -> bool {
        match self.profile(private).settings.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::System => window.theme() == tao::window::Theme::Dark,
        }
    }

    /// Theme name for internal pages.
    fn page_theme(&self, wid: WindowId) -> &'static str {
        if self.is_private(wid) {
            "private"
        } else if self.is_dark(wid) {
            "dark"
        } else {
            "light"
        }
    }

    /// Canvas color of a page webview: web pages without a background of their own get
    /// white, as in every browser; internal pages the theme's color (no white flash).
    fn page_background(&self, wid: WindowId, url: &str) -> (u8, u8, u8, u8) {
        if url_util::is_internal(url) {
            let (r, g, b) = crate::window::backdrop_rgb(self.is_dark(wid), self.is_private(wid));
            (r, g, b, 255)
        } else {
            (255, 255, 255, 255)
        }
    }

    fn wry_theme(&self) -> wry::Theme {
        match self.profile.settings.theme {
            Theme::Dark => wry::Theme::Dark,
            Theme::Light => wry::Theme::Light,
            Theme::System => wry::Theme::Auto,
        }
    }

    /// Re-apply the theme everywhere (setting changed or OS theme changed).
    pub fn apply_theme(&mut self) {
        let theme = self.wry_theme();
        let wids: Vec<_> = self.windows.keys().copied().collect();
        for wid in wids {
            let dark = self.is_dark(wid);
            let w = &self.windows[&wid];
            crate::frame::set_theme(w.hwnd(), dark, w.private, w.mica);
            let _ = w.chrome.set_theme(theme);
            let tabs: Vec<TabId> = w.tabs.iter().map(|t| t.id).collect();
            for t in w.tabs.iter() {
                t.engine.set_theme(theme);
                t.engine
                    .set_background_color(self.page_background(wid, &t.url));
            }
            self.push_state(wid);
            for tab in tabs {
                if self.windows[&wid]
                    .tabs
                    .iter()
                    .any(|t| t.id == tab && url_util::is_internal(&t.url))
                {
                    self.send_to_tab(tab, json!({"type": "theme"}));
                }
            }
        }
    }

    fn settings_json(&self, private: bool) -> serde_json::Value {
        let s = &self.profile(private).settings;
        let engines: Vec<_> = SearchEngine::ALL
            .iter()
            .map(|e| json!({"id": e.id(), "name": e.name()}))
            .collect();
        json!({
            "type": "settings",
            "version": env!("CARGO_PKG_VERSION"),
            "passwordImport": self.password_import.as_ref().filter(|_| !private),
            "homepage": s.homepage,
            "searchEngine": s.search_engine.id(),
            "engines": engines,
            "themeSetting": s.theme.id(),
            "showBookmarksBar": s.show_bookmarks_bar,
            "restoreSession": s.restore_session,
            "searchSuggestions": s.search_suggestions,
            "httpsOnly": s.https_only,
            "blockAds": s.block_ads,
            "adblockAllowed": s.adblock_allowed,
            "popupsAllowed": s.popups_allowed,
            "clearOnExit": s.clear_on_exit,
            "privacySignals": s.privacy_signals,
            "savePasswords": s.save_passwords,
            "autofill": s.autofill,
            "spellCheck": s.spell_check,
            "memorySaver": crate::memory_saver::normalize(s.memory_saver_minutes),
            "defaultEngine": s.default_engine,
            "servoInternalPages": s.servo_internal_pages,
            "newtabBackground": s.newtab_background,
            "newtabAnimated": s.newtab_animated,
            "servoAvailable": crate::engine::EngineKind::Servo.available(),
            "defaultBrowser": crate::win_register::is_default(),
            "registeredWithWindows": crate::win_register::is_registered(),
            "permissions": self.profile(private).permissions.json(),
            "verticalTabs": s.vertical_tabs,
            "showHomeButton": s.show_home_button,
            "downloadDir": self.download_dir.borrow().display().to_string(),
        })
    }

    fn set_setting(&mut self, private: bool, key: &str, value: &serde_json::Value) {
        let as_str = value.as_str().unwrap_or_default().to_string();
        let as_bool = value.as_bool().unwrap_or(false);
        match key {
            "homepage" => self.profile_mut(private).settings.set_homepage(&as_str),
            "searchEngine" => {
                if let Some(e) = SearchEngine::from_id(&as_str) {
                    self.profile_mut(private).settings.search_engine = e;
                }
            }
            "theme" => {
                if let Some(t) = Theme::from_id(&as_str) {
                    self.profile_mut(private).settings.theme = t;
                }
            }
            "restoreSession" => self.profile_mut(private).settings.restore_session = as_bool,
            "searchSuggestions" => {
                self.profile_mut(private).settings.search_suggestions = as_bool;
            }
            "httpsOnly" => {
                self.profile_mut(private).settings.https_only = as_bool;
                if let Ok(mut d) = self.decisions.lock() {
                    d.https_only[usize::from(private)] = as_bool;
                    if !private && self.private_profile.is_none() {
                        // A private session started later copies these settings.
                        d.https_only[1] = as_bool;
                    }
                }
            }
            "blockAds" => {
                self.profile_mut(private).settings.block_ads = as_bool;
                self.blocker.set_enabled(private, as_bool);
                if !private && self.private_profile.is_none() {
                    self.blocker.set_enabled(true, as_bool);
                }
            }
            "clearOnExit" => self.profile_mut(private).settings.clear_on_exit = as_bool,
            "savePasswords" | "autofill" => {
                let st = &mut self.profile_mut(private).settings;
                if key == "savePasswords" {
                    st.save_passwords = as_bool;
                } else {
                    st.autofill = as_bool;
                }
                let (pw, af) = (st.save_passwords, st.autofill);
                for w in self.windows.values().filter(|w| w.private == private) {
                    for t in w.tabs.iter() {
                        if let Some(wv) = t.engine.wv2() {
                            crate::wv2::set_autofill(wv, pw, af);
                        }
                    }
                }
            }
            "makeDefault" => {
                // Register (again: the program may have moved), then let the user pick Ferrix in
                // Windows Settings; Windows does not let programs set the default themselves.
                if !crate::win_register::register() {
                    eprintln!("[default] registering with Windows failed");
                }
                crate::win_register::open_default_apps();
            }
            "newtabBackground" | "newtabAnimated" => {
                // One look for every window (private windows never show the scene).
                let s = &mut self.profile.settings;
                if key == "newtabAnimated" {
                    s.newtab_animated = as_bool;
                } else if as_str == "sunset" || as_str == "plain" {
                    s.newtab_background = as_str.clone();
                }
                let (bg, anim) = (s.newtab_background.clone(), s.newtab_animated);
                if let Some(p) = self.private_profile.as_mut() {
                    p.settings.newtab_background = bg;
                    p.settings.newtab_animated = anim;
                }
                self.apply_newtab_look();
                self.refresh_newtabs(false);
            }
            "servoInternalPages" => {
                // One setting for both kinds of window; it applies to pages opened from now on.
                let on = value.as_bool().unwrap_or(true);
                self.profile.settings.servo_internal_pages = on;
                if let Some(p) = self.private_profile.as_mut() {
                    p.settings.servo_internal_pages = on;
                }
            }
            "defaultEngine" => {
                let kind = crate::engine::EngineKind::parse(value.as_str().unwrap_or(""));
                // Like the memory saver, one setting for both kinds of window.
                let kind = if kind.available() {
                    kind
                } else {
                    crate::engine::EngineKind::WebView2
                };
                self.profile.settings.default_engine = kind;
                if let Some(p) = self.private_profile.as_mut() {
                    p.settings.default_engine = kind;
                }
            }
            "memorySaver" => {
                let m = crate::memory_saver::normalize(value.as_u64().unwrap_or(0) as u32);
                // One setting for both kinds of window (it is about this computer, not a profile).
                self.profile.settings.memory_saver_minutes = m;
                if let Some(p) = self.private_profile.as_mut() {
                    p.settings.memory_saver_minutes = m;
                }
                crate::memory_saver::arm(true);
            }
            "spellCheck" => {
                self.profile_mut(private).settings.spell_check = as_bool;
                // New pages get it from their init script; open pages right away.
                let js = crate::spellcheck::script(as_bool);
                for w in self.windows.values().filter(|w| w.private == private) {
                    for t in w.tabs.iter() {
                        if let Some(wv) = t.engine.wv2() {
                            crate::wv2::add_document_script(wv, &js);
                        }
                        t.engine.eval(&js);
                    }
                }
            }
            "privacySignals" => {
                self.profile_mut(private).settings.privacy_signals = as_bool;
                let both = !private && self.private_profile.is_none();
                self.blocker.set_privacy_signals(private, as_bool);
                if both {
                    self.blocker.set_privacy_signals(true, as_bool);
                }
                // Open tabs see the new navigator values from their next page on.
                let js = crate::privacy_signals::init_script(as_bool);
                for w in self.windows.values() {
                    if w.private == private || (both && w.private) {
                        for t in w.tabs.iter() {
                            if let Some(wv) = t.engine.wv2() {
                                crate::wv2::add_document_script(wv, &js);
                            }
                        }
                    }
                }
            }
            "permission" => {
                // {origin, kind, decision: "allow" | "block" | "ask"}
                use crate::permissions::{Decision, Kind};
                let origin = value["origin"].as_str().unwrap_or_default().to_string();
                let Some(kind) = value["kind"].as_str().and_then(Kind::from_id) else {
                    return;
                };
                let d = match value["decision"].as_str() {
                    Some("allow") => Some(Decision::Allow),
                    Some("block") => Some(Decision::Block),
                    _ => None,
                };
                self.profile_mut(private).permissions.set(&origin, kind, d);
                self.profile(private).save_permissions();
                self.refresh_settings_pages(private);
                return;
            }
            "permissionsClearSite" => {
                self.profile_mut(private).permissions.clear_site(&as_str);
                self.profile(private).save_permissions();
                self.refresh_settings_pages(private);
                return;
            }
            "popupsAllow" | "popupsBlock" => {
                let list = &mut self.profile_mut(private).settings.popups_allowed;
                list.retain(|s| *s != as_str);
                if key == "popupsAllow" && !as_str.is_empty() {
                    list.push(as_str.clone());
                    list.sort();
                }
                self.refresh_settings_pages(private);
            }
            "adblockAllow" | "adblockBlock" => {
                // Blocking off / on again for one site.
                self.set_site_blocking(private, &as_str, key == "adblockBlock");
                return; // saves itself
            }
            "verticalTabs" => {
                self.set_vertical_tabs(as_bool);
                return; // saves itself
            }
            "downloadDir" => {
                let dir = as_str.trim();
                let dir = if dir.is_empty() {
                    downloads::default_download_dir()
                } else {
                    PathBuf::from(dir)
                };
                *self.download_dir.borrow_mut() = dir.clone();
                self.profile_mut(private).settings.download_dir = Some(dir.display().to_string());
            }
            "showHomeButton" => self.profile_mut(private).settings.show_home_button = as_bool,
            "showBookmarksBar" => {
                self.set_bookmarks_bar(as_bool);
                return; // saves itself
            }
            other => {
                eprintln!("[settings] unknown key {other}");
                return;
            }
        }
        self.profile(private).save_settings();
        if key == "theme" {
            self.apply_theme();
        } else {
            self.push_state_all(private);
        }
    }

    fn clear_browsing_data(
        &mut self,
        wid: WindowId,
        history: bool,
        downloads: bool,
        // Cookies/site data/cache, saved passwords, autofill data.
        [cookies, passwords, autofill]: [bool; 3],
    ) {
        let private = self.is_private(wid);
        let mut what = Vec::new();
        let p = self.profile_mut(private);
        if history {
            p.history.clear();
            p.history_dirty = true;
            what.push("history");
        }
        if downloads {
            p.downloads.clear_finished();
            p.downloads_dirty = true;
            what.push("download history");
        }
        // Cookies, cache and site storage (and saved passwords / autofill data when asked)
        // for the whole WebView2 profile.
        if let Some(id) = self
            .windows
            .get(&wid)
            .and_then(|w| w.active_tab())
            .map(|t| t.id)
        {
            let kinds = crate::wv2::clear_kinds(cookies, passwords, autofill);
            if let Some(wv) = self.data_webview(id) {
                crate::wv2::clear_browsing_data(wv, kinds, || {});
            }
        }
        for (on, name) in [
            (cookies, "cookies and cache"),
            (passwords, "saved passwords"),
            (autofill, "autofill data"),
        ] {
            if on {
                what.push(name);
            }
        }
        if history {
            self.closed_tabs.clear(private);
        }
        self.refresh_downloads(private, None);
        self.push_state_all(private);
        if let Some(t) = self
            .windows
            .get(&wid)
            .and_then(|w| w.active_tab())
            .map(|t| t.id)
        {
            self.send_to_tab(t, json!({"type": "cleared", "what": what}));
        }
    }

    /// Time a Ferrix page from here until it has drawn its data (`Msg::PageDrawn`).
    fn start_page_timer(&mut self, tab: TabId, url: &str) {
        if url_util::is_internal(url) {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0.0, |d| d.as_secs_f64() * 1000.0);
            self.page_started.insert(tab, now);
        } else {
            self.page_started.remove(&tab);
        }
    }

    fn navigate_tab(&mut self, wid: WindowId, tab: TabId, url: &str) {
        self.start_page_timer(tab, url);
        let Some(t) = self.windows.get(&wid).and_then(|w| w.tab(tab)) else {
            return;
        };
        let want = self.engine_for_tab_navigation(t, url, self.is_private(wid));
        if want != t.engine.kind() {
            if let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(tab)) {
                t.url = url.to_string();
                t.error_url = None;
            }
            self.switch_engine(wid, tab, want);
            return;
        }
        let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(tab)) else {
            return;
        };
        t.url = url.to_string();
        t.view_source = false;
        t.loading = true;
        t.error_pending = false;
        t.engine.load_url(url);
        t.engine.focus();
        self.after_change(wid);
    }

    /// The engine a tab should use to open `url` from the address bar: pages Servo cannot show
    /// go to WebView2; Ferrix's own pages use the engine for them (`engine_for`); a tab on one of
    /// Ferrix's own pages opens web pages in the default engine; otherwise the tab keeps its engine
    /// (the user may have chosen it).
    fn engine_for_tab_navigation(
        &self,
        t: &Tab,
        url: &str,
        private: bool,
    ) -> crate::engine::EngineKind {
        let current = t.engine.kind();
        if !crate::engine::engine_allowed(current, url, private) {
            return crate::engine::EngineKind::WebView2;
        }
        if url_util::is_internal(&t.url) || url_util::is_internal(url) {
            return self.engine_for(url, private);
        }
        current
    }

    fn navigate_active(&mut self, wid: WindowId, url: &str, new_tab: bool) {
        if new_tab {
            self.create_tab(wid, url, None, true);
            return;
        }
        if let Some(id) = self
            .windows
            .get(&wid)
            .and_then(|w| w.active_tab())
            .map(|t| t.id)
        {
            self.navigate_tab(wid, id, url);
        }
    }

    fn resolve(&self, wid: WindowId, input: &str) -> Option<String> {
        let engine = self.profile(self.is_private(wid)).settings.search_engine;
        url_util::resolve_input(input, engine)
    }

    fn with_active<F: FnOnce(&mut Tab)>(&mut self, wid: WindowId, f: F) {
        if let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.active_tab_mut()) {
            f(t);
        }
    }

    // ------------------------------------------------------------------
    // event handling
    // ------------------------------------------------------------------

    pub fn handle_user_event(&mut self, target: &EventLoopWindowTarget<UserEvent>, ev: UserEvent) {
        match ev {
            UserEvent::ChromeIpc { window, body } => {
                if let Some((msg, _)) = Msg::parse(&body) {
                    self.handle_msg(target, window, None, msg);
                } else {
                    eprintln!("[ipc] bad chrome message: {body}");
                }
            }
            UserEvent::PopupIpc { window, body } => match Msg::parse(&body) {
                Some((Msg::HovercardSize { id, h }, _)) => self.size_hovercard(window, id, h),
                Some((Msg::MenuAction { action, .. }, _)) if action.starts_with("perm:") => {
                    self.answer_permission(window, action == "perm:allow");
                }
                Some((Msg::MenuAction { action, .. }, _)) if action.starts_with("page:") => {
                    let req = self
                        .windows
                        .get_mut(&window)
                        .and_then(|w| w.page_menu.take());
                    self.close_menu(window);
                    if let Some(req) = req {
                        self.page_menu_action(target, window, req, &action["page:".len()..]);
                    }
                }
                Some((Msg::MenuAction { action, keep }, _)) => {
                    if !keep {
                        self.close_menu(window);
                    }
                    if action == "exit" {
                        let ids: Vec<_> = self.windows.keys().copied().collect();
                        for id in ids {
                            self.close_window(id);
                        }
                        return;
                    }
                    if action == "site:revokeCert" {
                        self.revoke_cert(window);
                        return;
                    }
                    if let Some(rest) = action.strip_prefix("popups:") {
                        self.popups_action(target, window, rest);
                        return;
                    }
                    if action == "site:toggleBlocking" {
                        self.toggle_site_blocking(window);
                        return;
                    }
                    // Tab context menu: "tab:<verb>:<id>"
                    if let Some(rest) = action.strip_prefix("tab:") {
                        if let Some((verb, id)) = rest.split_once(':')
                            && let Ok(id) = id.parse()
                        {
                            self.tab_action(target, window, id, verb);
                        }
                        return;
                    }
                    self.shortcut(target, window, &action);
                    if keep {
                        self.update_menu(window);
                    }
                }
                Some((Msg::MenuClose, _)) => self.close_menu(window),
                Some((Msg::PopupHeight { h }, _)) => self.fit_popup_height(window, h),
                Some((Msg::PopupSize { w, h }, _)) => {
                    // Chrome's largest pop-up; the right edge stays where it is.
                    if let Some(win) = self.windows.get(&window)
                        && let Some(p) = win.popup.as_ref()
                    {
                        let (x, y, old, _) = p.rect();
                        let w = w.ceil().clamp(120.0, 800.0);
                        let h = h.ceil().clamp(40.0, 600.0);
                        p.place(win.window.scale_factor(), (x + old - w).max(0.0), y, w, h);
                    }
                }
                Some((m @ (Msg::ExtOpen { .. } | Msg::ExtPin { .. }), _)) => {
                    self.handle_msg(target, window, None, m);
                }
                Some((Msg::Shortcut { name }, _)) if name == "extensions" => {
                    self.close_menu(window);
                    self.shortcut(target, window, &name);
                }
                Some((
                    m @ (Msg::GroupAction { .. }
                    | Msg::TabSearchQuery { .. }
                    | Msg::TabSearchPick { .. }
                    | Msg::TabSearchClose { .. }
                    | Msg::OmniPick { .. }
                    | Msg::OmniHide
                    | Msg::DownloadsOpen { .. }
                    | Msg::DownloadsShow { .. }
                    | Msg::DownloadsCancel { .. }
                    | Msg::DownloadsPause { .. }
                    | Msg::DownloadsResume { .. }),
                    _,
                )) => self.handle_msg(target, window, None, m),
                _ => {}
            },
            UserEvent::ContentIpc { tab, url, body } => {
                let Some(wid) = self.window_of_tab(tab) else {
                    return;
                };
                let Some((msg, token)) = Msg::parse(&body) else {
                    return;
                };
                let internal = url_util::is_internal(&url);
                if ipc::accept_content_msg(&msg, token.as_deref(), &self.token, internal) {
                    self.handle_msg(target, wid, Some(tab), msg);
                } else {
                    eprintln!("[ipc] rejected message from {url}");
                }
            }
            UserEvent::PageLoad { tab, started, url } => self.on_page_load(tab, started, url),
            UserEvent::NavError {
                tab,
                url,
                status,
                checked: false,
            } => {
                // Also what a load that became a download or was stopped reports. Look
                // again in a moment, when those have shown up.
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    let _ = proxy.send_event(UserEvent::NavError {
                        tab,
                        url,
                        status,
                        checked: true,
                    });
                });
            }
            UserEvent::NavError {
                tab, url, status, ..
            } => {
                if crate::nav_errors::needs_recheck(status) {
                    let quiet = self
                        .window_of_tab(tab)
                        .and_then(|wid| self.windows.get(&wid))
                        .and_then(|w| w.tab(tab))
                        .is_none_or(|t| {
                            t.quiet_at
                                .is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(3))
                                || t.loading && !same_host(&t.url, &url)
                                || t.url != url && !same_host(&t.url, &url)
                        });
                    if quiet {
                        return;
                    }
                }
                // UNKNOWN has no page of its own: show it as "something went wrong".
                let status = if status == 0 {
                    crate::nav_errors::UNKNOWN_CONFIRMED
                } else {
                    status
                };
                let again = self
                    .window_of_tab(tab)
                    .and_then(|wid| self.windows.get(&wid))
                    .and_then(|w| w.tab(tab))
                    .is_some_and(|t| {
                        t.error_url.as_deref() == Some(url.as_str())
                            && t.error_at
                                .is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(1))
                    });
                // The https version of a page HTTPS-only mode upgraded failed: offer http.
                let fallback = self
                    .window_of_tab(tab)
                    .and_then(|wid| self.windows.get(&wid))
                    .and_then(|w| w.tab(tab))
                    .and_then(|t| t.upgraded.clone())
                    .filter(|(to, _)| same_host(to, &url));
                if let Some((_, from)) = fallback {
                    self.show_error_page(tab, &from, crate::nav_errors::HTTPS_ONLY_STATUS);
                } else if !again {
                    self.show_error_page(tab, &url, status);
                }
            }
            UserEvent::MemoryTick => self.memory_tick(),
            #[cfg(feature = "servo-engine")]
            UserEvent::ServoWake => crate::servo_engine::spin(),
            UserEvent::Sync(ev) => self.on_sync(ev),
            #[cfg(feature = "servo-engine")]
            UserEvent::ServoControl { tab } => {
                if let Some(wid) = self.window_of_tab(tab) {
                    let owner = self.windows[&wid].hwnd();
                    crate::servo_engine::answer_controls(owner.0 as isize);
                }
            }
            #[cfg(feature = "servo-engine")]
            UserEvent::ServoPageRequest { tab, page, id } => {
                let initial = self.initial_page_data(target, tab, &page);
                crate::servo_engine::answer_page(id, &initial);
            }
            #[cfg(feature = "servo-engine")]
            UserEvent::ServoNetError { tab, url, reason } => {
                eprintln!("[servo] could not load {url}: {}", reason.trim());
                let status = crate::nav_errors::servo_error_status(&reason);
                self.show_error_page(tab, &url, status);
            }
            #[cfg(feature = "servo-engine")]
            UserEvent::ServoNewWebView { tab } => self.open_servo_popup(tab),
            #[cfg(feature = "servo-engine")]
            UserEvent::EngineChanged { tab } => {
                if let Some(wid) = self.window_of_tab(tab) {
                    if let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(tab)) {
                        t.refresh_nav_state();
                        if let Some(u) = t.engine.url()
                            && t.error_url.is_none()
                            && !u.starts_with("data:")
                        {
                            t.url = u;
                        }
                    }
                    self.after_change(wid);
                }
            }
            #[cfg(feature = "servo-engine")]
            UserEvent::EngineFavicon { tab, data } => {
                if let Some(wid) = self.window_of_tab(tab) {
                    if let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(tab)) {
                        t.favicon = Some(data);
                    }
                    self.update_bookmark_favicon(wid, tab);
                    self.push_state(wid);
                }
            }
            #[cfg(feature = "servo-engine")]
            UserEvent::EngineCrashed { tab, reason } => self.on_engine_crashed(tab, &reason),
            #[cfg(feature = "servo-engine")]
            UserEvent::LeaveInternal { tab, url } => {
                if let Some(wid) = self.window_of_tab(tab) {
                    self.navigate_tab(wid, tab, &url);
                }
            }
            #[cfg(feature = "servo-engine")]
            UserEvent::InternalPageCheck { tab, url } => {
                if self.servo_page_pending.contains(&tab)
                    && let Some(wid) = self.window_of_tab(tab)
                    && self.windows[&wid].tab(tab).is_some_and(|t| {
                        t.url == url && t.engine.kind() == crate::engine::EngineKind::Servo
                    })
                {
                    let why = format!("no pageReady after {} s", INTERNAL_PAGE_TIMEOUT.as_secs());
                    self.servo_internal_fallback(wid, tab, &url, &why);
                }
            }
            #[cfg(feature = "servo-engine")]
            UserEvent::EngineShortcut { tab, name } => {
                if let Some(wid) = self.window_of_tab(tab) {
                    self.shortcut(target, wid, &name);
                }
            }
            #[cfg(feature = "servo-engine")]
            UserEvent::EngineClicked { tab } => {
                if let Some(wid) = self.window_of_tab(tab) {
                    self.close_menu(wid);
                    self.hide_omni(wid);
                    self.hide_hovercard(wid);
                }
            }
            UserEvent::TabSuspended { tab, ok } => {
                if let Some(wid) = self.window_of_tab(tab)
                    && let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(tab))
                {
                    // It may have been shown again meanwhile (which wakes it up).
                    t.suspended = ok
                        && t.hidden_since.is_some()
                        && t.engine.wv2().is_some_and(crate::wv2::is_suspended);
                    debug_log!("[memory-saver] tab {} suspended: {}", tab, t.suspended);
                    self.push_state(wid);
                }
            }
            UserEvent::Audio {
                tab,
                playing,
                muted,
            } => {
                if let Some(wid) = self.window_of_tab(tab) {
                    if let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(tab)) {
                        t.audible = playing;
                        t.muted = muted;
                    }
                    self.push_state(wid);
                }
            }
            UserEvent::HttpsUpgrade { tab, from, to } => self.https_upgrade(tab, from, to),
            UserEvent::PageMenu(req) => self.open_page_menu(req),
            UserEvent::Screenshot { tab, png } => self.save_screenshot(tab, png),
            UserEvent::OtherInstance(r) => self.open_from_other_instance(target, r),
            UserEvent::ExtensionsListed { tab, list } => self.send_extensions(tab, list),
            UserEvent::ExtensionAdded { tab, path, result } => {
                let msg = match &result {
                    Ok(info) => {
                        self.profile_mut(false)
                            .settings
                            .extension_folders
                            .insert(info.id.clone(), path.to_string_lossy().into_owned());
                        self.profile(false).save_settings();
                        if path.starts_with(crate::extension_store::root(&self.data_dir)) {
                            crate::extension_store::clean(&self.data_dir, &info.id, Some(&path));
                        }
                        json!({"type": "extensionAdded", "ok": true, "name": info.name})
                    }
                    Err(e) => json!({"type": "extensionAdded", "ok": false, "error": e}),
                };
                self.extension_answer(tab, msg);
                self.push_extensions();
            }
            UserEvent::ExtensionChanged { tab, ok } => {
                if !ok {
                    self.send_to_tab(
                        tab,
                        json!({"type": "extensionAdded", "ok": false, "error": "That did not work"}),
                    );
                }
                self.list_extensions(tab);
            }
            UserEvent::PermissionNext { window } => self.show_permission_prompt(window),
            UserEvent::ClearedOnExit { window } => {
                let _ = std::fs::remove_file(&self.clear_marker);
                if self.windows.contains_key(&window) {
                    self.close_window(window);
                }
            }
            UserEvent::SiteDataRelist { window, tab } => self.list_site_data(window, tab),
            UserEvent::SiteDataList { tab, sites } => {
                self.send_to_tab(tab, json!({"type": "siteData", "sites": sites}));
            }
            UserEvent::PermissionRequest { tab, id, url, kind } => {
                self.on_permission_request(tab, id, &url, kind);
            }
            UserEvent::RemoteSuggestions {
                window,
                text,
                phrases,
            } => self.on_remote_suggestions(window, text, phrases),
            UserEvent::CaptureThumb { tab } => self.capture_if_visible(tab),
            UserEvent::Thumbnail { tab, data } => {
                if let Some(wid) = self.window_of_tab(tab)
                    && let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(tab))
                {
                    t.thumb = Some(data);
                }
            }
            UserEvent::TabDropLayout {
                from,
                to,
                tab,
                group,
                layout,
            } => {
                if let Some(gid) = group {
                    let ids = self.group_tabs(from, gid);
                    let (Some(w), Some(dw)) = (self.windows.get(&from), self.windows.get(&to))
                    else {
                        return;
                    };
                    let Some(g) = w.groups.iter().find(|g| g.id == gid).cloned() else {
                        return;
                    };
                    let index =
                        layout.map_or(dw.tabs.len(), |l| dw.group_zone(gid, &l).index);
                    let active = w.active_tab().map(|t| t.id);
                    self.move_group_to_window(from, to, g, &ids, index, active);
                    return;
                }
                let pinned = self
                    .windows
                    .get(&from)
                    .and_then(|w| w.tab(tab))
                    .is_some_and(|t| t.pinned);
                let zone = layout
                    .as_ref()
                    .and_then(|l| self.windows.get(&to).map(|w| w.drop_zone(tab, pinned, l)));
                let (index, group) = zone.map_or((usize::MAX, None), |d| (d.index, d.group));
                self.move_tab_to_window(from, to, tab, index, group);
            }
            UserEvent::TitleChanged { tab, title } => {
                if let Some(wid) = self.window_of_tab(tab) {
                    if let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(tab)) {
                        t.title = title;
                    }
                    self.update_history(wid, tab, false);
                    self.after_change(wid);
                }
            }
            UserEvent::Navigating { tab, url } => {
                if let Some(wid) = self.window_of_tab(tab) {
                    if let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(tab))
                        && !url.starts_with("javascript:")
                    {
                        t.loading = true;
                        // A new page: its pop-ups are its own.
                        t.blocked_popups.clear();
                        t.readerable = false;
                        t.reader = false;
                    }
                    self.after_change(wid);
                }
            }
            UserEvent::NewWindowRequest { tab, url } => {
                if let Some(wid) = self.window_of_tab(tab) {
                    let private = self.is_private(wid);
                    let request = crate::wv2::take_new_window(tab, &url);
                    let user = request.as_ref().map(|r| r.user);
                    let opener = self.windows[&wid]
                        .tab(tab)
                        .map_or_default(|t| t.url.clone());
                    let allowed = url_util::site_key(&opener).is_some_and(|s| {
                        self.profile(private).settings.popups_allowed.contains(&s)
                    });
                    if crate::popups::should_block(user, allowed) {
                        if let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(tab)) {
                            crate::popups::remember(&mut t.blocked_popups, &url);
                        }
                        self.after_change(wid);
                        return;
                    }
                    let idx = self.windows[&wid].tab_index(tab).map(|i| i + 1);
                    // A WebView2 tab answers the request (keeps `window.opener`); else it is dropped.
                    self.new_window = request;
                    self.create_tab(wid, &url, idx, true);
                    self.new_window = None;
                }
            }
            UserEvent::StoreFetched { tab, id, result } => self.store_fetched(tab, &id, result),
            UserEvent::UpdateChecked { tab, result } => {
                let text = match &result {
                    Ok(Some(u)) => format!(
                        "Ferrix {} is ready to download. Ferrix closes to install it and then opens again.",
                        u.version
                    ),
                    Ok(None) => "You have the newest version.".to_string(),
                    Err(e) => format!("Could not check for updates ({e})."),
                };
                self.update = result.ok().flatten();
                self.send_update(tab, &text, false);
            }
            UserEvent::PasswordsUnlocked { tab, result } => {
                let text = match result {
                    Ok(true) => self.export_passwords(tab),
                    Ok(false) => None,
                    Err(why) => Some(format!("Nothing was exported: {why}.")),
                };
                if let Some(text) = text {
                    self.send_to_tab(tab, json!({"type": "passwordsExported", "text": text}));
                }
            }
            UserEvent::UpdateDownloaded { tab, result } => {
                match result.and_then(|p| crate::update::start(&p).map_err(|e| e.to_string())) {
                    // The installer waits for Ferrix to close.
                    Ok(()) => {
                        self.send_update(tab, "Installing\u{2026}", true);
                        let all: Vec<WindowId> = self.windows.keys().copied().collect();
                        for wid in all {
                            self.close_window(wid);
                        }
                    }
                    Err(e) => {
                        let text = format!("The update did not work ({e}). Nothing was changed.");
                        self.send_update(tab, &text, false);
                    }
                }
            }
            UserEvent::PageFullscreen { tab, on } => {
                if let Some(wid) = self.window_of_tab(tab)
                    && let Some(w) = self.windows.get_mut(&wid)
                {
                    let active = w.active_tab().map(|t| t.id) == Some(tab);
                    if on && active && !w.fullscreen {
                        w.page_fullscreen = Some(tab);
                        self.toggle_fullscreen(wid);
                    } else if !on && w.page_fullscreen == Some(tab) {
                        // (A video in an F11 window goes back to F11.)
                        self.toggle_fullscreen(wid);
                    }
                }
            }
            UserEvent::CloseRequest { tab } => {
                if let Some(wid) = self.window_of_tab(tab) {
                    self.close_tab(wid, tab);
                }
            }
            UserEvent::Download(ev) => self.on_download(ev),
            UserEvent::Automation(cmd) => self.automation(target, cmd),
        }
    }

    fn focused_window(&self) -> Option<WindowId> {
        self.last_focused
            .filter(|w| self.windows.contains_key(w))
            .or_else(|| self.windows.keys().next().copied())
    }

    /// Execute a test-automation command (see automation.rs).
    fn automation(&mut self, target: &EventLoopWindowTarget<UserEvent>, cmd: automation::Command) {
        use automation::Command as C;
        debug_log!("[automation] {cmd:?}");
        let Some(wid) = self.focused_window() else {
            automation::log("no window");
            return;
        };
        match cmd {
            C::Chrome(js) => {
                let w = &self.windows[&wid];
                let label = js.clone();
                let _ = w.chrome.evaluate_script_with_callback(&js, move |r| {
                    automation::log(&format!("chrome {label} => {r}"));
                });
            }
            C::MouseTo(ms, js) => {
                let w = &self.windows[&wid];
                let sf = w.window.scale_factor();
                let origin = w.window.inner_position().unwrap_or_default();
                let label = js.clone();
                let _ = w.chrome.evaluate_script_with_callback(&js, move |r| {
                    let Ok([x, y]) = serde_json::from_str::<[f64; 2]>(&r) else {
                        automation::log(&format!("mouse to {label} => bad point {r}"));
                        return;
                    };
                    let (sx, sy) = (
                        origin.x + (x * sf).round() as i32,
                        origin.y + (y * sf).round() as i32,
                    );
                    automation::log(&format!(
                        "mouse to {label} => client {x},{y} screen {sx},{sy}"
                    ));
                    std::thread::spawn(move || crate::real_input::glide(sx, sy, ms));
                });
            }
            C::Record(out, ms, js) => {
                let w = &self.windows[&wid];
                let sf = w.window.scale_factor();
                let o = w.window.inner_position().unwrap_or_default();
                let _ = w.chrome.evaluate_script_with_callback(&js, move |r| {
                    let Ok([x, y, cw, ch]) = serde_json::from_str::<[f64; 4]>(&r) else {
                        automation::log(&format!("record {out} => bad region {r}"));
                        return;
                    };
                    let px = |v: f64| (v * sf).round() as i32;
                    let args = [
                        "-Out".to_string(),
                        out.clone(),
                        "-Ms".into(),
                        ms.to_string(),
                        "-X".into(),
                        (o.x + px(x)).to_string(),
                        "-Y".into(),
                        (o.y + px(y)).to_string(),
                        "-W".into(),
                        px(cw).max(1).to_string(),
                        "-H".into(),
                        px(ch).max(1).to_string(),
                    ];
                    let out = out.clone();
                    std::thread::spawn(move || {
                        let r = std::process::Command::new("powershell")
                            .args([
                                "-NoProfile",
                                "-ExecutionPolicy",
                                "Bypass",
                                "-File",
                                "tools/record.ps1",
                            ])
                            .args(&args)
                            .output();
                        automation::log(&format!(
                            "record {out}: {}",
                            r.map_or_else(
                                |e| e.to_string(),
                                |o| String::from_utf8_lossy(&o.stdout).trim().to_string()
                            )
                        ));
                    });
                });
            }
            C::Popup(js) => match self.windows[&wid].popup.as_ref() {
                Some(p) => {
                    let label = js.clone();
                    let _ = p.evaluate_script_with_callback(&js, move |r| {
                        automation::log(&format!("popup {label} => {r}"));
                    });
                }
                None => automation::log(&format!("popup {js} => (no popup)")),
            },
            C::Page(js) => {
                if let Some(t) = self.windows[&wid].active_tab() {
                    let label = js.clone();
                    t.engine.eval_with_result(
                        &js,
                        Box::new(move |r| automation::log(&format!("page {label} => {r}"))),
                    );
                }
            }
            C::Shortcut(name) => self.shortcut(target, wid, &name),
            C::Msg(body) => match Msg::parse(&body) {
                // Menu actions normally come from the popup webview.
                Some((Msg::MenuAction { .. } | Msg::MenuClose, _)) => {
                    self.handle_user_event(target, UserEvent::PopupIpc { window: wid, body });
                }
                Some((m, _)) => self.handle_msg(target, wid, None, m),
                None => automation::log(&format!("bad msg {body}")),
            },
            C::Dump => automation::log(&format!("dump {}", self.debug_state())),
            C::Click(right, x, y) => {
                if let Some(t) = self.windows[&wid].active_tab() {
                    let button = if right { "right" } else { "left" };
                    #[cfg(feature = "servo-engine")]
                    if let Some(s) = t.engine.servo() {
                        // Real window messages through the tab's input handling.
                        s.post_click(right, x, y);
                    }
                    for kind in ["mousePressed", "mouseReleased"] {
                        let p = json!({"type": kind, "x": x, "y": y, "button": button, "clickCount": 1});
                        if let Some(wv) = t.engine.wv2() {
                            crate::wv2::cdp(wv, "Input.dispatchMouseEvent", &p.to_string());
                        }
                    }
                }
            }
            C::Type(text) => {
                if let Some(t) = self.windows[&wid].active_tab() {
                    #[cfg(feature = "servo-engine")]
                    if let Some(s) = t.engine.servo() {
                        s.post_text(&text);
                    }
                    let p = json!({"text": text});
                    if let Some(wv) = t.engine.wv2() {
                        crate::wv2::cdp(wv, "Input.insertText", &p.to_string());
                    }
                }
            }
            C::MoveWindow(x, y) => {
                let w = &self.windows[&wid];
                w.window.set_maximized(false);
                w.window
                    .set_outer_position(tao::dpi::LogicalPosition::new(x, y));
            }
            C::Log(t) => automation::log(&format!("---- {t}")),
            #[cfg(feature = "servo-engine")]
            C::Key(vk) => {
                if let Some(s) = self.windows[&wid]
                    .active_tab()
                    .and_then(|t| t.engine.servo())
                {
                    s.post_key(vk);
                }
            }
            #[cfg(feature = "servo-engine")]
            C::Wheel(x, y, notches) => {
                if let Some(s) = self.windows[&wid]
                    .active_tab()
                    .and_then(|t| t.engine.servo())
                {
                    s.post_wheel(x, y, notches);
                }
            }
            #[cfg(feature = "servo-engine")]
            C::ServoCrash => {
                if let Some(id) = self.windows[&wid].active_tab().map(|t| t.id) {
                    self.on_engine_crashed(id, "simulated by automation");
                }
            }
            #[cfg(feature = "servo-engine")]
            C::OverlayServo(png) => {
                if let Some(s) = self.windows[&wid]
                    .active_tab()
                    .and_then(|t| t.engine.servo())
                {
                    s.overlay_into_screenshot(png);
                }
            }
            C::Quit => {
                let ids: Vec<_> = self.windows.keys().copied().collect();
                for id in ids {
                    self.close_window(id);
                }
            }
        }
    }

    /// Snapshot of the whole browser state for automation/debugging.
    pub fn debug_state(&self) -> serde_json::Value {
        let windows: Vec<_> = self
            .windows
            .iter()
            .map(|(id, w)| {
                json!({
                    "id": format!("{id:?}"),
                    "focused": Some(*id) == self.last_focused,
                    "private": w.private,
                    "fullscreen": w.fullscreen,
                    "title": w.window.title(),
                    "chromeHeight": w.chrome_height(),
                    "menuOpen": w.popup.is_some(),
                    "hovercard": w.hovercard_tab,
                    "security": w.active_tab().map(|t| self.security_of(w.private, t).id()),
                    "omni": w.omni_rows.iter().map(|r| format!("{}:{}", r.kind.id(), r.target)).collect::<Vec<_>>(),
                    "maximized": w.window.is_maximized(),
                    "verticalTabs": w.vertical_tabs,
                    "outer": [w.window.outer_size().width, w.window.outer_size().height],
                    "find": {"open": w.find.open, "query": w.find.query, "count": w.find.count, "index": w.find.index},
                    "active": w.tabs.active_index(),
                    "tabs": w.tabs.iter().map(|t| json!({
                        "id": t.id, "url": t.url, "display": t.display_url(), "title": t.display_title(),
                        "blocked": self.blocker.blocked_count(t.id),
                        "popupsBlocked": t.blocked_popups,
                        "favicon": t.favicon, "loading": t.loading, "zoom": t.zoom,
                        "thumb": t.thumb.as_ref().map(String::len),
                        "canBack": t.can_back, "canForward": t.can_forward,
                        "pinned": t.pinned, "muted": t.muted, "audible": t.audible,
                        "suspended": t.suspended, "formDirty": t.form_dirty,
                        "devtools": t.engine.devtools_open(),
                        "engine": t.engine.kind(),
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({ "windows": windows, "blockerReady": self.blocker.ready() })
    }

    fn on_page_load(&mut self, tab: TabId, started: bool, url: String) {
        let Some(wid) = self.window_of_tab(tab) else {
            return;
        };
        // A Servo tab starting one of Ferrix's own pages: watch that it reports `pageReady`.
        #[cfg(feature = "servo-engine")]
        if started
            && url_util::is_internal(&url)
            && self.windows[&wid]
                .tab(tab)
                .is_some_and(|t| t.engine.kind() == crate::engine::EngineKind::Servo)
        {
            self.servo_page_pending.insert(tab);
            let proxy = self.proxy.clone();
            let url = url.clone();
            std::thread::spawn(move || {
                std::thread::sleep(INTERNAL_PAGE_TIMEOUT);
                let _ = proxy.send_event(UserEvent::InternalPageCheck { tab, url });
            });
        }
        if !started {
            crate::perf::mark(crate::perf::Mark::FirstPage);
            // Take the hover-card picture once the page had a moment to paint.
            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(900));
                let _ = proxy.send_event(UserEvent::CaptureThumb { tab });
            });
        }
        let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(tab)) else {
            return;
        };
        if started {
            // A new document: typed form input of the old one is gone.
            t.form_dirty = false;
        }
        // Our error page is loaded as an HTML string (WebView2: about:blank, Servo: a data: URL);
        // the tab keeps showing the address that failed.
        let error_page = t.error_url.is_some()
            && (url.is_empty() || url.starts_with("about:") || url.starts_with("data:text/html"));
        if t.error_pending && !error_page {
            // The end of the navigation the error page replaces (a cancelled one reports
            // the previous address): not a new page.
            return;
        }
        if error_page && started {
            t.error_pending = false;
        }
        if error_page {
            t.loading = started;
            t.refresh_nav_state();
            self.after_change(wid);
            return;
        }
        t.error_url = None;
        t.cert_error = false;
        if started && !url.is_empty() {
            let bg = self.page_background(wid, &url);
            if let Some(t) = self
                .windows
                .get(&wid)
                .and_then(|w| w.tabs.iter().find(|t| t.id == tab))
            {
                t.engine.set_background_color(bg);
            }
        }
        let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(tab)) else {
            return;
        };
        if !url.is_empty() {
            if t.url != url {
                t.favicon = None;
            }
            t.url = url.clone();
        }
        t.loading = started;
        t.refresh_nav_state();
        if !started && t.favicon.is_none() {
            t.favicon = url_util::default_favicon(&url);
        }
        if !started {
            self.update_history(wid, tab, true);
            // Re-run an open search on the newly loaded page.
            let w = &self.windows[&wid];
            if w.find.open
                && !w.find.query.is_empty()
                && w.active_tab().is_some_and(|t| t.id == tab)
            {
                let q = w.find.query.clone();
                self.run_find(wid, &q, true, true);
            }
        }
        self.after_change(wid);
    }

    /// Pin or unpin a tab (pinned tabs move to the end of the pinned section,
    /// unpinned ones to the start of the rest).
    fn set_pinned(&mut self, wid: WindowId, id: TabId, pin: bool) {
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(from) = w.tab_index(id) else {
            return;
        };
        if w.tabs.get(from).is_some_and(|t| t.pinned == pin) {
            return;
        }
        let pinned_before = w.pinned_count();
        if let Some(t) = w.tab_mut(id) {
            t.pinned = pin;
            t.group = None;
        }
        let to = if pin {
            pinned_before
        } else {
            pinned_before - 1
        };
        w.tabs.move_tab(from, to);
        self.after_change(wid);
    }

    /// Actions of the tab context menu (and the tab's sound button).
    fn tab_action(
        &mut self,
        target: &EventLoopWindowTarget<UserEvent>,
        wid: WindowId,
        id: TabId,
        verb: &str,
    ) {
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        let Some(idx) = w.tab_index(id) else {
            return;
        };
        let (url, muted, group) = {
            let t = w.tabs.get(idx).expect("index from tab_index");
            (t.url.clone(), t.muted, t.group)
        };
        match verb {
            "newRight" => {
                let nt = url_util::internal_to_real(NEW_TAB_URL);
                if let Some(nid) = self.create_tab(wid, &nt, Some(idx + 1), true) {
                    self.inherit_group(wid, nid, group);
                }
            }
            "reload" => {
                if let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(id)) {
                    t.loading = true;
                    t.engine.reload();
                }
                self.after_change(wid);
            }
            "duplicate" => {
                let u = self.windows[&wid]
                    .tabs
                    .get(idx)
                    .map(|t| t.error_url.clone().unwrap_or(url.clone()));
                if let Some(u) = u
                    && let Some(nid) = self.create_tab(wid, &u, Some(idx + 1), true)
                {
                    self.inherit_group(wid, nid, group);
                }
            }
            "newGroup" => {
                self.next_group_id += 1;
                let gid = self.next_group_id;
                if let Some(w) = self.windows.get_mut(&wid) {
                    let color = crate::tab_groups::next_color(&w.groups);
                    w.groups.push(TabGroup {
                        id: gid,
                        name: String::new(),
                        color,
                        collapsed: false,
                    });
                }
                self.set_tab_group(wid, id, Some(gid));
                // Let the user name it right away: the shell opens the editor at the label.
                if let Some(w) = self.windows.get_mut(&wid) {
                    w.chrome_js(format!("rb.editGroup({gid})"));
                }
            }
            "ungroup" => self.set_tab_group(wid, id, None),
            v if v.starts_with("toGroup-") => {
                if let Ok(gid) = v["toGroup-".len()..].parse() {
                    self.set_tab_group(wid, id, Some(gid));
                }
            }
            v if v.starts_with("sendTo-") => {
                let title = self.windows[&wid].tabs.get(idx).map_or_else(String::new, |t| t.title.clone());
                self.send_tab_to(wid, &v["sendTo-".len()..], &url, &title);
            }
            "pin" => self.set_pinned(wid, id, true),
            "unpin" => self.set_pinned(wid, id, false),
            "toggleMute" | "mute" | "unmute" => {
                let m = match verb {
                    "mute" => true,
                    "unmute" => false,
                    _ => !muted,
                };
                if let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(id)) {
                    if let Some(wv) = t.engine.wv2() {
                        crate::wv2::set_muted(wv, m);
                    }
                    t.muted = m;
                }
                self.push_state(wid);
            }
            "close" => self.close_tab(wid, id),
            "reopenServo" => self.switch_engine(wid, id, crate::engine::EngineKind::Servo),
            "reopenWebView2" => self.switch_engine(wid, id, crate::engine::EngineKind::WebView2),
            "closeOthers" | "closeRight" => {
                // Pinned tabs are kept, as they are meant to stay open.
                let ids: Vec<TabId> = self.windows[&wid]
                    .tabs
                    .iter()
                    .enumerate()
                    .filter(|(i, t)| !t.pinned && t.id != id && (verb == "closeOthers" || *i > idx))
                    .map(|(_, t)| t.id)
                    .collect();
                if verb == "closeOthers"
                    && let Some(i) = self.windows[&wid].tab_index(id)
                {
                    self.activate_index(wid, i);
                }
                for t in ids {
                    self.close_tab(wid, t);
                }
            }
            "moveToNewWindow" => {
                if let Some(w) = self.windows.get(&wid) {
                    let sf = w.window.scale_factor();
                    if let Ok(p) = w.window.outer_position() {
                        let p = p.to_logical::<f64>(sf);
                        self.detach_tab(target, wid, id, p.x + 160.0, p.y + 80.0);
                    }
                }
            }
            _ => eprintln!("[tabs] unknown action {verb}"),
        }
    }

    /// Capture a tab's page (asynchronously) as its hover-card picture.
    fn capture_thumb(&self, tab: TabId, engine: &dyn crate::engine::Engine) {
        if self
            .windows
            .values()
            .any(|w| w.private && w.tab(tab).is_some())
        {
            // Private tabs keep no pictures of their pages.
            return;
        }
        let proxy = self.proxy.clone();
        // As wide as the card shows it, in device pixels (sharp on high-DPI screens).
        let scale = self
            .window_of_tab(tab)
            .and_then(|wid| self.windows.get(&wid))
            .map_or(1.0, |w| w.window.scale_factor());
        let width = ((HOVERCARD_W - 2.0 * HOVERCARD_INSET) * scale).ceil() as u32;
        engine.thumbnail(
            width,
            Box::new(move |data| {
                if let Some(data) = data {
                    let _ = proxy.send_event(UserEvent::Thumbnail { tab, data });
                }
            }),
        );
    }

    /// Capture a tab's picture when it is the active (visible) tab of its window.
    fn capture_if_visible(&self, tab: TabId) {
        if let Some(t) = self
            .window_of_tab(tab)
            .and_then(|wid| self.windows.get(&wid))
            .and_then(|w| w.active_tab())
            .filter(|t| t.id == tab && !t.loading)
        {
            self.capture_thumb(t.id, t.engine.as_ref());
        }
    }

    fn hide_hovercard(&mut self, wid: WindowId) {
        if let Some(w) = self.windows.get_mut(&wid)
            && w.hovercard_tab.take().is_some()
            && let Some(c) = &w.hovercard
        {
            c.set_visible(false);
        }
    }

    /// Show the hover card for tab `id` with its top-left corner at client (`x`, `y`),
    /// or hide it (`id` = None).
    fn show_hovercard(&mut self, wid: WindowId, id: Option<TabId>, x: f64, y: f64) {
        let Some(id) = id else {
            self.hide_hovercard(wid);
            return;
        };
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        if w.popup.is_some() {
            return;
        }
        let Some(t) = w.tab(id) else {
            self.hide_hovercard(wid);
            return;
        };
        let active = w.active_tab().map(|a| a.id) == Some(id);
        // The page on screen needs no picture; another tab shows its last picture, or (suspended,
        // never loaded, private) a plain placeholder with its icon and site.
        let thumb = if active { None } else { t.thumb.clone() };
        let placeholder = !active && thumb.is_none();
        let group = t
            .group
            .and_then(|g| w.groups.iter().find(|x| x.id == g))
            .map(|g| json!({ "name": g.name, "color": g.color }));
        let url = t.display_url();
        let state = json!({
            "title": t.display_title(),
            "url": url,
            "host": url_util::host_for_display(&url),
            "secure": url.starts_with("https://") || url.starts_with("ferrix://"),
            "audible": t.audible,
            "muted": t.muted,
            "group": group,
            "id": id,
            "thumb": thumb,
            "placeholder": placeholder,
            "favicon": t.favicon,
            "dark": self.is_dark(wid),
            "private": w.private,
        });
        // Until the card reports its height (size_hovercard): the tallest it can be.
        let height = HOVERCARD_TEXT_H + HOVERCARD_THUMB_H;
        let size = w
            .window
            .inner_size()
            .to_logical::<f64>(w.window.scale_factor());
        let left = x.clamp(0.0, (size.width - HOVERCARD_W - 4.0).max(0.0));
        let top = y.clamp(0.0, (size.height - height - 4.0).max(0.0));
        let sf = w.window.scale_factor();
        let script = js_call("show", &state);
        if w.hovercard.is_none() {
            let html = crate::internal_pages::compose(HOVERCARD_HTML)
                .replace("__STATE__", &state.to_string());
            let card = self.build_overlay(wid, html, true);
            match card {
                Ok(c) => {
                    if let Some(w) = self.windows.get_mut(&wid) {
                        w.hovercard = Some(c);
                    }
                }
                Err(e) => {
                    eprintln!("[hovercard] failed: {e}");
                    return;
                }
            }
        }
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        w.hovercard_tab = Some(id);
        if let Some(c) = &w.hovercard {
            // Moving from one tab's card to the next: it stays up and only its content and size
            // change. A hidden card is shown when it reports its size, so it never shows the
            // previous tab's content or a wrong size.
            let (_, _, _, h) = c.rect();
            c.place(sf, left, top, HOVERCARD_W, h);
            let _ = c.evaluate_script(&script);
        }
    }

    /// The hover card for `id` is laid out at `h` CSS px: fit the window to it and show it.
    fn size_hovercard(&mut self, wid: WindowId, id: u64, h: f64) {
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        if w.hovercard_tab != Some(id) || w.popup.is_some() {
            return;
        }
        if let Some(c) = &w.hovercard {
            let (x, y, width, _) = c.rect();
            c.place(w.window.scale_factor(), x, y, width, h.ceil().max(1.0));
            c.set_visible(true);
        }
    }

    /// A child webview drawn over the page (hover card, suggestions) that does not take
    /// the focus when shown. `ipc`: its messages go to the popup message handler.
    fn build_overlay(
        &mut self,
        wid: WindowId,
        html: String,
        ipc: bool,
    ) -> wry::Result<crate::float::Floating> {
        let private = self.windows[&wid].private;
        let background = self.popup_background(wid);
        let owner = self.windows[&wid].hwnd();
        let mut b = Self::builder(
            &mut self.web_context,
            &mut self.private_context,
            &self.envs,
            private,
        )
        // Same for every webview: they share one engine environment (ferrix://extensions).
        .with_browser_extensions_enabled(true)
        .with_html(crate::float::mark_document(&html))
        .with_visible(false)
        .with_focused(false)
        .with_navigation_handler(|url| !(url.starts_with("http") || url.starts_with("file")))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_default_context_menus(false)
        .with_browser_accelerator_keys(false)
        .with_hotkeys_zoom(false)
        .with_incognito(private)
        // Opaque, in its own window: Windows draws the corners and the shadow (float.rs).
        .with_background_color(background);
        if ipc {
            let proxy = self.proxy.clone();
            b = b.with_ipc_handler(move |req| {
                let _ = proxy.send_event(UserEvent::PopupIpc {
                    window: wid,
                    body: req.into_body(),
                });
            });
        }
        crate::float::Floating::new(owner, false, |host| b.build_as_child(host))
    }

    /// The first-paint color of a popup's webview: the panel's surface (theme.css --surface).
    fn popup_background(&self, wid: WindowId) -> (u8, u8, u8, u8) {
        if self.windows.get(&wid).is_some_and(|w| w.private) {
            (0x15, 0x29, 0x2E, 255)
        } else if self.is_dark(wid) {
            (0x1F, 0x23, 0x26, 255)
        } else {
            (0xFF, 0xFF, 0xFF, 255)
        }
    }

    fn hide_omni(&mut self, wid: WindowId) {
        if let Some(w) = self.windows.get_mut(&wid)
            && !w.omni_rows.is_empty()
        {
            w.omni_rows.clear();
            if let Some(o) = &w.omni {
                o.set_visible(false);
                let _ = o.evaluate_script("hidden()");
            }
        }
    }

    /// Tiles and search engine name for a new tab page.
    fn send_newtab_data(&mut self, wid: WindowId, tab: TabId) {
        let p = self.profile(self.is_private(wid));
        let tiles = p.history.top_sites(8, &p.settings.newtab_hidden);
        let msg = json!({
            "type": "newtab",
            "engineName": p.settings.search_engine.name(),
            "tiles": tiles,
            "hidden": p.settings.newtab_hidden.len(),
            "blockerOn": p.settings.block_ads,
            "blockedWeek": self.blocker.blocked_week(crate::blocker::today()),
            "background": if p.settings.newtab_background == "plain" { "plain" } else { "sunset" },
            "animated": p.settings.newtab_animated,
        });
        self.send_to_tab(tab, msg);
    }

    /// Re-send the tiles to every open new tab page of this profile.
    fn refresh_newtabs(&mut self, private: bool) {
        let tabs: Vec<(WindowId, TabId)> = self
            .windows
            .iter()
            .filter(|(_, w)| w.private == private)
            .flat_map(|(wid, w)| {
                w.tabs
                    .iter()
                    .filter(|t| url_util::internal_page_name(&t.url).as_deref() == Some("newtab"))
                    .map(|t| (*wid, t.id))
            })
            .collect();
        for (wid, tab) in tabs {
            self.send_newtab_data(wid, tab);
        }
    }

    /// Suggestions for the new tab page's search box (no inline completion there).
    fn send_ntp_suggestions(&mut self, wid: WindowId, tab: TabId, text: &str) {
        // History rows only ever go to the new tab page itself.
        let on_newtab = self
            .windows
            .get(&wid)
            .and_then(|w| w.tab(tab))
            .is_some_and(|t| url_util::internal_page_name(&t.url).as_deref() == Some("newtab"));
        if !on_newtab {
            return;
        }
        let private = self.is_private(wid);
        let remote = self.cached_remote(wid, text);
        let sugg = self.omni_suggest(private, text, &remote, false);
        let rows: Vec<_> = sugg
            .rows
            .iter()
            .map(|r| {
                json!({
                    "kind": r.kind.id(), "title": r.title, "url": r.url,
                    "target": r.target, "favicon": r.favicon,
                })
            })
            .collect();
        self.send_to_tab(
            tab,
            json!({"type": "ntpSuggest", "text": text, "rows": rows}),
        );
    }

    /// Pages the user knows, for address bar suggestions: history (most recent first),
    /// then bookmarks that are not in the history.
    fn omni_suggest(
        &self,
        private: bool,
        text: &str,
        remote: &[String],
        complete: bool,
    ) -> crate::omnibox::Suggestions {
        use crate::omnibox::Known;
        let p = self.profile(private);
        let mut known: Vec<Known> = p
            .history
            .entries()
            .iter()
            .map(|e| Known {
                url: &e.url,
                title: &e.title,
                visits: e.visit_count,
                bookmarked: p.bookmarks.is_bookmarked(&e.url),
                favicon: e.favicon.as_deref(),
            })
            .collect();
        let in_history: std::collections::HashSet<&str> =
            p.history.entries().iter().map(|e| e.url.as_str()).collect();
        known.extend(
            p.bookmarks
                .items()
                .iter()
                .filter(|b| !in_history.contains(b.url.as_str()))
                .map(|b| Known {
                    url: &b.url,
                    title: &b.title,
                    visits: 0,
                    bookmarked: true,
                    favicon: b.favicon.as_deref(),
                }),
        );
        crate::omnibox::suggest(text, &known, remote, p.settings.search_engine, complete)
    }

    /// The address bar text changed: send the suggestions to the UI (for the keyboard
    /// and the inline completion) and show them in the dropdown under the address bar.
    #[allow(clippy::too_many_arguments)]
    fn omni_input(
        &mut self,
        wid: WindowId,
        text: &str,
        x: f64,
        y: f64,
        width: f64,
        complete: bool,
        refresh: bool,
    ) {
        let private = self.is_private(wid);
        let dark = self.is_dark(wid);
        let remote = self.cached_remote(wid, text);
        let sugg = self.omni_suggest(private, text, &remote, complete);
        let engine_name = self.profile(private).settings.search_engine.name();
        let rows: Vec<_> = sugg
            .rows
            .iter()
            .map(|r| {
                json!({
                    "kind": r.kind.id(), "title": r.title, "url": r.url,
                    "target": r.target, "favicon": r.favicon,
                })
            })
            .collect();
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        w.chrome_js(js_call(
            "rb.omniRows",
            &json!({ "text": text, "rows": rows, "inline": sugg.inline, "refresh": refresh }),
        ));
        if sugg.rows.is_empty() || w.popup.is_some() {
            self.hide_omni(wid);
            return;
        }
        let height = sugg.rows.len() as f64 * OMNI_ROW_H + 2.0 * OMNI_PAD + 2.0;
        let state = json!({
            "rows": rows, "text": text.trim(),
            "dark": dark, "private": private,
            "engineName": engine_name,
        });
        if w.omni.is_none() {
            let html = crate::internal_pages::compose(OMNI_HTML).replace("__STATE__", "null");
            match self.build_overlay(wid, html, true) {
                Ok(o) => {
                    if let Some(w) = self.windows.get_mut(&wid) {
                        w.omni = Some(o);
                    }
                }
                Err(e) => {
                    eprintln!("[omnibox] failed: {e}");
                    return;
                }
            }
        }
        self.hide_hovercard(wid);
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        w.omni_rows = sugg.rows;
        if let Some(o) = &w.omni {
            o.place(w.window.scale_factor(), x, y, width, height);
            let _ = o.evaluate_script(&js_call("show", &state));
            o.set_visible(true);
        }
    }

    /// The engine's suggestions to show for `text`: the answer for exactly this text, or
    /// while that is on its way, the earlier answer's phrases that still fit.
    fn cached_remote(&self, wid: WindowId, text: &str) -> Vec<String> {
        let Some(w) = self.windows.get(&wid) else {
            return Vec::new();
        };
        if !self.profile(w.private).settings.search_suggestions
            || !crate::omnibox::wants_remote(text)
        {
            return Vec::new();
        }
        let (q, phrases) = &w.omni_remote;
        let t = text.trim().trim_start_matches('?').trim().to_lowercase();
        let q = q.to_lowercase();
        if q == t {
            return phrases.clone();
        }
        if q.is_empty() || !t.starts_with(&q) {
            return Vec::new();
        }
        phrases
            .iter()
            .filter(|p| p.to_lowercase().starts_with(&t) && p.to_lowercase() != t)
            .cloned()
            .collect()
    }

    /// Ask the search engine for suggestions (in the background, after a short pause in
    /// typing; an answer that arrives after newer input is dropped).
    fn fetch_remote_suggestions(&mut self, wid: WindowId, text: &str) {
        use std::sync::atomic::Ordering;
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        let settings = &self.profile(w.private).settings;
        let ticket = self.suggest_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let query = text.trim().trim_start_matches('?').trim().to_string();
        if !settings.search_suggestions
            || !crate::omnibox::wants_remote(text)
            || w.omni_remote.0 == query
        {
            return;
        }
        // Tests point this at the local test server.
        let url = match std::env::var("RB_SUGGEST_URL") {
            Ok(u) => u.replace("{q}", &url_util::encode_query(&query)),
            Err(_) => settings.search_engine.suggest_url(&query),
        };
        let latest = self.suggest_gen.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(120));
            if latest.load(Ordering::SeqCst) != ticket {
                return;
            }
            let ua = format!(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Ferrix/{}",
                env!("CARGO_PKG_VERSION")
            );
            match crate::net::get(&url, &ua, 3000) {
                Ok(body) => {
                    let phrases = crate::omnibox::parse_remote(&body, &query);
                    let _ = proxy.send_event(UserEvent::RemoteSuggestions {
                        window: wid,
                        text: query,
                        phrases,
                    });
                }
                Err(e) => eprintln!("[suggest] {e}"),
            }
        });
    }

    fn on_remote_suggestions(&mut self, wid: WindowId, text: String, phrases: Vec<String>) {
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        w.omni_remote = (text, phrases);
        if let Some((tab, t)) = w.ntp_query.clone() {
            self.send_ntp_suggestions(wid, tab, &t);
        }
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        // Refresh the open dropdown if it still shows (a prefix of) the same input.
        if w.omni_rows.is_empty() {
            return;
        }
        if let Some((t, x, y, width, complete)) = w.omni_query.clone() {
            self.omni_input(wid, &t, x, y, width, complete, true);
        }
    }

    /// Tab search popup (Ctrl+Shift+A), centered under the toolbar.
    fn toggle_tab_search(&mut self, wid: WindowId) {
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        if w.popup.is_some() {
            let was_search = self.tab_search_open == Some(wid);
            self.close_menu(wid);
            if was_search {
                return;
            }
        } else if self.tab_search_closed == Some(wid)
            && w.popup_closed_at
                .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(300))
        {
            // The click on the toolbar button blurred (and closed) the popup.
            return;
        }
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        let width = w
            .window
            .inner_size()
            .to_logical::<f64>(w.window.scale_factor())
            .width;
        let results = self.tab_search_json(wid, "");
        let count = |k: &str| results[k].as_array().map_or(0, Vec::len);
        let (open, closed) = (count("open"), count("closed"));
        // Fit the initial list (search box, section headings, rows), within limits.
        let height = (62.0
            + 30.0 * f64::from(u8::from(open > 0) + u8::from(closed > 0))
            + 44.0 * (open + closed) as f64
            + 10.0)
            .clamp(220.0, TAB_SEARCH_H);
        let state = json!({
            "dark": self.is_dark(wid),
            "private": w.private,
            "results": results,
        });
        let html = crate::internal_pages::compose(TAB_SEARCH_HTML)
            .replace("__STATE__", &state.to_string());
        let x = ((width - TAB_SEARCH_W) / 2.0).max(0.0);
        self.open_popup(wid, html, x, 46.0, TAB_SEARCH_W, height, false);
        if self.windows.get(&wid).is_some_and(|w| w.popup.is_some()) {
            self.tab_search_open = Some(wid);
        }
    }

    /// Open tabs (this window first, then the other windows of the same kind) and recently
    /// closed tabs that match `query`, best first.
    fn tab_search_json(&self, wid: WindowId, query: &str) -> serde_json::Value {
        let Some(cur) = self.windows.get(&wid) else {
            return json!({});
        };
        let private = cur.private;
        let mut order: Vec<&BrowserWindow> = vec![cur];
        order.extend(
            self.windows
                .iter()
                .filter(|(id, w)| **id != wid && w.private == private)
                .map(|(_, w)| w),
        );
        let mut open = Vec::new();
        for (wi, w) in order.iter().enumerate() {
            let active = w.active_tab().map(|t| t.id);
            for t in w.tabs.iter() {
                let group = t
                    .group
                    .and_then(|g| w.groups.iter().find(|x| x.id == g))
                    .map(|g| json!({ "name": g.name, "color": g.color }));
                open.push((
                    t.title.clone(),
                    t.display_url(),
                    json!({
                        "id": t.id,
                        "title": t.title,
                        "url": t.display_url(),
                        "favicon": t.favicon,
                        "active": wi == 0 && active == Some(t.id),
                        "otherWindow": wi > 0,
                        "group": group,
                    }),
                ));
            }
        }
        let closed: Vec<_> = self
            .closed_tabs
            .recent(private, usize::MAX)
            .into_iter()
            .map(|c| {
                let url = url_util::real_to_display(&c.url);
                (
                    c.title.clone(),
                    url.clone(),
                    json!({ "id": c.id, "title": c.title, "url": url, "favicon": c.favicon }),
                )
            })
            .collect();
        let pick = |list: &[(String, String, serde_json::Value)], max: usize| {
            let keys: Vec<(&str, &str)> = list
                .iter()
                .map(|(t, u, _)| (t.as_str(), u.as_str()))
                .collect();
            crate::tab_search::rank(query, &keys)
                .into_iter()
                .take(max)
                .map(|i| list[i].2.clone())
                .collect::<Vec<_>>()
        };
        json!({
            "query": query,
            "open": pick(&open, usize::MAX),
            "closed": pick(&closed, TAB_SEARCH_CLOSED_MAX),
        })
    }

    fn tab_search_results(&self, wid: WindowId, query: &str) {
        if let Some(p) = self.windows.get(&wid).and_then(|w| w.popup.as_ref()) {
            let _ = p.evaluate_script(&js_call("showResults", &self.tab_search_json(wid, query)));
        }
    }

    /// Ask the popup to search again with its current query (after a tab closed).
    fn tab_search_refresh(&self, wid: WindowId) {
        if let Some(p) = self.windows.get(&wid).and_then(|w| w.popup.as_ref()) {
            let _ = p.evaluate_script("window.refresh && window.refresh()");
        }
    }

    /// Bring a tab (in any window) to the front.
    fn focus_tab(&mut self, id: TabId) {
        let Some(owner) = self.window_of_tab(id) else {
            return;
        };
        if let Some(idx) = self.windows.get(&owner).and_then(|w| w.tab_index(id)) {
            self.activate_index(owner, idx);
        }
        if let Some(w) = self.windows.get(&owner) {
            w.window.set_minimized(false);
            w.window.set_focus();
        }
    }

    /// Put a tab (opened right next to a group member) into that group.
    fn inherit_group(&mut self, wid: WindowId, id: TabId, group: Option<GroupId>) {
        if let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(id))
            && group.is_some()
            && !t.pinned
        {
            t.group = group;
            self.after_change(wid);
        }
    }

    /// Move a tab into a group (next to its other members) or out of its group
    /// (to just after the group, so the group stays in one piece).
    fn set_tab_group(&mut self, wid: WindowId, id: TabId, group: Option<GroupId>) {
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(from) = w.tab_index(id) else {
            return;
        };
        if group.is_some_and(|g| !w.groups.iter().any(|x| x.id == g)) {
            return;
        }
        if w.tabs.get(from).is_some_and(|t| t.pinned) {
            // Pinned tabs can't be grouped: unpin first (to the start of the rest).
            let p = w.pinned_count();
            if let Some(t) = w.tab_mut(id) {
                t.pinned = false;
            }
            w.tabs.move_tab(from, p - 1);
        }
        let from = w.tab_index(id).unwrap_or(from);
        let seq = w.group_seq();
        let target = match group {
            Some(g) => crate::tab_groups::join_index(&seq, from, g),
            None => seq[from].and_then(|old| crate::tab_groups::join_index(&seq, from, old)),
        };
        if let Some(to) = target {
            w.tabs.move_tab(from, to);
        }
        if let Some(t) = w.tab_mut(id) {
            t.group = group;
            if let Some(g) = group
                && let Some(g) = w.group_mut(g)
            {
                g.collapsed = false;
            }
        }
        self.after_change(wid);
    }

    /// A tab dropped after a drag in the tab strip: move it to `index`; its group follows
    /// `tab_groups::drop_group` (inside a group's range it joins, outside it has none; `group`
    /// is what the strip showed). Pinned tabs stay among the pinned ones and never join a
    /// group. A group the tab joins opens if it was collapsed.
    fn place_tab(&mut self, wid: WindowId, id: TabId, index: usize, group: Option<GroupId>) {
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(from) = w.tab_index(id) else {
            return;
        };
        let pinned = w.tabs.get(from).is_some_and(|t| t.pinned);
        let group = group.filter(|g| !pinned && w.groups.iter().any(|x| x.id == *g));
        let old_group = w.tabs.get(from).and_then(|t| t.group);
        let to = crate::tabs::clamp_to_section(index, w.pinned_count(), w.tabs.len(), pinned);
        let mut seq = w.group_seq();
        seq.remove(from);
        let group = if pinned {
            None
        } else if group.is_some() && group == old_group && !seq.contains(&group) {
            // The group's only tab, dropped back inside its own group.
            group
        } else {
            crate::tab_groups::drop_group(&seq, to, group)
        };
        w.tabs.move_tab(from, to);
        if let Some(t) = w.tabs.get_mut(to) {
            t.group = group;
        }
        if group != old_group
            && let Some(g) = group.and_then(|g| w.group_mut(g))
        {
            g.collapsed = false;
        }
        self.after_change(wid);
    }

    /// A group dropped after a drag in the tab strip: its tabs move together to `index`,
    /// counted without them.
    fn place_group(&mut self, wid: WindowId, gid: GroupId, index: usize) {
        if let Some(w) = self.windows.get_mut(&wid)
            && let Some(from) = w.tabs.position(|t| t.group == Some(gid))
        {
            let n = w.tabs.iter().filter(|t| t.group == Some(gid)).count();
            w.tabs.move_run(from, n, index);
        }
    }

    /// A press on tab `id` (or a group's label: `group`) in the strip ended (see
    /// `Msg::TabDragEnd`). A drop in the strip is
    /// decided from the strip's layout at the release (`tab_drop`); anywhere else in the window,
    /// or after a cancel, nothing changes; outside the window the tab goes into the window under
    /// the pointer or, released far away, a new one. The keyboard focus held by the strip during
    /// the press goes to the active tab.
    #[allow(clippy::too_many_arguments)]
    fn tab_drag_end(
        &mut self,
        target: &EventLoopWindowTarget<UserEvent>,
        wid: WindowId,
        (id, group, token): (TabId, Option<GroupId>, u64),
        moved: bool,
        at: &str,
        layout: Option<crate::tab_drop::Layout>,
        (sx, sy): (f64, f64),
        far: bool,
    ) {
        if let Some(w) = self.windows.get(&wid) {
            use wry::WebViewExtWindows;
            crate::frame::send_to_bottom(w.chrome.hwnd());
        }
        let zone = match (moved, at) {
            (true, "strip") => self.windows.get(&wid).and_then(|w| {
                if let Some(gid) = group {
                    return Some(w.group_zone(gid, layout.as_ref()?));
                }
                let pinned = w.tab(id).is_some_and(|t| t.pinned);
                Some(w.drop_zone(id, pinned, layout.as_ref()?))
            }),
            _ => None,
        };
        // The strip lands the tab in the gap for this answer (or puts it back for none),
        // before the new state comes.
        if moved && let Some(w) = self.windows.get_mut(&wid) {
            w.chrome_js(format!("rb.dragDropped({token},{})", zone_json(zone)));
        }
        if moved {
            match at {
                "strip" => {
                    if let Some(d) = zone {
                        if let Some(gid) = group {
                            self.place_group(wid, gid, d.index);
                        } else {
                            self.place_tab(wid, id, d.index, d.group);
                        }
                    }
                }
                "outside" if far || self.tab_drop_target(wid, sx, sy).is_some() => {
                    self.drop_tab_outside(target, wid, (id, group), sx, sy);
                    return;
                }
                _ => {}
            }
        }
        self.focus_active(wid);
        // The strip redraws from the current state (it held still during the drag).
        self.after_change(wid);
    }

    /// Collapse or expand a group. When the active tab gets hidden, the next visible tab
    /// is activated; a group that holds every visible tab can't collapse.
    fn toggle_group(&mut self, wid: WindowId, gid: GroupId) {
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        let Some(g) = w.group_mut(gid) else {
            return;
        };
        if g.collapsed {
            g.collapsed = false;
            self.after_change(wid);
            return;
        }
        let active = w.tabs.active_index();
        let seq = w.group_seq();
        let mut switch_to = None;
        if seq.get(active).copied().flatten() == Some(gid) {
            let collapsed: Vec<GroupId> = w
                .groups
                .iter()
                .filter(|g| g.collapsed)
                .map(|g| g.id)
                .collect();
            match crate::tab_groups::activate_on_collapse(&seq, &collapsed, active, gid) {
                Some(i) => switch_to = Some(i),
                None => return,
            }
        }
        if let Some(g) = w.group_mut(gid) {
            g.collapsed = true;
        }
        match switch_to {
            Some(i) => self.activate_index(wid, i),
            None => self.after_change(wid),
        }
    }

    /// Group editor popup (name, color, actions) at client position (`x`, `y`).
    fn open_group_menu(&mut self, wid: WindowId, gid: GroupId, x: f64, y: f64) {
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        let Some(g) = w.groups.iter().find(|g| g.id == gid) else {
            return;
        };
        let state = json!({
            "group": g.json(),
            "colors": crate::tab_groups::COLORS,
            "dark": self.is_dark(wid),
            "private": w.private,
        });
        let html = crate::internal_pages::compose(GROUP_MENU_HTML)
            .replace("__STATE__", &state.to_string());
        self.close_menu(wid);
        self.open_popup(wid, html, x, y, GROUP_MENU_W, GROUP_MENU_H, false);
    }

    fn group_action(&mut self, wid: WindowId, gid: GroupId, action: &str, value: &str) {
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        if !w.groups.iter().any(|g| g.id == gid) {
            return;
        }
        let members: Vec<TabId> = w
            .tabs
            .iter()
            .filter(|t| t.group == Some(gid))
            .map(|t| t.id)
            .collect();
        let after_last = members
            .last()
            .and_then(|id| w.tab_index(*id))
            .map(|i| i + 1);
        match action {
            "rename" => {
                if let Some(g) = w.group_mut(gid) {
                    g.name = crate::tab_groups::sanitize_name(value);
                }
                self.after_change(wid);
            }
            "color" => {
                if let Some(g) = w.group_mut(gid) {
                    g.color = crate::tab_groups::sanitize_color(value);
                }
                self.after_change(wid);
            }
            "newTab" => {
                self.close_menu(wid);
                let nt = url_util::internal_to_real(NEW_TAB_URL);
                if let Some(nid) = self.create_tab(wid, &nt, after_last, true) {
                    self.inherit_group(wid, nid, Some(gid));
                }
            }
            "ungroup" => {
                for t in w.tabs.iter_mut() {
                    if t.group == Some(gid) {
                        t.group = None;
                    }
                }
                self.close_menu(wid);
                self.after_change(wid);
            }
            "close" => {
                self.close_menu(wid);
                for id in members {
                    self.close_tab(wid, id);
                }
            }
            _ => eprintln!("[groups] unknown action {action}"),
        }
    }

    /// Context menu for a tab at client position (`x`, `y`).
    fn open_tab_menu(&mut self, wid: WindowId, id: TabId, x: f64, y: f64) {
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        let Some(idx) = w.tab_index(id) else {
            return;
        };
        let t = w.tabs.get(idx).expect("index from tab_index");
        // The engine this tab's page can be reopened in (web pages only, if Servo is built in).
        let other_engine = {
            use crate::engine::EngineKind;
            let other = match t.engine.kind() {
                EngineKind::WebView2 => EngineKind::Servo,
                EngineKind::Servo => EngineKind::WebView2,
            };
            let page = t.error_url.as_deref().unwrap_or(&t.url);
            crate::engine::engine_allowed(other, page, w.private).then_some(other)
        };
        let state = json!({
            "id": id,
            "pinned": t.pinned,
            "muted": t.muted,
            "audible": t.audible,
            "hasRight": w.tabs.iter().skip(idx + 1).any(|t| !t.pinned),
            "hasOthers": w.tabs.iter().any(|o| o.id != id && !o.pinned),
            "multi": w.tabs.len() > 1,
            "group": t.group,
            "groups": w.groups.iter().map(super::tab_groups::TabGroup::json).collect::<Vec<_>>(),
            "dark": self.is_dark(wid),
            "private": w.private,
            "otherEngine": other_engine,
            "muteUnsupported": crate::engine::unsupported_reason(t.engine.kind(), t.engine.caps().mute),
            // Paired devices to send the tab to (web pages of normal windows only).
            "devices": if w.private || !url_util::is_recordable(&t.url) { vec![] } else { self.sync_devices() },
        });
        let html =
            crate::internal_pages::compose(TAB_MENU_HTML).replace("__STATE__", &state.to_string());
        // One row per group the tab can move to, plus "Remove from group".
        let rows = w
            .groups
            .iter()
            .filter(|g| Some(g.id) != t.group)
            .count()
            .min(6)
            + usize::from(t.group.is_some());
        let sends = if w.private || !url_util::is_recordable(&t.url) { 0 } else { self.sync_devices().len().min(3) };
        let h = TAB_MENU_H + 32.0 * (rows + usize::from(other_engine.is_some()) + sends) as f64;
        self.close_menu(wid);
        self.open_popup(wid, html, x, y, TAB_MENU_W, h, false);
    }

    /// Open a recently closed tab again, where it was.
    fn reopen_closed(&mut self, wid: WindowId, t: crate::closed_tabs::ClosedTab) {
        let len = self.windows.get(&wid).map_or(0, |w| w.tabs.len());
        self.create_tab(wid, &t.url, Some(t.index.min(len)), true);
        self.closed_changed(self.is_private(wid));
    }

    /// The recently closed list for UI (newest first), with display URLs.
    fn closed_json(&self, private: bool, n: usize) -> serde_json::Value {
        json!(
            self.closed_tabs
                .recent(private, n)
                .iter()
                .map(|t| json!({
                    "id": t.id,
                    "title": t.title,
                    "url": url_util::real_to_display(&t.url),
                    "favicon": t.favicon,
                    "closedAt": t.closed_at,
                }))
                .collect::<Vec<_>>()
        )
    }

    /// Refresh lists that show recently closed tabs (open history pages).
    fn closed_changed(&mut self, private: bool) {
        let tabs: Vec<TabId> = self
            .windows
            .values()
            .filter(|w| w.private == private)
            .flat_map(|w| w.tabs.iter())
            .filter(|t| url_util::internal_page_name(&t.url).as_deref() == Some("history"))
            .map(|t| t.id)
            .collect();
        let list = self.closed_json(private, 10);
        for t in tabs {
            self.send_to_tab(t, json!({"type": "closed", "items": list}));
        }
    }

    /// Right-click in a page: Ferrix's menu at the click.
    fn open_page_menu(&mut self, req: crate::page_menu::Request) {
        let Some(wid) = self.window_of_tab(req.tab) else {
            crate::wv2::finish_page_menu(req.tab, None);
            return;
        };
        let private = self.is_private(wid);
        let engine = self.profile(private).settings.search_engine.name();
        let Some(w) = self.windows.get(&wid) else {
            return;
        };
        let Some(t) = w
            .tab(req.tab)
            .filter(|t| Some(t.id) == w.active_tab().map(|a| a.id))
        else {
            crate::wv2::finish_page_menu(req.tab, None);
            return;
        };
        let entries = crate::page_menu::build(&req, engine, t.can_back, t.can_forward, private);
        let seps = entries
            .iter()
            .filter(|e| **e == crate::page_menu::Entry::Separator)
            .count();
        let height = PAGE_MENU_PAD + 32.0 * (entries.len() - seps) as f64 + 9.0 * seps as f64;
        let sf = w.window.scale_factor();
        let content = w.content_rect();
        let origin = content.position.to_logical::<f64>(sf);
        let x = origin.x + f64::from(req.x) / sf;
        let y = origin.y + f64::from(req.y) / sf;
        let state = json!({
            "items": entries.iter().map(super::page_menu::Entry::json).collect::<Vec<_>>(),
            "dark": self.is_dark(wid),
            "private": private,
        });
        let html =
            crate::internal_pages::compose(PAGE_MENU_HTML).replace("__STATE__", &state.to_string());
        self.close_menu(wid);
        self.open_popup(wid, html, x, y, PAGE_MENU_W, height, false);
        match self.windows.get_mut(&wid) {
            Some(w) if w.popup.is_some() => w.page_menu = Some(req),
            _ => crate::wv2::finish_page_menu(req.tab, None),
        }
    }

    /// A choice in the page menu.
    fn page_menu_action(
        &mut self,
        target: &EventLoopWindowTarget<UserEvent>,
        wid: WindowId,
        req: crate::page_menu::Request,
        action: &str,
    ) {
        self.focus_page(wid);
        if let Some(id) = action.strip_prefix("native:").and_then(|i| i.parse().ok()) {
            crate::wv2::finish_page_menu(req.tab, Some(id));
            return;
        }
        crate::wv2::finish_page_menu(req.tab, None);
        let next = self.windows.get(&wid).map(|w| w.tabs.active_index() + 1);
        let web = |u: &Option<String>| {
            u.clone().filter(|u| {
                u.starts_with("http://")
                    || u.starts_with("https://")
                    || u.starts_with("data:image/")
            })
        };
        match action {
            "openLinkTab" => {
                if let Some(u) = web(&req.link) {
                    self.create_tab(wid, &u, next, false);
                }
            }
            "openLinkWindow" | "openLinkPrivate" => {
                if let Some(u) = web(&req.link) {
                    self.open_window(target, action == "openLinkPrivate", vec![u]);
                }
            }
            "openImageTab" | "openMediaTab" => {
                if let Some(u) = web(&req.source) {
                    self.create_tab(wid, &u, next, false);
                }
            }
            "pictureInPicture" => {
                if let Some(t) = self.windows.get(&wid).and_then(|w| w.active_tab()) {
                    let js = crate::pip::toggle_script(Some((req.x, req.y)));
                    t.engine.eval(&js);
                }
            }
            "searchSelection" => {
                if let Some(sel) = req.selection.as_deref() {
                    let engine = self.profile(self.is_private(wid)).settings.search_engine;
                    let url = engine.search_url(
                        sel.split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .as_str(),
                    );
                    self.create_tab(wid, &url, next, true);
                }
            }
            "back" | "forward" | "reload" | "viewSource" => self.shortcut(target, wid, action),
            other => eprintln!("[page menu] unknown action {other}"),
        }
    }

    /// HTTPS-only mode: load the https address instead of the http one. An https page that
    /// sends us back to http (a redirect loop) gets the HTTPS-only warning.
    fn https_upgrade(&mut self, tab: TabId, from: String, to: String) {
        let Some(wid) = self.window_of_tab(tab) else {
            return;
        };
        let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(tab)) else {
            return;
        };
        if t.upgraded
            .as_ref()
            .is_some_and(|(prev, _)| same_host(prev, &to))
        {
            self.show_error_page(tab, &from, crate::nav_errors::HTTPS_ONLY_STATUS);
            return;
        }
        t.upgraded = Some((to.clone(), from));
        t.engine.load_url(&to);
        t.url = to;
        t.loading = true;
        t.error_pending = false;
        self.after_change(wid);
    }

    /// Replace a failed page with Ferrix's error page.
    fn show_error_page(&mut self, tab: TabId, url: &str, status: i32) {
        let Some(wid) = self.window_of_tab(tab) else {
            return;
        };
        let theme = self.page_theme(wid);
        let private = self.is_private(wid);
        let engine = self.profile(private).settings.search_engine;
        let html = crate::nav_errors::render(url, status, theme, |q| engine.search_url(q));
        let (title, _, _) = crate::nav_errors::describe(status, "");
        let Some(t) = self
            .windows
            .get_mut(&wid)
            .and_then(|w| w.tabs.find_mut(|t| t.id == tab))
        else {
            return;
        };
        t.error_url = Some(url.to_string());
        t.error_status = status;
        t.upgraded = None;
        t.error_at = Some(std::time::Instant::now());
        t.error_pending = true;
        t.cert_error =
            crate::nav_errors::classify(status) == Some(crate::nav_errors::ErrorKind::Certificate);
        if t.cert_error
            && let Some(h) = host_of(url)
        {
            self.cert_bad.insert((private, h), status);
        }
        t.url = url.to_string();
        t.title = title;
        t.favicon = None;
        t.loading = false;
        t.engine.load_html(&html);
        self.after_change(wid);
    }

    fn handle_msg(
        &mut self,
        target: &EventLoopWindowTarget<UserEvent>,
        wid: WindowId,
        from_tab: Option<TabId>,
        msg: Msg,
    ) {
        match msg {
            Msg::Ready => {
                crate::perf::mark(crate::perf::Mark::Toolbar);
                if let Some(w) = self.windows.get_mut(&wid) {
                    w.chrome_ready = true;
                    for js in std::mem::take(&mut w.pending_chrome_js) {
                        let _ = w.chrome.evaluate_script(&js);
                    }
                }
                self.push_extensions();
                let pending = self
                    .windows
                    .get_mut(&wid)
                    .map_or_default(|w| std::mem::take(&mut w.pending_tabs));
                for (i, u) in pending.iter().enumerate() {
                    self.create_tab(wid, u, None, i == 0);
                }
                if self
                    .pending_restore
                    .as_ref()
                    .is_some_and(|(w, _)| *w == wid)
                    && let Some((_, windows)) = self.pending_restore.take()
                {
                    let screens: Vec<[f64; 4]> = target
                        .available_monitors()
                        .map(|m| {
                            let sf = m.scale_factor();
                            let p = m.position().to_logical::<f64>(sf);
                            let z = m.size().to_logical::<f64>(sf);
                            [p.x, p.y, z.width, z.height]
                        })
                        .collect();
                    self.restore_windows(target, Some(wid), windows, &screens);
                }
                self.after_change(wid);
            }
            Msg::Navigate { input, new_tab } => {
                if let Some(url) = self.resolve(wid, &input) {
                    match from_tab {
                        Some(tab) => self.navigate_tab(wid, tab, &url),
                        None => self.navigate_active(wid, &url, new_tab),
                    }
                }
            }
            Msg::OpenUrl { url, new_tab } => {
                let url = url_util::internal_to_real(&url);
                self.navigate_active(wid, &url, new_tab);
            }
            Msg::Back => self.with_active(wid, |t| {
                t.engine.go_back();
            }),
            Msg::Forward => self.with_active(wid, |t| {
                t.engine.go_forward();
            }),
            Msg::Reload => self.with_active(wid, |t| {
                t.loading = true;
                t.engine.reload();
            }),
            Msg::Stop => {
                self.with_active(wid, |t| {
                    t.quiet_at = Some(std::time::Instant::now());
                    t.engine.stop();
                    t.loading = false;
                });
                self.after_change(wid);
            }
            Msg::Home => {
                let home = self.homepage_real(self.is_private(wid));
                self.navigate_active(wid, &home, false);
            }
            Msg::NewTab => {
                let url = url_util::internal_to_real(NEW_TAB_URL);
                self.create_tab(wid, &url, None, true);
            }
            Msg::CloseTab { id } => self.close_tab(wid, id),
            Msg::ActivateTab { id, hold } => {
                if let Some(idx) = self.windows.get(&wid).and_then(|w| w.tab_index(id))
                    && self.windows[&wid].tabs.active_index() != idx
                {
                    self.activate_index_focus(wid, idx, !hold);
                }
            }
            Msg::TabDragOver {
                id,
                group,
                token,
                seq,
                layout,
            } => {
                if let Some(w) = self.windows.get_mut(&wid) {
                    let zone = zone_json(Some(if let Some(gid) = group {
                        w.group_zone(gid, &layout)
                    } else {
                        w.drop_zone(id, w.tab(id).is_some_and(|t| t.pinned), &layout)
                    }));
                    w.chrome_js(format!("rb.dragZone({token},{seq},{zone})"));
                }
            }
            Msg::DragOverlay { on } => {
                // While a tab is dragged the tab strip's webview lies over the page's, so the
                // page can never take the mouse (DECISIONS.md "Tab drag, rebuilt").
                if let Some(w) = self.windows.get(&wid) {
                    use wry::WebViewExtWindows;
                    if on {
                        crate::frame::bring_to_top(w.chrome.hwnd());
                    } else {
                        crate::frame::send_to_bottom(w.chrome.hwnd());
                    }
                }
            }
            Msg::TabDragEnd {
                id,
                group,
                token,
                moved,
                at,
                layout,
                screen_x,
                screen_y,
                far,
            } => self.tab_drag_end(
                target,
                wid,
                (id, group, token),
                moved,
                &at,
                layout,
                (screen_x, screen_y),
                far,
            ),
            Msg::DetachTab {
                id,
                screen_x,
                screen_y,
            } => self.drop_tab_outside(target, wid, (id, None), screen_x, screen_y),
            Msg::ToggleMute { id } => self.tab_action(target, wid, id, "toggleMute"),
            Msg::TabMenu { id, x, y } => self.open_tab_menu(wid, id, x, y),
            Msg::WindowDrag => {
                self.close_menu(wid);
                if let Some(w) = self.windows.get(&wid) {
                    let _ = w.window.drag_window();
                }
            }
            Msg::WindowMinimize => {
                if let Some(w) = self.windows.get(&wid) {
                    w.window.set_minimized(true);
                }
            }
            Msg::WindowClose => {
                if let Some(w) = self.windows.get(&wid) {
                    crate::frame::post_close(w.hwnd());
                }
            }
            Msg::WindowToggleMaximize => {
                if let Some(w) = self.windows.get(&wid) {
                    w.window.set_maximized(!w.window.is_maximized());
                }
            }
            Msg::WindowResize { dir } => {
                use tao::window::ResizeDirection as D;
                let d = match dir.as_str() {
                    "n" => Some(D::North),
                    "nw" => Some(D::NorthWest),
                    "ne" => Some(D::NorthEast),
                    _ => None,
                };
                if let (Some(d), Some(w)) = (d, self.windows.get(&wid))
                    && !w.window.is_maximized()
                {
                    let _ = w.window.drag_resize_window(d);
                }
            }
            Msg::WindowSystemMenu { screen_x, screen_y } => {
                if let Some(w) = self.windows.get(&wid) {
                    let s = w.window.scale_factor();
                    crate::frame::show_system_menu(
                        w.hwnd(),
                        (screen_x * s) as i32,
                        (screen_y * s) as i32,
                    );
                }
            }
            // Keyboard / script moves: the tab keeps its own group where it still touches it.
            Msg::MoveTab { id, index } => {
                let own = self
                    .windows
                    .get(&wid)
                    .and_then(|w| w.tab(id))
                    .and_then(|t| t.group);
                self.place_tab(wid, id, index, own);
            }
            Msg::PlaceTab { id, index, group } => self.place_tab(wid, id, index, group),
            Msg::SetTabEngine { engine } => {
                if let Some(id) = self
                    .windows
                    .get(&wid)
                    .and_then(|w| w.active_tab())
                    .map(|t| t.id)
                {
                    self.switch_engine(wid, id, engine);
                }
            }
            Msg::TabSearchQuery { query } => self.tab_search_results(wid, &query),
            Msg::TabSearchPick { id } => {
                self.close_menu(wid);
                self.focus_tab(id);
            }
            Msg::TabSearchClose { id } => {
                if let Some(owner) = self.window_of_tab(id) {
                    self.close_tab(owner, id);
                }
                // The window may be gone (its last tab closed).
                if self.windows.contains_key(&wid) {
                    self.tab_search_refresh(wid);
                }
            }
            Msg::TabHover { id, x, y } => self.show_hovercard(wid, id, x, y),
            Msg::OmniInput {
                text,
                x,
                y,
                w,
                complete,
            } => {
                if let Some(win) = self.windows.get_mut(&wid) {
                    win.omni_query = Some((text.clone(), x, y, w, complete));
                }
                self.omni_input(wid, &text, x, y, w, complete, false);
                self.fetch_remote_suggestions(wid, &text);
            }
            Msg::OmniSelect { index } => {
                if let Some(o) = self.windows.get(&wid).and_then(|w| w.omni.as_ref()) {
                    let _ = o.evaluate_script(&format!("select({index})"));
                }
            }
            Msg::OmniHide => self.hide_omni(wid),
            Msg::SiteInfo { x, y } => self.open_site_info(wid, x, y),
            Msg::PopupsInfo { x, y } => self.open_popups_info(wid, x, y),
            Msg::DownloadsPanel { x, y } => self.open_downloads_panel(wid, x, y),
            Msg::PermissionAnchor { x, y } => self.open_permission_prompt(wid, x, y),
            Msg::FormDirty { dirty } => {
                if let Some(t) = from_tab.and_then(|id| self.windows.get_mut(&wid)?.tab_mut(id)) {
                    t.form_dirty = dirty;
                }
            }
            Msg::Readerable { value } => {
                if let Some(t) = from_tab.and_then(|id| self.windows.get_mut(&wid)?.tab_mut(id)) {
                    t.readerable = value;
                }
                self.after_change(wid);
            }
            Msg::ReaderState { open, failed } => {
                if let Some(t) = from_tab.and_then(|id| self.windows.get_mut(&wid)?.tab_mut(id)) {
                    t.reader = open;
                    if failed {
                        t.readerable = false;
                    }
                }
                self.after_change(wid);
            }
            Msg::ReaderPrefs { size, theme, font } => {
                let private = self.is_private(wid);
                self.profile_mut(private).settings.reader =
                    crate::reader::ReaderPrefs::from_page(size, &theme, &font);
                self.profile(private).save_settings();
            }
            Msg::HidingCss => {
                let private = self.is_private(wid);
                let Some(t) = from_tab.and_then(|id| self.windows.get(&wid)?.tab(id)) else {
                    return;
                };
                if let Some(css) = self.blocker.hiding_css(private, &t.url) {
                    let js = format!(
                        "(()=>{{const s=document.createElement('style');s.dataset.ferrix='hide';s.textContent={};(document.head||document.documentElement).appendChild(s)}})()",
                        json!(css)
                    );
                    t.engine.eval(&js);
                }
            }
            Msg::RetryInServo { url } => {
                // Only from the engine error page of this address.
                if let Some(tab) = from_tab
                    && self
                        .windows
                        .get(&wid)
                        .and_then(|w| w.tab(tab))
                        .is_some_and(|t| {
                            t.error_status == crate::nav_errors::ENGINE_FAILED_STATUS
                                && t.error_url.as_deref() == Some(url.as_str())
                        })
                {
                    self.switch_engine(wid, tab, crate::engine::EngineKind::Servo);
                }
            }
            Msg::HttpProceed { url } => {
                let Some(tab) = from_tab else {
                    return;
                };
                let private = self.is_private(wid);
                let ok = self
                    .windows
                    .get(&wid)
                    .and_then(|w| w.tab(tab))
                    .is_some_and(|t| {
                        t.error_status == crate::nav_errors::HTTPS_ONLY_STATUS
                            && t.error_url.as_deref() == Some(url.as_str())
                    });
                if let (true, Some(h)) = (ok, host_of(&url)) {
                    if let Ok(mut d) = self.decisions.lock() {
                        d.allow_http(private, &h);
                    }
                    self.navigate_tab(wid, tab, &url);
                } else {
                    eprintln!("[ipc] http fallback refused for {url}");
                }
            }
            Msg::CertProceed { url } => {
                let Some(tab) = from_tab else {
                    return;
                };
                let private = self.is_private(wid);
                let ok = self
                    .windows
                    .get(&wid)
                    .and_then(|w| w.tab(tab))
                    .is_some_and(|t| t.cert_error && t.error_url.as_deref() == Some(url.as_str()));
                if let (true, Some(h)) = (ok, host_of(&url)) {
                    if let Ok(mut d) = self.decisions.lock() {
                        d.allow(private, &h);
                    }
                    self.navigate_tab(wid, tab, &url);
                } else {
                    eprintln!("[ipc] certificate exception refused for {url}");
                }
            }
            Msg::OmniPick { index, new_tab } => {
                let target = self
                    .windows
                    .get(&wid)
                    .and_then(|w| w.omni_rows.get(index))
                    .map(|r| r.target.clone());
                self.hide_omni(wid);
                if let Some(t) = target {
                    if let Some(w) = self.windows.get_mut(&wid) {
                        w.chrome_js("rb.omniDone()".to_string());
                    }
                    self.navigate_active(wid, &t, new_tab);
                }
            }
            Msg::TabStripEnter => {
                if let Some(id) = self
                    .windows
                    .get(&wid)
                    .and_then(|w| w.active_tab())
                    .map(|t| t.id)
                {
                    self.capture_if_visible(id);
                }
            }
            Msg::GroupToggle { id } => self.toggle_group(wid, id),
            Msg::GroupMenu { id, x, y } => self.open_group_menu(wid, id, x, y),
            Msg::GroupAction { id, action, value } => self.group_action(wid, id, &action, &value),
            Msg::Find {
                query,
                forward,
                incremental,
            } => self.run_find(wid, &query, forward, incremental),
            Msg::FindClose => self.close_find(wid),
            Msg::FindResult { count, index } => {
                if let Some(w) = self.windows.get_mut(&wid) {
                    let active = w.active_tab().map(|t| t.id);
                    if w.find.open && from_tab.is_some() && from_tab == active {
                        w.find.count = count;
                        w.find.index = index;
                        self.push_state(wid);
                    }
                }
            }
            Msg::FocusContent => {
                if let Some(t) = self.windows.get(&wid).and_then(|w| w.active_tab()) {
                    t.engine.focus();
                }
            }
            Msg::PageInfo {
                url,
                title,
                favicon,
            } => {
                if let Some(tab) = from_tab {
                    if let Some(t) = self.windows.get_mut(&wid).and_then(|w| w.tab_mut(tab)) {
                        if t.error_url.is_some() && url.starts_with("about:") {
                            // The error page reports itself as about:blank; keep the
                            // failed address and the error title.
                            t.has_document = true;
                            t.refresh_nav_state();
                            self.after_change(wid);
                            return;
                        }
                        if url.starts_with("https://") {
                            // The upgraded page loaded: HTTPS-only mode is done with it.
                            t.upgraded = None;
                        }
                        t.url = url.clone();
                        if !title.is_empty() {
                            t.title = title;
                        }
                        t.favicon = favicon.or_else(|| url_util::default_favicon(&url));
                        t.has_document = true;
                        t.refresh_nav_state();
                        // A page (in a background tab, maybe) the memory saver may look at.
                        crate::memory_saver::arm(true);
                    }
                    self.update_history(wid, tab, true);
                    self.update_bookmark_favicon(wid, tab);
                    self.after_change(wid);
                }
            }
            Msg::Shortcut { name } if name == "paneNext" || name == "panePrev" => {
                let dir = if name == "paneNext" { 1 } else { -1 };
                if let Some(w) = self.windows.get_mut(&wid) {
                    if w.fullscreen {
                        return;
                    }
                    if from_tab.is_some() {
                        // From the page: into the browser UI, at its first or last pane.
                        let _ = w.chrome.focus();
                        w.chrome_js(format!("rb.focusPane({dir})"));
                    } else {
                        w.chrome_js(format!("rb.cyclePane({dir})"));
                    }
                }
            }
            Msg::FocusPage => self.focus_page(wid),
            Msg::Shortcut { name } => self.shortcut(target, wid, &name),
            Msg::HistoryClosed => {
                if let Some(tab) = from_tab {
                    let list = self.closed_json(self.is_private(wid), 10);
                    self.send_to_tab(tab, json!({"type": "closed", "items": list}));
                }
            }
            Msg::HistoryReopen { id } => self.shortcut(target, wid, &format!("reopenClosed:{id}")),
            Msg::PageReady => {
                if let Some(tab) = from_tab {
                    self.servo_page_pending.remove(&tab);
                }
            }
            Msg::PageDrawn { at } => {
                if let Some(tab) = from_tab
                    && let (Some(start), Some(t)) = (
                        self.page_started.remove(&tab),
                        self.windows.get(&wid).and_then(|w| w.tab(tab)),
                    )
                {
                    let page = url_util::internal_page_name(&t.url).unwrap_or_default();
                    let line = format!(
                        "page drawn {page} {:?} {:.0} ms",
                        t.engine.kind(),
                        at - start
                    );
                    crate::perf::mark_named(&line);
                    if std::env::var_os("RB_SCRIPT").is_some() {
                        crate::automation::log(&line);
                    }
                }
            }
            Msg::NewtabData => {
                if let Some(tab) = from_tab {
                    self.send_newtab_data(wid, tab);
                }
            }
            Msg::NewtabHide { site } => {
                let private = self.is_private(wid);
                let hidden = &mut self.profile_mut(private).settings.newtab_hidden;
                if !hidden.contains(&site) {
                    hidden.push(site);
                }
                self.profile(private).save_settings();
                self.refresh_newtabs(private);
            }
            Msg::NewtabRestore { site } => {
                let private = self.is_private(wid);
                let hidden = &mut self.profile_mut(private).settings.newtab_hidden;
                match site {
                    Some(s) => hidden.retain(|h| *h != s),
                    None => hidden.clear(),
                }
                self.profile(private).save_settings();
                self.refresh_newtabs(private);
            }
            Msg::NewtabSuggest { text } => {
                if let Some(tab) = from_tab {
                    if let Some(w) = self.windows.get_mut(&wid) {
                        w.ntp_query = Some((tab, text.clone()));
                    }
                    self.send_ntp_suggestions(wid, tab, &text);
                    self.fetch_remote_suggestions(wid, &text);
                }
            }
            Msg::HistoryQuery { query } => {
                if let Some(tab) = from_tab {
                    let msg = self.history_json(self.is_private(wid), &query);
                    self.send_to_tab(tab, msg);
                }
            }
            Msg::HistoryDelete { urls } => {
                let p = self.profile_mut(self.is_private(wid));
                if p.history.remove(&urls) > 0 {
                    p.history_dirty = true;
                }
            }
            Msg::BookmarksList => {
                if let Some(tab) = from_tab {
                    let msg = self.bookmarks_json(self.is_private(wid));
                    self.send_to_tab(tab, msg);
                }
            }
            Msg::BookmarksAdd { title, url } => {
                let private = self.is_private(wid);
                if let Some(url) = self.resolve(wid, &url) {
                    self.profile_mut(private).bookmarks.add(
                        &title,
                        &url,
                        None,
                        crate::storage::now_ms(),
                    );
                }
                self.bookmarks_changed(private);
            }
            Msg::ExtOpen { id, x, y } if from_tab.is_none() => {
                self.open_extension(wid, &id, x.map(|x| (x, y)));
            }
            Msg::ExtPin { id, on } if from_tab.is_none() => {
                let pins = &mut self.profile_mut(false).settings.pinned_extensions;
                pins.retain(|p| *p != id);
                if on {
                    pins.push(id);
                }
                self.profile(false).save_settings();
                self.push_extensions();
            }
            Msg::ExtMenu { x, y } if from_tab.is_none() => {
                let Some(w) = self.windows.get(&wid) else {
                    return;
                };
                let recent = std::time::Duration::from_millis(300);
                if w.popup.is_some() || w.popup_closed_at.is_some_and(|t| t.elapsed() < recent) {
                    self.close_menu(wid);
                    return;
                }
                let state = json!({"items": self.extension_items(wid), "dark": self.is_dark(wid)});
                // (`</script>` in a name must not end the script.)
                let state = state.to_string().replace('<', "\\u003c");
                let html = crate::internal_pages::compose(EXT_MENU_HTML).replace("__STATE__", &state);
                self.open_popup(wid, html, x, y, 280.0, 120.0, true);
            }
            Msg::StoreAdd => {
                // The id comes from the tab's own address, never from the message.
                let id = from_tab
                    .and_then(|tab| self.windows.get(&wid)?.tab(tab))
                    .and_then(|t| crate::extension_store::id_from(&t.url));
                if let (Some(tab), Some(id)) = (from_tab, id) {
                    if self.is_private(wid) {
                        self.notice(wid, "Extensions can't be added in a private window");
                    } else {
                        self.store_add(wid, tab, id);
                    }
                }
            }
            Msg::UpdateCheck => {
                if let Some(tab) = from_tab {
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let result = crate::update::check();
                        let _ = proxy.send_event(UserEvent::UpdateChecked { tab, result });
                    });
                }
            }
            Msg::UpdateInstall => {
                if let (Some(tab), Some(update)) = (from_tab, self.update.clone()) {
                    if !crate::update::installed() {
                        let text = "This copy of Ferrix wasn't installed with the installer. Get the new version from the release page.";
                        self.update = None;
                        self.send_update(tab, text, false);
                        self.create_tab(wid, "https://github.com/JorgBurg1309/Ferrix/releases/latest", None, true);
                        return;
                    }
                    let (proxy, dir) = (self.proxy.clone(), self.data_dir.clone());
                    std::thread::spawn(move || {
                        let result = crate::update::download(&update, &dir);
                        let _ = proxy.send_event(UserEvent::UpdateDownloaded { tab, result });
                    });
                }
            }
            Msg::PasswordsImport { csv } => {
                // Private windows keep no passwords.
                if let Some(tab) = from_tab.filter(|_| !self.is_private(wid)) {
                    let found = crate::password_import::parse(&csv);
                    let (ok, count, skipped) = match found {
                        Some((l, skipped)) => {
                            let n = l.len();
                            let ok = n > 0 && crate::password_import::stage(&self.data_dir, l);
                            (ok, n, skipped)
                        }
                        None => (false, 0, 0),
                    };
                    self.send_to_tab(
                        tab,
                        json!({"type": "passwordsStaged", "ok": ok, "count": count, "skipped": skipped}),
                    );
                }
            }
            Msg::PasswordsExport => {
                // Private windows keep no passwords.
                if let Some(tab) = from_tab.filter(|_| !self.is_private(wid))
                    && let Some(w) = self.windows.get(&wid)
                {
                    let proxy = self.proxy.clone();
                    crate::win_dialogs::verify_user(
                        HWND(w.window.hwnd() as _),
                        "Ferrix wants to export your saved passwords.",
                        move |result| {
                            let _ = proxy.send_event(UserEvent::PasswordsUnlocked { tab, result });
                        },
                    );
                }
            }
            Msg::BookmarksImport { html } => {
                let private = self.is_private(wid);
                let found = crate::bookmark_html::parse(&html);
                let added = self
                    .profile_mut(private)
                    .bookmarks
                    .import(&found, crate::storage::now_ms());
                self.bookmarks_changed(private);
                if let Some(tab) = from_tab {
                    self.send_to_tab(
                        tab,
                        json!({"type": "bookmarksImported", "found": found.len(), "added": added}),
                    );
                }
            }
            Msg::BookmarksExport => {
                let private = self.is_private(wid);
                let html = crate::bookmark_html::export(
                    self.profile(private).bookmarks.items(),
                    crate::storage::now_ms(),
                );
                if let Some(tab) = from_tab {
                    self.send_to_tab(tab, json!({"type": "bookmarksExport", "html": html}));
                }
            }
            Msg::BookmarksUpdate { id, title, url } => {
                let private = self.is_private(wid);
                if let Some(url) = self.resolve(wid, &url) {
                    self.profile_mut(private).bookmarks.update(id, &title, &url);
                }
                self.bookmarks_changed(private);
            }
            Msg::BookmarksDelete { id } => {
                let private = self.is_private(wid);
                self.profile_mut(private).bookmarks.remove(id);
                self.bookmarks_changed(private);
            }
            Msg::BookmarksMove { id, index } => {
                let private = self.is_private(wid);
                self.profile_mut(private).bookmarks.move_to(id, index);
                self.bookmarks_changed(private);
            }
            Msg::DownloadsList => {
                if let Some(tab) = from_tab {
                    let msg = self.downloads_json(self.is_private(wid));
                    self.send_to_tab(tab, msg);
                }
            }
            Msg::DownloadsOpen { id } | Msg::DownloadsShow { id } => {
                let select = matches!(msg, Msg::DownloadsShow { .. });
                let private = self.is_private(wid);
                if let Some(d) = self.profile(private).downloads.get(id) {
                    let path = PathBuf::from(&d.path);
                    if path.exists() {
                        let mut cmd = std::process::Command::new("explorer.exe");
                        if select {
                            cmd.arg(format!("/select,{}", path.display()));
                        } else {
                            cmd.arg(&path);
                        }
                        if let Err(e) = cmd.spawn() {
                            eprintln!("[downloads] explorer failed: {e}");
                        }
                    }
                }
            }
            Msg::DownloadsRemove { id } => {
                let private = self.is_private(wid);
                let p = self.profile_mut(private);
                if p.downloads.remove(id) {
                    p.downloads_dirty = true;
                }
                self.refresh_downloads(private, None);
            }
            Msg::DownloadsClear => {
                let private = self.is_private(wid);
                let p = self.profile_mut(private);
                p.downloads.clear_finished();
                p.downloads_dirty = true;
                self.refresh_downloads(private, None);
            }
            Msg::DownloadsCancel { id }
            | Msg::DownloadsPause { id }
            | Msg::DownloadsResume { id } => {
                let private = self.is_private(wid);
                let op = self
                    .download_ops
                    .iter()
                    .find(|(_, o)| o.private == private && o.id == id)
                    .map(|(op, _)| *op);
                if let Some(op) = op {
                    match msg {
                        Msg::DownloadsCancel { .. } => download_hook::cancel(op),
                        Msg::DownloadsPause { .. } => download_hook::pause(op),
                        _ => download_hook::resume(op),
                    };
                }
            }
            Msg::SiteDataList => {
                if let Some(tab) = from_tab {
                    self.list_site_data(wid, tab);
                }
            }
            // Extensions live in the normal profile; the page is not offered in private windows.
            Msg::ExtensionsList if !self.is_private(wid) => {
                if let Some(tab) = from_tab {
                    self.list_extensions(tab);
                }
            }
            Msg::ExtensionsAdd { path } if !self.is_private(wid) => {
                if let Some(tab) = from_tab {
                    if let Some(id) = crate::extension_store::id_from(&path) {
                        self.store_add(wid, tab, id);
                    } else {
                        self.add_extension(tab, PathBuf::from(path.trim().trim_matches('"')));
                    }
                }
            }
            Msg::ExtensionsBrowse if !self.is_private(wid) => {
                if let (Some(tab), Some(w)) = (from_tab, self.windows.get(&wid)) {
                    let owner = HWND(w.window.hwnd() as _);
                    if let Some(path) = crate::win_dialogs::pick_folder(
                        owner,
                        "Pick the folder of an unpacked extension",
                    ) {
                        self.add_extension(tab, path);
                    }
                }
            }
            Msg::ExtensionsRemove { .. } | Msg::ExtensionsEnable { .. }
                if !self.is_private(wid) =>
            {
                let (id, enable) = match msg {
                    Msg::ExtensionsEnable { id, on } => (id, Some(on)),
                    Msg::ExtensionsRemove { id } => (id, None),
                    _ => unreachable!(),
                };
                if enable.is_none() {
                    self.profile_mut(false)
                        .settings
                        .extension_folders
                        .remove(&id);
                    self.profile_mut(false).settings.pinned_extensions.retain(|p| *p != id);
                    self.profile(false).save_settings();
                    self.push_extensions();
                }
                if let Some(tab) = from_tab {
                    let proxy = self.proxy.clone();
                    let Some(wv) = self.data_webview(tab) else {
                        return;
                    };
                    let (dir, gone) = (self.data_dir.clone(), id.clone());
                    crate::wv2::change_extension(wv, &id, enable, move |ok| {
                        if ok && enable.is_none() {
                            crate::extension_store::clean(&dir, &gone, None);
                        }
                        let _ = proxy.send_event(UserEvent::ExtensionChanged { tab, ok });
                    });
                }
            }
            Msg::ExtensionsOptions { id } if !self.is_private(wid) => {
                let folder = self
                    .profile(false)
                    .settings
                    .extension_folders
                    .get(&id)
                    .cloned();
                let page = folder
                    .and_then(|f| crate::extensions::check_folder(std::path::Path::new(&f)).ok())
                    .and_then(|m| m.options);
                if let Some(page) = page {
                    let url = crate::extensions::page_url(&id, &page);
                    let at = self.windows.get(&wid).map(|w| w.tabs.active_index() + 1);
                    self.create_tab(wid, &url, at, true);
                }
            }
            Msg::SiteDataDelete { site } => {
                let private = self.is_private(wid);
                let mut visited: Vec<String> = self
                    .profile(private)
                    .history
                    .entries()
                    .iter()
                    .map(|e| e.url.clone())
                    .collect();
                visited.extend(
                    self.windows
                        .values()
                        .filter(|w| w.private == private)
                        .flat_map(|w| w.tabs.iter().map(|t| t.url.clone())),
                );
                let visited: Vec<&str> = visited.iter().map(String::as_str).collect();
                if let Some(tab) = from_tab {
                    if let Some(wv) = self.data_webview(tab) {
                        crate::wv2::delete_site_data(wv, &site, &visited);
                    }
                    // The list again, once the deletions went through.
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(400));
                        let _ = proxy.send_event(UserEvent::SiteDataRelist { window: wid, tab });
                    });
                }
            }
            Msg::EnginesGet => {
                if let Some(tab) = from_tab {
                    use crate::engine::{Caps, EngineKind};
                    #[cfg(feature = "servo-engine")]
                    let servo_version = crate::servo_engine::VERSION;
                    #[cfg(not(feature = "servo-engine"))]
                    let servo_version = "";
                    let msg = json!({
                        "type": "engines",
                        "webview2Version": crate::wv2::runtime_version(),
                        "servoAvailable": EngineKind::Servo.available(),
                        "servoVersion": servo_version,
                        "webview2": Caps::WEBVIEW2,
                        "servo": Caps::SERVO,
                    });
                    self.send_to_tab(tab, msg);
                }
            }
            Msg::SettingsGet => {
                if let Some(tab) = from_tab {
                    let msg = self.settings_json(self.is_private(wid));
                    self.send_to_tab(tab, msg);
                }
            }
            Msg::SettingsSet { key, value } => {
                let private = self.is_private(wid);
                self.set_setting(private, &key, &value);
                if !private {
                    self.sync_settings_changed();
                }
            }
            Msg::SyncGet => {
                if let Some(t) = from_tab {
                    self.send_to_tab(t, self.sync_json());
                }
            }
            Msg::SyncPair => {
                if let Some(s) = self.sync.as_mut() {
                    self.sync_qr = Some(s.pair_qr());
                }
                self.refresh_sync_pages();
            }
            Msg::SyncConfirm { accept } => {
                if let Some(s) = self.sync.as_mut() {
                    s.hub.confirm_pairing(accept);
                    s.pairing = None;
                }
                self.sync_qr = None;
                self.refresh_sync_pages();
            }
            Msg::SyncRemove { id } => {
                if let Some(s) = &self.sync {
                    s.hub.remove_device(&id);
                }
            }
            Msg::SyncTypes { bookmarks, history, settings, tabs } => {
                if let Some(s) = &self.sync {
                    s.hub.set_types(ferrix_core::sync::engine::Types { bookmarks, history, settings, tabs });
                }
                self.refresh_sync_pages();
            }
            Msg::SyncAddress { id, address } => {
                if let Some(s) = &self.sync {
                    s.hub.set_address(&id, address.trim());
                    s.hub.sync_now();
                }
            }
            Msg::SyncNow => {
                if let Some(s) = &self.sync {
                    s.hub.sync_now();
                }
            }
            Msg::SyncSendTab { device, url, title } => self.send_tab_to(wid, &device, &url, &title),
            Msg::SettingsClearData {
                history,
                downloads,
                cookies,
                passwords,
                autofill,
            } => {
                if passwords && !self.is_private(wid) {
                    crate::password_import::forget(&self.data_dir);
                }
                self.clear_browsing_data(wid, history, downloads, [cookies, passwords, autofill]);
            }
            Msg::HistoryClear => {
                let p = self.profile_mut(self.is_private(wid));
                p.history.clear();
                p.history_dirty = true;
            }
            Msg::Menu { x, y } => self.toggle_menu(wid, x, y),
            other => eprintln!("[app] unhandled message: {other:?}"),
        }
    }

    pub fn shortcut(
        &mut self,
        target: &EventLoopWindowTarget<UserEvent>,
        wid: WindowId,
        name: &str,
    ) {
        // Features the active tab's engine does not have: say so instead of doing nothing.
        if let Some(t) = self.windows.get(&wid).and_then(|w| w.active_tab())
            && !crate::engine::action_supported(name, &t.engine.caps())
        {
            let kind = t.engine.kind();
            if let (Some(w), Some(text)) = (
                self.windows.get_mut(&wid),
                crate::engine::unsupported_reason(kind, false),
            ) {
                w.chrome_js(js_call("rb.notice", &json!(text)));
            }
            return;
        }
        match name {
            "newTab" => self.handle_msg(target, wid, None, Msg::NewTab),
            "closeTab" => {
                if let Some(id) = self
                    .windows
                    .get(&wid)
                    .and_then(|w| w.active_tab())
                    .map(|t| t.id)
                {
                    self.close_tab(wid, id);
                }
            }
            "reopenTab" => {
                let private = self.is_private(wid);
                if let Some(t) = self.closed_tabs.pop_latest(private) {
                    self.reopen_closed(wid, t);
                }
            }
            n if n.starts_with("reopenClosed:") => {
                let private = self.is_private(wid);
                if let Some(t) = n["reopenClosed:".len()..]
                    .parse()
                    .ok()
                    .and_then(|id| self.closed_tabs.take(id, private))
                {
                    self.reopen_closed(wid, t);
                }
            }
            "nextTab" | "prevTab" => {
                if let Some(w) = self.windows.get(&wid) {
                    let idx = w.tabs.cycle_index(name == "nextTab");
                    self.activate_index(wid, idx);
                }
            }
            n if n.starts_with("tab") => {
                let num: usize = n[3..].parse().unwrap_or(0);
                if let Some(idx) = self
                    .windows
                    .get(&wid)
                    .and_then(|w| w.tabs.number_shortcut_index(num))
                {
                    self.activate_index(wid, idx);
                }
            }
            "focusAddress" => {
                if let Some(w) = self.windows.get_mut(&wid) {
                    if w.fullscreen {
                        return;
                    }
                    let _ = w.chrome.focus();
                    w.chrome_js("rb.focusAddress()".into());
                }
            }
            "reload" => self.handle_msg(target, wid, None, Msg::Reload),
            "hardReload" => {
                if let Some(t) = self.windows.get(&wid).and_then(|w| w.active_tab())
                    && let Some(wv) = t.engine.wv2()
                {
                    crate::wv2::reload_ignoring_cache(wv);
                }
            }
            "back" => self.handle_msg(target, wid, None, Msg::Back),
            "forward" => self.handle_msg(target, wid, None, Msg::Forward),
            "home" => self.handle_msg(target, wid, None, Msg::Home),
            "searchTabs" => self.toggle_tab_search(wid),
            "menu" => {
                if let Some(w) = self.windows.get_mut(&wid) {
                    let _ = w.chrome.focus();
                    w.chrome_js("document.getElementById('menu').click()".into());
                }
            }
            "themeSystem" | "themeLight" | "themeDark" => {
                let id = name.trim_start_matches("theme").to_lowercase();
                self.set_setting(false, "theme", &json!(id));
                self.update_menu(wid);
            }
            "zoomIn" | "zoomOut" | "zoomReset" => {
                let dir = match name {
                    "zoomIn" => 1,
                    "zoomOut" => -1,
                    _ => 0,
                };
                self.with_active(wid, |t| {
                    t.zoom = step_zoom(t.zoom, dir);
                    t.engine.set_zoom(t.zoom);
                });
                self.after_change(wid);
            }
            "fullscreen" => self.toggle_fullscreen(wid),
            "find" => self.open_find(wid),
            "findNext" | "findPrev" => {
                let Some(w) = self.windows.get(&wid) else {
                    return;
                };
                if w.find.open && !w.find.query.is_empty() {
                    let query = w.find.query.clone();
                    self.run_find(wid, &query, name == "findNext", false);
                } else {
                    self.open_find(wid);
                }
            }
            "escape" => {
                let Some(w) = self.windows.get(&wid) else {
                    return;
                };
                if w.find.open {
                    self.close_find(wid);
                } else if w.fullscreen {
                    self.toggle_fullscreen(wid);
                } else if w.active_tab().is_some_and(|t| t.loading) {
                    self.handle_msg(target, wid, None, Msg::Stop);
                }
            }
            "closeWindow" => self.close_window(wid),
            "newWindow" => {
                self.open_window(target, false, vec![]);
            }
            "newPrivateWindow" => {
                self.open_window(target, true, vec![]);
            }
            "history" => self.open_internal(wid, "history"),
            "bookmarks" => self.open_internal(wid, "bookmarks"),
            "downloads" => self.open_internal(wid, "downloads"),
            "devices" => self.open_internal(wid, "devices"),
            "settings" => self.open_internal(wid, "settings"),
            "shortcuts" => self.open_internal(wid, "shortcuts"),
            "extensions" => self.open_internal(wid, "extensions"),
            "clearData" => {
                let url = url_util::internal_to_real("ferrix://settings#clear");
                self.create_tab(wid, &url, None, true);
            }
            "bookmark" => self.toggle_bookmark(wid),
            "toggleBookmarksBar" => {
                let show = !self.profile.settings.show_bookmarks_bar;
                self.set_bookmarks_bar(show);
            }
            "toggleVerticalTabs" => {
                let on = !self.profile.settings.vertical_tabs;
                self.set_vertical_tabs(on);
            }
            "devtools" => {
                if let Some(t) = self.windows.get(&wid).and_then(|w| w.active_tab())
                    && let Some(wv) = t.engine.wv2()
                {
                    crate::wv2::toggle_devtools(wv);
                }
            }
            "print" => {
                if let Some(t) = self.windows.get(&wid).and_then(|w| w.active_tab())
                    && let Some(wv) = t.engine.wv2()
                {
                    if crate::wv2::show_print_ui(wv) {
                        debug_log!("[print] print preview shown");
                    } else {
                        let _ = wv.print();
                    }
                }
            }
            "savePage" => {
                if let Some(t) = self.windows.get(&wid).and_then(|w| w.active_tab())
                    && !t
                        .engine
                        .wv2()
                        .is_some_and(|wv| crate::wv2::show_save_as(wv, t.id))
                {
                    eprintln!("[app] save as needs a newer WebView2 runtime");
                }
            }
            "pictureInPicture" => {
                if let Some(t) = self.windows.get(&wid).and_then(|w| w.active_tab()) {
                    t.engine.eval(&crate::pip::toggle_script(None));
                }
            }
            "screenshot" | "screenshotVisible" | "screenshotFull" => {
                let area = crate::screenshot::Area::from_action(name);
                if let (Some(area), Some(t)) =
                    (area, self.windows.get(&wid).and_then(|w| w.active_tab()))
                {
                    let (tab, proxy) = (t.id, self.proxy.clone());
                    t.engine.screenshot(
                        area,
                        Box::new(move |png| {
                            let _ = proxy.send_event(UserEvent::Screenshot { tab, png });
                        }),
                    );
                }
            }
            "viewSource" => {
                let url = self
                    .windows
                    .get(&wid)
                    .and_then(|w| w.active_tab())
                    .map(|t| t.url.clone());
                if let Some(src) = url.as_deref().and_then(url_util::view_source_url) {
                    let at = self.windows.get(&wid).map(|w| w.tabs.active_index() + 1);
                    self.create_tab(wid, &src, at, true);
                }
            }
            "toggleReader" => {
                let private = self.is_private(wid);
                let prefs = self.profile(private).settings.reader.clone();
                if let Some(t) = self.windows.get(&wid).and_then(|w| w.active_tab())
                    && crate::reader::available_for(&t.url)
                {
                    let js = if t.reader {
                        crate::reader::CLOSE_SCRIPT.to_string()
                    } else {
                        crate::reader::toggle_script(&self.token, &prefs)
                    };
                    t.engine.eval(&js);
                }
            }
            other => eprintln!("[app] shortcut not implemented yet: {other}"),
        }
    }

    fn open_find(&mut self, wid: WindowId) {
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        if w.fullscreen {
            return;
        }
        if !w.find.open {
            w.find.open = true;
            w.layout();
        }
        let query = w.find.query.clone();
        let _ = w.chrome.focus();
        // Show the bar (state) before focusing its input.
        self.push_state(wid);
        if let Some(w) = self.windows.get_mut(&wid) {
            w.chrome_js(js_call("rb.focusFind", &json!(query)));
        }
        if !query.is_empty() {
            self.run_find(wid, &query, true, true);
        }
    }

    fn run_find(&mut self, wid: WindowId, query: &str, forward: bool, incremental: bool) {
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        w.find.query = query.to_string();
        if query.is_empty() {
            w.find.count = 0;
            w.find.index = 0;
        }
        if let Some(t) = w.active_tab() {
            let js = format!(
                "window.__rbFind && __rbFind({}, {forward}, {incremental})",
                json!(query)
            );
            t.engine.eval(&js);
        }
        self.push_state(wid);
    }

    fn close_find(&mut self, wid: WindowId) {
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        if !w.find.open {
            return;
        }
        w.find.open = false;
        w.find.count = 0;
        w.find.index = 0;
        w.layout();
        if let Some(t) = w.active_tab() {
            t.engine.eval("window.__rbFindClear && __rbFindClear()");
            t.engine.focus();
        }
        self.push_state(wid);
    }

    fn toggle_fullscreen(&mut self, wid: WindowId) {
        let Some(w) = self.windows.get_mut(&wid) else {
            return;
        };
        if w.fullscreen {
            w.before_fullscreen = None;
            // Left with F11, Escape or by going to another tab: the page's video follows.
            if let Some(t) = w.page_fullscreen.take().and_then(|id| w.tab(id)) {
                t.engine
                    .eval("document.fullscreenElement && document.exitFullscreen()");
            }
        } else {
            w.before_fullscreen = Some(w.geometry());
        }
        w.fullscreen = !w.fullscreen;
        w.window.set_fullscreen(if w.fullscreen {
            Some(Fullscreen::Borderless(None))
        } else {
            None
        });
        w.layout();
        if let Some(t) = w.active_tab() {
            t.engine.focus();
        }
    }
}

/// A drop zone for the tab strip's script: `{index, group}`, or `null`.
fn zone_json(d: Option<crate::tab_drop::Drop>) -> serde_json::Value {
    match d {
        Some(d) => json!({"index": d.index, "group": d.group}),
        None => serde_json::Value::Null,
    }
}

// ---------------------------------------------------------------------------------------------
// Device sync (sync_service, ferrix-core's sync hub). Only the normal profile is ever synced.

impl App {
    fn sync_start(&mut self, data_dir: &std::path::Path) {
        let s = crate::sync_service::SyncService::start(data_dir, self.proxy.clone());
        // The hub starts from the documents as they are (a copy: the app's own save cursor stays).
        s.hub.local_change(ferrix_core::sync::engine::BOOKMARKS, self.profile.bookmarks.doc_mut().full());
        for (doc, bytes) in self.profile.history.sync_docs() {
            s.hub.local_change(&doc, bytes);
        }
        s.hub.set_settings(&self.synced_settings());
        self.sync = Some(s);
    }

    /// Hands the hub new changes of the bookmarks or history document.
    fn sync_local(&self, doc: &str, changes: Vec<u8>) {
        if let Some(s) = &self.sync {
            s.hub.local_change(doc, changes);
        }
    }

    fn synced_settings(&self) -> ferrix_core::sync::hub::SyncedSettings {
        let st = &self.profile.settings;
        ferrix_core::sync::hub::SyncedSettings {
            engine: st.search_engine.id().into(),
            bead: st.block_ads,
            bead_allowed: st.adblock_allowed.clone(),
        }
    }

    fn sync_settings_changed(&self) {
        if let Some(s) = &self.sync {
            s.hub.set_settings(&self.synced_settings());
        }
    }

    /// This PC's open tabs (normal windows only) for the other devices.
    fn sync_tabs(&self) {
        let Some(s) = &self.sync else { return };
        let tabs: Vec<ferrix_core::sync::hub::RemoteTab> = self
            .windows
            .values()
            .filter(|w| !w.private)
            .flat_map(|w| {
                let shown = w.active_tab().map(|t| t.id);
                w.tabs.iter().map(move |t| (Some(t.id) == shown, t))
            })
            .filter(|(_, t)| url_util::is_recordable(&t.url))
            .map(|(active, t)| ferrix_core::sync::hub::RemoteTab {
                url: t.url.clone(),
                title: t.title.clone(),
                favicon: t.favicon.clone().unwrap_or_default(),
                // The shown tab of each window counts as used now (tabs keep no other time).
                last_used: if active { crate::storage::now_ms() } else { 0 },
            })
            .collect();
        s.hub.set_tabs(&tabs);
    }

    /// Paired devices as `{id, name, kind}` (for the tab menu).
    fn sync_devices(&self) -> Vec<serde_json::Value> {
        self.sync.as_ref().map_or_else(Vec::new, |s| {
            s.hub.devices().iter().map(|d| json!({"id": d.id, "name": d.name, "kind": d.kind})).collect()
        })
    }

    fn send_tab_to(&mut self, wid: WindowId, device: &str, url: &str, title: &str) {
        let Some(s) = &self.sync else { return };
        let Some(d) = s.hub.devices().into_iter().find(|d| d.id == device) else { return };
        s.hub.send_tab(device, url, title);
        if let Some(w) = self.windows.get_mut(&wid) {
            w.chrome_js(js_call("rb.notice", &json!(format!("Sent to {}", d.name))));
        }
    }

    /// Everything Settings > Devices and ferrix://devices show.
    fn sync_json(&self) -> serde_json::Value {
        let Some(s) = &self.sync else {
            return json!({"type": "sync", "available": false});
        };
        let now = crate::storage::now_ms();
        let devices: Vec<_> = s
            .hub
            .devices()
            .iter()
            .map(|d| {
                json!({"id": d.id, "name": d.name, "kind": d.kind, "address": d.address, "error": d.error,
                       "syncing": d.syncing, "status": d.describe(now)})
            })
            .collect();
        let tabs: Vec<_> = s
            .hub
            .remote_tabs()
            .iter()
            .map(|d| json!({"id": d.id, "name": d.name, "kind": d.kind, "updated": d.updated,
                            "tabs": d.tabs.iter().map(|t| json!({"url": url_util::real_to_display(&t.url), "title": t.title, "favicon": t.favicon})).collect::<Vec<_>>()}))
            .collect();
        let t = s.hub.types();
        json!({
            "type": "sync",
            "available": true,
            "name": std::env::var("COMPUTERNAME").unwrap_or_default(),
            "devices": devices,
            "remoteTabs": tabs,
            "types": {"bookmarks": t.bookmarks, "history": t.history, "settings": t.settings, "tabs": t.tabs},
            "qr": self.sync_qr.as_ref().map(|q| &q.0),
            "qrText": self.sync_qr.as_ref().map(|q| &q.1),
            "pairing": s.pairing.as_ref().map(|(code, peer)| json!({"code": format!("{} {}", &code[..3], &code[3..]), "peer": peer})),
            "pairingError": s.hub.pairing_error(),
        })
    }

    /// Updates every open settings and devices page.
    fn refresh_sync_pages(&mut self) {
        let tabs: Vec<TabId> = self
            .windows
            .values()
            .filter(|w| !w.private)
            .flat_map(|w| w.tabs.iter())
            .filter(|t| matches!(url_util::internal_page_name(&t.url).as_deref(), Some("settings" | "devices")))
            .map(|t| t.id)
            .collect();
        let msg = self.sync_json();
        for t in tabs {
            self.send_to_tab(t, msg.clone());
        }
    }

    fn on_sync(&mut self, ev: crate::sync_service::SyncEvent) {
        use crate::sync_service::SyncEvent;
        match ev {
            SyncEvent::Changed { doc, bytes } => {
                let p = &mut self.profile;
                if doc == ferrix_core::sync::engine::BOOKMARKS {
                    if p.bookmarks.doc_mut().merge_bytes(&bytes) {
                        p.bookmarks.rebuild();
                        let _ = p.save_bookmarks();
                        self.refresh_bookmarks(false);
                    }
                } else if doc.starts_with(ferrix_core::sync::engine::HISTORY) && p.history.merge(&doc, &bytes) {
                    let _ = p.history.save(&p.storage);
                }
            }
            SyncEvent::Settings(s) => {
                if let Some(e) = SearchEngine::from_id(&s.engine) {
                    self.profile.settings.search_engine = e;
                }
                if self.profile.settings.block_ads != s.bead {
                    self.set_setting(false, "blockAds", &json!(s.bead));
                }
                let old = self.profile.settings.adblock_allowed.clone();
                for site in old.iter().filter(|x| !s.bead_allowed.contains(x)) {
                    self.blocker.allow_site(false, site, false);
                }
                for site in s.bead_allowed.iter().filter(|x| !old.contains(x)) {
                    self.blocker.allow_site(false, site, true);
                }
                self.profile.settings.adblock_allowed = s.bead_allowed;
                self.profile.save_settings();
                self.push_state_all(false);
                self.refresh_settings_pages(false);
            }
            SyncEvent::Tab { from, url, title } => {
                let wid = self
                    .last_focused
                    .filter(|w| self.windows.get(w).is_some_and(|w| !w.private))
                    .or_else(|| self.windows.iter().find(|(_, w)| !w.private).map(|(id, _)| *id));
                if let Some(wid) = wid
                    && url_util::is_recordable(&url)
                {
                    self.create_tab(wid, &url, None, false);
                    let what = if title.is_empty() { url_util::real_to_display(&url) } else { title };
                    if let Some(w) = self.windows.get_mut(&wid) {
                        w.chrome_js(js_call("rb.notice", &json!(format!("From {from}: {what}"))));
                    }
                }
            }
            SyncEvent::Status => self.refresh_sync_pages(),
            SyncEvent::Pairing { code, peer } => {
                if let Some(s) = self.sync.as_mut() {
                    s.pairing = Some((code, peer));
                }
                self.refresh_sync_pages();
            }
        }
    }
}
