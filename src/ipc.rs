// SPDX-License-Identifier: GPL-3.0-or-later
//! Messages sent from JavaScript (browser UI, web pages, internal pages) to Rust.

use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Msg {
    // ---- browser UI ----
    Ready,
    Navigate {
        input: String,
        #[serde(default)]
        new_tab: bool,
    },
    OpenUrl {
        url: String,
        #[serde(default)]
        new_tab: bool,
    },
    Back,
    Forward,
    Reload,
    Stop,
    Home,
    NewTab,
    CloseTab {
        id: u64,
    },
    /// `hold`: a press on the tab that may become a drag; keyboard focus stays in the tab
    /// strip (Escape cancels the drag) until `tabDragEnd`.
    ActivateTab {
        id: u64,
        #[serde(default)]
        hold: bool,
    },
    /// A tab is being dragged in the strip: the strip's fresh layout and the pointer. The answer
    /// is `rb.dragZone(token, seq, zone)`: where the gap opens and which group lights up.
    /// `group`: this whole group is dragged by its label, not tab `id`.
    TabDragOver {
        id: u64,
        #[serde(default)]
        group: Option<crate::tab_groups::GroupId>,
        token: u64,
        #[serde(default)]
        seq: u64,
        layout: crate::tab_drop::Layout,
    },
    /// A tab drag started (`on`) or ended: the tab strip's webview goes over the page's (and
    /// back), so the page can't take the mouse during the drag.
    DragOverlay {
        on: bool,
    },
    /// A press on a tab ended. `moved`: it was a drag. `at`: where the button was let go:
    /// "strip" (dropped there, decided from `layout`), "away" (elsewhere in the window: no
    /// change), "outside" (outside the window, at `screen_x`/`screen_y`: into the window under
    /// the pointer, or a new window when `far`), "cancel" (Escape, lost capture, focus lost).
    /// `group` as in `tabDragOver`.
    TabDragEnd {
        id: u64,
        #[serde(default)]
        group: Option<crate::tab_groups::GroupId>,
        #[serde(default)]
        token: u64,
        #[serde(default)]
        moved: bool,
        at: String,
        #[serde(default)]
        layout: Option<crate::tab_drop::Layout>,
        #[serde(default)]
        screen_x: f64,
        #[serde(default)]
        screen_y: f64,
        #[serde(default)]
        far: bool,
    },
    MoveTab {
        id: u64,
        index: usize,
    },
    /// A tab dropped after a drag in the tab strip: its new index and its group there
    /// (`None`: no group), as the strip showed it when the pointer was let go.
    PlaceTab {
        id: u64,
        index: usize,
        #[serde(default)]
        group: Option<crate::tab_groups::GroupId>,
    },
    /// The engine switch in the command bar: show the active tab's page in `engine`.
    SetTabEngine {
        engine: crate::engine::EngineKind,
    },
    DetachTab {
        id: u64,
        screen_x: f64,
        screen_y: f64,
    },
    FocusContent,
    /// The sound button on a tab.
    ToggleMute {
        id: u64,
    },
    /// Right-click on a tab: its context menu at client (`x`, `y`).
    TabMenu {
        id: u64,
        x: f64,
        y: f64,
    },
    /// The pointer rests on a tab: show its hover card at client (`x`, `y`);
    /// `id` = null hides the card.
    TabHover {
        id: Option<u64>,
        #[serde(default)]
        x: f64,
        #[serde(default)]
        y: f64,
    },
    /// The hover card for tab `id` is laid out and `h` CSS px tall (from the card itself).
    HovercardSize {
        id: u64,
        h: f64,
    },
    /// The address bar text changed while typing: suggest. The dropdown goes under
    /// the address bar, whose client rect is (`x`, `y`, `w`) with `y` its bottom edge.
    /// `complete`: inline completion is wanted (the user did not just delete text).
    OmniInput {
        text: String,
        x: f64,
        y: f64,
        w: f64,
        #[serde(default)]
        complete: bool,
    },
    /// Keyboard selection in the address bar suggestions (`index` row).
    OmniSelect {
        index: usize,
    },
    /// Hide the address bar suggestions.
    OmniHide,
    /// From the suggestions dropdown: open row `index`.
    OmniPick {
        index: usize,
        #[serde(default)]
        new_tab: bool,
    },
    /// Click on the security indicator: show the site info popup at client (`x`, `y`).
    /// Where the permission prompt goes (below the address bar's site icon).
    PermissionAnchor {
        x: f64,
        y: f64,
    },
    /// Click on the "pop-ups blocked" indicator in the address bar.
    PopupsInfo {
        x: f64,
        y: f64,
    },
    /// A popup's content height (CSS px), so the popup can be sized to fit.
    PopupHeight {
        h: f64,
    },
    /// The downloads button: show the downloads panel under it.
    DownloadsPanel {
        x: f64,
        y: f64,
    },
    SiteInfo {
        x: f64,
        y: f64,
    },
    /// From the certificate warning page: continue to `url` despite the error.
    CertProceed {
        url: String,
    },
    /// A page starts: asks for the CSS that hides its ads (answered for the tab's own URL).
    HidingCss,
    /// The user typed into a form on the page (true) or sent it (false).
    FormDirty {
        dirty: bool,
    },
    /// The page looks like an article (reader view can show it).
    Readerable {
        #[serde(default)]
        value: bool,
    },
    /// The reader view opened or closed in the page (`failed`: no article was found).
    ReaderState {
        open: bool,
        #[serde(default)]
        failed: bool,
    },
    /// The reader view's text size, theme or font changed.
    ReaderPrefs {
        size: i64,
        theme: String,
        font: String,
    },
    /// From the HTTPS-only page: open `url` over plain http after all.
    /// The engine error page: open its address in Servo again.
    RetryInServo {
        url: String,
    },
    HttpProceed {
        url: String,
    },
    /// The pointer entered the tab strip (the user may switch tabs soon).
    TabStripEnter,
    /// Click on a tab group's label: collapse or expand it.
    GroupToggle {
        id: u32,
    },
    /// Right-click on a tab group's label: its editor at client (`x`, `y`).
    GroupMenu {
        id: u32,
        x: f64,
        y: f64,
    },
    /// From the group editor: rename, color, newTab, ungroup, close.
    GroupAction {
        id: u32,
        action: String,
        #[serde(default)]
        value: String,
    },
    /// From the tab search popup: rank tabs for this query.
    TabSearchQuery {
        query: String,
    },
    /// From the tab search popup: switch to this tab (in any window).
    TabSearchPick {
        id: u64,
    },
    /// From the tab search popup: close this tab and keep the popup open.
    TabSearchClose {
        id: u64,
    },
    /// Start moving the window (pointer down on an empty title-bar area).
    WindowDrag,
    WindowToggleMaximize,
    WindowMinimize,
    /// Close the window (goes through the normal close request).
    WindowClose,
    /// Start resizing from the top edge (`n`, `nw`, `ne`).
    WindowResize {
        dir: String,
    },
    /// Right-click on the title bar: the window's system menu at a screen position.
    WindowSystemMenu {
        screen_x: f64,
        screen_y: f64,
    },
    Find {
        query: String,
        forward: bool,
        #[serde(default)]
        incremental: bool,
    },
    FindClose,
    Menu {
        x: f64,
        y: f64,
    },
    MenuAction {
        action: String,
        /// Keep the menu open (zoom buttons).
        #[serde(default)]
        keep: bool,
    },
    MenuClose,
    Shortcut {
        name: String,
    },
    /// F6 moved past the last pane of the browser UI: give the keyboard to the page.
    FocusPage,

    // ---- web pages (token-authenticated injected script) ----
    PageInfo {
        url: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        favicon: Option<String>,
    },
    FindResult {
        count: usize,
        index: usize,
    },

    // ---- internal ferrix:// pages ----
    #[serde(rename = "newtab.data")]
    NewtabData,
    /// An internal page finished starting (common.js): its engine and bridge work.
    PageReady,
    /// An internal page has drawn its first data; `at` is when (ms since 1970), for timing.
    PageDrawn {
        at: f64,
    },
    /// Remove a site's tile from the new tab page.
    #[serde(rename = "newtab.hide")]
    NewtabHide {
        site: String,
    },
    /// Bring back a removed tile (`site`), or all of them (None).
    #[serde(rename = "newtab.restore")]
    NewtabRestore {
        #[serde(default)]
        site: Option<String>,
    },
    /// Text typed in the new tab page's search box: answer with suggestions.
    #[serde(rename = "newtab.suggest")]
    NewtabSuggest {
        text: String,
    },
    #[serde(rename = "history.query")]
    HistoryQuery {
        #[serde(default)]
        query: String,
    },
    #[serde(rename = "history.delete")]
    HistoryDelete {
        urls: Vec<String>,
    },
    #[serde(rename = "history.clear")]
    HistoryClear,
    /// Ask for the recently closed tabs list.
    #[serde(rename = "history.closed")]
    HistoryClosed,
    /// Reopen a recently closed tab (by its id in the list).
    #[serde(rename = "history.reopen")]
    HistoryReopen {
        id: u64,
    },
    // ---- device sync (Settings > Devices, ferrix://devices, the tab menu) ----
    #[serde(rename = "sync.get")]
    SyncGet,
    #[serde(rename = "sync.pair")]
    SyncPair,
    #[serde(rename = "sync.confirm")]
    SyncConfirm {
        accept: bool,
    },
    #[serde(rename = "sync.remove")]
    SyncRemove {
        id: String,
    },
    #[serde(rename = "sync.types")]
    SyncTypes {
        bookmarks: bool,
        history: bool,
        settings: bool,
        tabs: bool,
    },
    #[serde(rename = "sync.address")]
    SyncAddress {
        id: String,
        address: String,
    },
    #[serde(rename = "sync.now")]
    SyncNow,
    #[serde(rename = "sync.sendTab")]
    SyncSendTab {
        device: String,
        url: String,
        #[serde(default)]
        title: String,
    },
    #[serde(rename = "bookmarks.list")]
    BookmarksList,
    #[serde(rename = "bookmarks.import")]
    BookmarksImport {
        html: String,
    },
    #[serde(rename = "bookmarks.export")]
    BookmarksExport,
    #[serde(rename = "bookmarks.add")]
    BookmarksAdd {
        title: String,
        url: String,
    },
    #[serde(rename = "bookmarks.update")]
    BookmarksUpdate {
        id: u64,
        title: String,
        url: String,
    },
    #[serde(rename = "bookmarks.delete")]
    BookmarksDelete {
        id: u64,
    },
    #[serde(rename = "bookmarks.move")]
    BookmarksMove {
        id: u64,
        index: usize,
    },
    #[serde(rename = "downloads.list")]
    DownloadsList,
    #[serde(rename = "downloads.open")]
    DownloadsOpen {
        id: u64,
    },
    #[serde(rename = "downloads.show")]
    DownloadsShow {
        id: u64,
    },
    #[serde(rename = "downloads.remove")]
    DownloadsRemove {
        id: u64,
    },
    #[serde(rename = "downloads.cancel")]
    DownloadsCancel {
        id: u64,
    },
    #[serde(rename = "downloads.pause")]
    DownloadsPause {
        id: u64,
    },
    #[serde(rename = "downloads.resume")]
    DownloadsResume {
        id: u64,
    },
    #[serde(rename = "downloads.clear")]
    DownloadsClear,
    #[serde(rename = "settings.get")]
    SettingsGet,
    /// ferrix://engines asks for both engines' versions and features.
    #[serde(rename = "engines.get")]
    EnginesGet,
    #[serde(rename = "settings.set")]
    SettingsSet {
        key: String,
        value: serde_json::Value,
    },
    /// ferrix://extensions: list installed extensions (answered with an "extensions" message).
    #[serde(rename = "extensions.list")]
    ExtensionsList,
    /// Install the unpacked extension in this folder.
    #[serde(rename = "extensions.add")]
    ExtensionsAdd {
        path: String,
    },
    /// Pick a folder with the Windows folder dialog, then install it.
    #[serde(rename = "extensions.browse")]
    ExtensionsBrowse,
    #[serde(rename = "extensions.remove")]
    ExtensionsRemove {
        id: String,
    },
    #[serde(rename = "extensions.enable")]
    ExtensionsEnable {
        id: String,
        on: bool,
    },
    /// Open the extension's options page in a new tab.
    #[serde(rename = "extensions.options")]
    ExtensionsOptions {
        id: String,
    },
    /// Settings: list the sites that have cookies (answered with a "siteData" message).
    #[serde(rename = "siteData.list")]
    SiteDataList,
    /// Settings: delete one site's cookies and storage.
    #[serde(rename = "siteData.delete")]
    SiteDataDelete {
        site: String,
    },
    /// Settings > About: look for a newer release; download and start its installer.
    #[serde(rename = "update.check")]
    UpdateCheck,
    #[serde(rename = "update.install")]
    UpdateInstall,
    /// Open an extension's pop-up: from its toolbar button (right edge `x`, below `y`) or the list.
    ExtOpen {
        id: String,
        #[serde(default)]
        x: Option<f64>,
        #[serde(default)]
        y: f64,
    },
    /// The toolbar's extensions list, with its right edge at `x`.
    ExtMenu {
        x: f64,
        y: f64,
    },
    ExtPin {
        id: String,
        on: bool,
    },
    /// An extension's pop-up tells its size.
    PopupSize {
        w: f64,
        h: f64,
    },
    /// The store's "Add" button was clicked: add the extension the tab's own address names.
    #[serde(rename = "storeAdd")]
    StoreAdd,
    /// The text of a password file exported by another browser.
    #[serde(rename = "passwords.import")]
    PasswordsImport {
        csv: String,
    },
    /// Save the passwords as a CSV file (after Windows checked who is asking).
    #[serde(rename = "passwords.export")]
    PasswordsExport,
    #[serde(rename = "settings.clearData")]
    SettingsClearData {
        history: bool,
        downloads: bool,
        cookies: bool,
        #[serde(default)]
        passwords: bool,
        #[serde(default)]
        autofill: bool,
    },
}

