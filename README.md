<p align="center"><img src="assets/logo/ferrix.svg" width="96" height="96" alt="Ferrix logo"></p>

<h1 align="center">Ferrix</h1>

<p align="center">A calm, private web browser for Windows and Android. Filters the noise.</p>

<p align="center">
  <a href="https://github.com/JorgBurg1309/Ferrix/releases/download/v0.9.5/Ferrix-Setup-0.9.5.exe"><img src="docs/images/download.svg" width="300" height="52" alt="Download Ferrix for Windows"></a>
  <a href="https://github.com/JorgBurg1309/Ferrix/releases/download/android-v0.9.1/Ferrix-0.9.1.apk"><img src="docs/images/download-android.svg" width="300" height="52" alt="Download Ferrix for Android"></a>
</p>

<p align="center">Windows: version 0.9.5, about 34 MB, Windows 10 and 11, 64-bit<br>
Android: version 0.9.1, about 44 MB, Android 8 or newer, 64-bit ARM</p>

## Download & install

Both downloads are on the [latest release](https://github.com/JorgBurg1309/Ferrix/releases/latest).

**Windows**

1. Click **Download Ferrix for Windows** above and open `Ferrix-Setup-0.9.5.exe`.
2. If Windows shows "Windows protected your PC", click **More info**, then **Run anyway**. Windows
   shows this because the installer is not code-signed yet.
3. If asked, choose **Install for me only**. Then click **Install** and **Finish**, and open Ferrix
   from the Start menu.

**Android**

1. On your phone, tap **Download Ferrix for Android** above and open `Ferrix-0.9.1.apk`.
2. Android asks to allow **Install unknown apps** for the app you downloaded it with (your browser
   or Files app). Allow it, go back, and tap **Install**.
3. If Google Play Protect asks to scan the app, you can let it. Then tap **Open**.

![The Ferrix new tab page: a copper sun over teal waves behind the search box](docs/images/newtab.png)

![Ferrix showing a web page](docs/images/browsing.png)

## What you get

- **Bead, a built-in ad and tracker blocker.** It works on its own, and you can turn it off for a
  single site from the address bar.
- **Tab groups and tabs on the side.** Give groups a name and a color, drag them, fold them away, or move
  your tabs to a sidebar.
- **Light and dark mode.** Ferrix follows Windows, or you pick one.
- **Private windows.** Their history, cookies and other data are gone once you close them. Files
  you download stay.
- **Extensions from the Chrome Web Store,** with the ones you use often pinned to the toolbar
  (Windows).
- **Your bookmarks and passwords from your old browser,** brought over from a file (passwords on
  Windows only).
- **Your phone and PC in step,** without an account: see
  [Sync your phone and PC](#sync-your-phone-and-pc).
- **Servo, an optional second engine.** It is experimental: you can try it on any tab, and switch
  back with one click.

## Make Ferrix your default browser

1. In Ferrix, open the menu (the three lines at the top right) and choose **Settings**.
2. Under **General**, click **Make default**.
3. Windows opens its Default apps settings. On Windows 11, click **Set default** at the top. On
   Windows 10, click the browser under **Web browser** and choose Ferrix.

Links you open from other apps now open in Ferrix.

## Bring your bookmarks

1. In your old browser, export your bookmarks as an HTML file:
   - **Chrome:** open the bookmark manager (Ctrl+Shift+O), open its menu (three dots) and choose
     **Export bookmarks**.
   - **Edge:** open Favorites (Ctrl+Shift+O), open its menu (three dots) and choose
     **Export favorites**.
   - **Firefox:** open **Manage bookmarks** (Ctrl+Shift+O), then **Import and Backup** >
     **Export Bookmarks to HTML**.
2. In Ferrix, open the menu and choose **Bookmarks** (Ctrl+Shift+O).
3. Click **Import…** and pick the file you saved.

## Bring your passwords

On Windows:

1. In your old browser, export your passwords as a CSV file. In Chrome, open
   `chrome://password-manager/settings` and choose **Download file** next to **Export passwords**.
2. In Ferrix, open **Settings** > **Passwords and autofill**, click **Import…** and pick the file.
3. Close Ferrix and open it again: the passwords are added when it starts.
4. Delete the CSV file. Anyone who opens it can read your passwords.

## Extensions

On Windows, open an extension in the [Chrome Web Store](https://chromewebstore.google.com/) and click **Add to
Chrome**. Ferrix shows what the extension can do and asks you first. The puzzle piece in the toolbar
opens your extensions; pin the ones you use often. They don't update by themselves: add them again
for a new version.

## Update

**On Windows:** open **Settings** > **About** and click **Check for updates**. If there is a new
version, Ferrix downloads it, closes to install it, and opens again.

**On Android** (0.9.1 or newer): open **Settings** > **About Ferrix** and tap **Check**. If there is
a new version, tap **Update** and confirm when Android asks.

## Uninstall

Open Windows **Settings** > **Apps** > **Installed apps** (on Windows 10: **Apps & features**),
find **Ferrix**, and choose **Uninstall**.

The uninstaller asks whether to also delete your browsing data: history, bookmarks, saved
passwords and settings. If you say no, they stay in `%LOCALAPPDATA%\Ferrix` and Ferrix finds them
again if you reinstall it. To remove them later, delete that folder.

## Ferrix for Android

<p>
  <img src="docs/images/android-newtab.png" width="240" alt="Ferrix for Android: the new tab page with the copper sun">
  <img src="docs/images/android-browsing.png" width="240" alt="Ferrix for Android showing a web page, with the address bar at the bottom">
  <img src="docs/images/android-tabs.png" width="240" alt="Ferrix for Android: open tabs as a grid of page cards, a tab group shown as a stack">
</p>

The same Bead blocker, bookmarks and sunset new tab page, made for your phone:

- **The address bar sits at the bottom,** in reach of your thumb, and hides while you scroll.
  Swipe on it to switch tabs, or move it to the top in Settings >
  **Appearance**. The + next to it opens a new tab.
- **On a foldable or tablet,** Ferrix spreads out like on your PC: the address bar on top and your
  tabs in a row below it.
- **Tabs as cards** with a picture of each page. Swipe a card away to close it; groups show as
  a stack you can open, or hold and drag to another place. Long-press to select several tabs, then group, bookmark or close them
  (with Undo).
- **Private tabs** keep no history, and their cookies are deleted when you close the last one.
- **Bead per site,** bookmarks, history, find in page, downloads and a desktop site switch in
  the menu.
- **Servo, as on Windows.** Turn on "Servo engine" in the menu to see a page drawn by Servo
  instead of Android's own engine. It is experimental: find in page, downloads and uploads don't
  work there yet, and some sites look off.

To install it, see [Download & install](#download--install) at the top.

To make Ferrix your default browser, open its menu, choose **Settings** > **General** and tap
**Make Ferrix the default browser**. To bring your bookmarks over, copy the bookmarks file from
your old browser (see above) to the phone, then tap **Import bookmarks** on that same page.

To uninstall, press and hold the Ferrix icon and choose **Uninstall**. This also deletes its
history, bookmarks and settings.

## Sync your phone and PC

Ferrix on your phone and on your PC can share bookmarks, history, open tabs and your search and
Bead settings, and send a tab from one to the other. They talk to each other directly on your
own network: there is no account and no cloud, and everything between them is encrypted end to
end. Private windows and private tabs are never synced.

To pair them, with both on the same Wi-Fi:

1. On your PC, open Ferrix's **Settings**, go to **Devices** and click **Pair a phone**. A code
   appears; it works once, for two minutes.
2. On your phone, open Ferrix's **Settings**, go to **Devices** and tap **Scan the code**. Point
   the camera at the code on your PC.
3. Both now show the same six digits. If they match, confirm on both.

Then:

- **Your PC's tabs** are in the phone's tab screen, under the PC icon. **Your phone's tabs** are
  in Ferrix on your PC under the menu, **Devices**.
- **Send a tab:** on the phone, open the page menu and tap **Send to** your PC (or select several
  tabs and tap **Send to PC**). On the PC, right-click a tab and choose **Send to** your phone; it
  arrives as a notification the next time the phone syncs.
- Your phone syncs when you open Ferrix and about every 15 minutes on Wi-Fi. Settings > Devices
  shows when each device last synced, or why it couldn't ("PC not found on this network").
- In **Settings > Devices** you choose what syncs, and **Remove** a device to stop it syncing.
- Using a VPN such as Tailscale, or a network that keeps devices apart? Enter the other device's
  address under **Devices**.

Windows asks whether Ferrix may accept connections the first time you pair. Allow it on
**private** networks (your home) only.

## Privacy

What Ferrix stores, and where:

- Your history, bookmarks, settings, open tabs, download list and site permissions are stored in
  `%LOCALAPPDATA%\Ferrix` on your PC. Cookies, the cache and saved passwords are in its `webview2`
  folder. History older than about a year (12 to 15 months) is deleted, on every paired device.
- There is no account. Nothing is copied to a server. If you pair your phone, the two copy your
  bookmarks, history, open tabs and search and Bead settings to each other, directly and
  encrypted (see "Sync your phone and PC").
- Private windows keep their data in a temporary folder that is deleted when you close the last
  one.

What leaves your PC, besides the pages you visit:

- **Search suggestions.** While you type in the address bar or the new tab search box, what you
  type is sent to your search engine (DuckDuckGo unless you choose another) to get suggestions.
  Text that looks like a web address, such as `example.com`, is not sent.
  Turn this off in Settings > **General** > **Search suggestions**.
- **Microsoft's safety checks.** Ferrix uses the web engine built into Windows, made by Microsoft.
  Like in Microsoft Edge, Microsoft Defender SmartScreen checks sites and downloads, and your
  Windows privacy settings for diagnostic data apply to it.
- **Pages in Servo** are loaded by Servo directly. Servo has no reporting of its own.

On Android, Ferrix keeps its data inside the app, where other apps cannot read it. Search
suggestions work the same way as on Windows: addresses are never sent, and private tabs send
nothing. There is no switch to turn them off yet. Pages are drawn by Android System WebView, made
by Google, which checks sites with Google Safe Browsing.

Ferrix itself does not send usage data, crash reports or anything else to its makers. It looks for a
new version, on GitHub, only when you click **Check for updates** (**Check** on Android). Extensions you add come from
Google's Chrome Web Store, and follow their makers' rules. The ad
and tracker lists come with Ferrix and are updated with new versions; Ferrix does not download
them. You can also ask sites not to track you in Settings > **Privacy and security**. This is off
by default, and sites decide whether to honor it.

## Need help?

In Ferrix, open **Settings** > **About** (**About Ferrix** on Android) > **Report a problem**, or go straight to
[report a problem on GitHub](https://github.com/JorgBurg1309/Ferrix/issues/new/choose). Say which
device you use and what happened, step by step. Ideas are welcome there too.

---

Want to build Ferrix yourself? See [docs/BUILDING.md](docs/BUILDING.md).

## License

Ferrix is free software: you can redistribute it and/or modify it under the terms of the
[GNU General Public License](LICENSE), version 3 or (at your option) any later version. It comes
with ABSOLUTELY NO WARRANTY.

Ferrix is built from third-party components (such as the Servo engine, under the Mozilla Public
License 2.0, and many Rust crates and Android libraries). They keep their own licenses; see
[THIRD-PARTY-LICENSES](THIRD-PARTY-LICENSES), or **Settings** > **About** > **Open-source
licenses** in either app.