impl Msg {
    pub fn parse(body: &str) -> Option<(Msg, Option<String>)> {
        let v: serde_json::Value = serde_json::from_str(body).ok()?;
        let token = v.get("token").and_then(|t| t.as_str()).map(str::to_string);
        let msg = serde_json::from_value(v).ok()?;
        Some((msg, token))
    }

    /// Messages a web page's injected (token-holding) script may send.
    pub fn allowed_from_web_page(&self) -> bool {
        matches!(
            self,
            Msg::Shortcut { .. }
                | Msg::PageInfo { .. }
                | Msg::FindResult { .. }
                // Only honoured while the tab shows the warning for exactly this URL.
                | Msg::CertProceed { .. }
                | Msg::HttpProceed { .. }
                | Msg::RetryInServo { .. }
                | Msg::HidingCss
                // Only on an extension's page in the Chrome Web Store, and the user is asked.
                | Msg::StoreAdd
                | Msg::Readerable { .. }
                | Msg::FormDirty { .. }
                | Msg::ReaderState { .. }
                | Msg::ReaderPrefs { .. }
        )
    }

    /// Messages internal pages may send (on top of the web-page set).
    pub fn allowed_from_internal_page(&self) -> bool {
        matches!(
            self,
            Msg::Navigate { .. }
                | Msg::OpenUrl { .. }
                | Msg::SiteDataList
                | Msg::SiteDataDelete { .. }
                | Msg::NewtabData
                | Msg::PageReady
                | Msg::PageDrawn { .. }
                | Msg::NewtabHide { .. }
                | Msg::NewtabRestore { .. }
                | Msg::NewtabSuggest { .. }
                | Msg::HistoryQuery { .. }
                | Msg::HistoryDelete { .. }
                | Msg::HistoryClear
                | Msg::HistoryClosed
                | Msg::HistoryReopen { .. }
                | Msg::BookmarksList
                | Msg::BookmarksAdd { .. }
                | Msg::BookmarksImport { .. }
                | Msg::BookmarksExport
                | Msg::ExtensionsList
                | Msg::ExtensionsAdd { .. }
                | Msg::ExtensionsBrowse
                | Msg::ExtensionsRemove { .. }
                | Msg::ExtensionsEnable { .. }
                | Msg::ExtensionsOptions { .. }
                | Msg::BookmarksUpdate { .. }
                | Msg::BookmarksDelete { .. }
                | Msg::BookmarksMove { .. }
                | Msg::DownloadsList
                | Msg::DownloadsOpen { .. }
                | Msg::DownloadsShow { .. }
                | Msg::DownloadsRemove { .. }
                | Msg::DownloadsClear
                | Msg::DownloadsCancel { .. }
                | Msg::DownloadsPause { .. }
                | Msg::DownloadsResume { .. }
                | Msg::SettingsGet
                | Msg::SyncGet
                | Msg::SyncPair
                | Msg::SyncConfirm { .. }
                | Msg::SyncRemove { .. }
                | Msg::SyncTypes { .. }
                | Msg::SyncAddress { .. }
                | Msg::SyncNow
                | Msg::SyncSendTab { .. }
                | Msg::EnginesGet
                | Msg::SettingsSet { .. }
                | Msg::UpdateCheck
                | Msg::UpdateInstall
                | Msg::PasswordsImport { .. }
                | Msg::PasswordsExport
                | Msg::SettingsClearData { .. }
        )
    }
}

/// Decide whether a message from a page webview should be accepted.
/// `page_is_internal`: the sending document is an `ferrix://` page.
pub fn accept_content_msg(
    msg: &Msg,
    token: Option<&str>,
    expected_token: &str,
    page_is_internal: bool,
) -> bool {
    let token_ok = token == Some(expected_token);
    (token_ok && msg.allowed_from_web_page())
        || (page_is_internal && msg.allowed_from_internal_page())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_messages() {
        let (m, t) = Msg::parse(r#"{"cmd":"navigate","input":"rust","newTab":true}"#).unwrap();
        assert_eq!(
            m,
            Msg::Navigate {
                input: "rust".into(),
                new_tab: true
            }
        );
        assert_eq!(t, None);
        let (m, t) = Msg::parse(r#"{"cmd":"shortcut","name":"newTab","token":"abc"}"#).unwrap();
        assert_eq!(
            m,
            Msg::Shortcut {
                name: "newTab".into()
            }
        );
        assert_eq!(t.as_deref(), Some("abc"));
        let (m, _) = Msg::parse(r#"{"cmd":"history.query","query":"x"}"#).unwrap();
        assert_eq!(m, Msg::HistoryQuery { query: "x".into() });
        let (m, _) = Msg::parse(r#"{"cmd":"moveTab","id":3,"index":0}"#).unwrap();
        assert_eq!(m, Msg::MoveTab { id: 3, index: 0 });
        let (m, _) = Msg::parse(r#"{"cmd":"placeTab","id":3,"index":4,"group":2}"#).unwrap();
        assert_eq!(
            m,
            Msg::PlaceTab {
                id: 3,
                index: 4,
                group: Some(2)
            }
        );
        let (m, _) = Msg::parse(r#"{"cmd":"placeTab","id":3,"index":4,"group":null}"#).unwrap();
        assert_eq!(
            m,
            Msg::PlaceTab {
                id: 3,
                index: 4,
                group: None
            }
        );
        let (m, _) = Msg::parse(
            r#"{"cmd":"tabDragEnd","id":3,"moved":true,"at":"strip","layout":{"vertical":false,"x":10,"y":5,"tabs":[{"id":3,"r":[0,0,100,28]}],"groups":[{"id":2,"chip":[104,0,160,28],"track":[101,0,300,32]}]}}"#,
        )
        .unwrap();
        let Msg::TabDragEnd {
            id: 3,
            moved: true,
            at,
            layout: Some(l),
            far: false,
            ..
        } = m
        else {
            panic!("{m:?}");
        };
        assert_eq!(at, "strip");
        assert_eq!(
            (l.tabs[0].id, l.tabs[0].r.0[2], l.groups[0].track.0[2]),
            (3, 100.0, 300.0)
        );
        let (m, _) = Msg::parse(r#"{"cmd":"activateTab","id":4,"hold":true}"#).unwrap();
        assert_eq!(m, Msg::ActivateTab { id: 4, hold: true });
        let (m, _) = Msg::parse(r#"{"cmd":"activateTab","id":4}"#).unwrap();
        assert_eq!(m, Msg::ActivateTab { id: 4, hold: false });
        let (m, _) = Msg::parse(r#"{"cmd":"setTabEngine","engine":"servo"}"#).unwrap();
        assert_eq!(
            m,
            Msg::SetTabEngine {
                engine: crate::engine::EngineKind::Servo
            }
        );
        let (m, _) =
            Msg::parse(r#"{"cmd":"pageInfo","url":"https://a/","title":"A","favicon":null}"#)
                .unwrap();
        assert!(matches!(m, Msg::PageInfo { favicon: None, .. }));
    }

    #[test]
    fn rejects_garbage() {
        assert!(Msg::parse("not json").is_none());
        assert!(Msg::parse(r#"{"cmd":"nope"}"#).is_none());
        assert!(Msg::parse(r#"{"cmd":"closeTab"}"#).is_none());
    }

    #[test]
    fn content_permissions() {
        let shortcut = Msg::Shortcut {
            name: "newTab".into(),
        };
        let hist = Msg::HistoryClear;
        // web page with valid token: shortcuts only
        assert!(accept_content_msg(&shortcut, Some("t"), "t", false));
        assert!(!accept_content_msg(&hist, Some("t"), "t", false));
        // forged token
        assert!(!accept_content_msg(&shortcut, Some("x"), "t", false));
        assert!(!accept_content_msg(&shortcut, None, "t", false));
        // internal page without token
        assert!(accept_content_msg(&hist, None, "t", true));
        assert!(!accept_content_msg(
            &Msg::CloseTab { id: 1 },
            None,
            "t",
            true
        ));
    }
}
