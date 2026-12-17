<p align="center"><img src="assets/logo/ferrix.svg" width="96" height="96" alt="Ferrix logo"></p>

<h1 align="center">Ferrix</h1>

<p align="center">A calm, private web browser for Windows. Filters the noise.</p>

<p align="center">
  <a href="https://github.com/JorgBurg1309/Ferrix/releases/latest/download/Ferrix-Setup.exe"><img src="docs/images/download.svg" width="300" height="52" alt="Download Ferrix for Windows"></a>
</p>

<p align="center">Version 1.0.0 · about 33 MB · Windows 10 and 11, 64-bit</p>

![The Ferrix new tab page: a copper sun over teal waves behind the search box](docs/images/newtab.png)

![Ferrix showing a web page](docs/images/browsing.png)

## What you get

- **Bead, a built-in ad and tracker blocker.** It works on its own, and you can turn it off for a
  single site from the address bar.
- **Tab groups and tabs on the side.** Give groups a name and a color, fold them away, or move
  your tabs to a sidebar.
- **Light and dark mode.** Ferrix follows Windows, or you pick one.
- **Private windows.** Their history, cookies and other data are gone once you close them. Files
  you download stay.
- **Your bookmarks from your old browser,** brought over from a bookmarks file.
- **Servo, an optional second engine.** It is experimental: you can try it on any tab, and switch
  back with one click.

## Install in 1 minute

1. Click **Download Ferrix for Windows** above.
2. Open the downloaded file, `Ferrix-Setup.exe`.
3. If Windows shows "Windows protected your PC", click **More info**, then **Run anyway**. Windows
   shows this because the installer is not signed yet.
4. If asked, choose **Install for me only**. Then click **Install** and **Finish**.
5. Open Ferrix from the Start menu. There is also a "Ferrix private window" entry.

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

## Uninstall

Open Windows **Settings** > **Apps** > **Installed apps** (on Windows 10: **Apps & features**),
find **Ferrix**, and choose **Uninstall**.

The uninstaller asks whether to also delete your browsing data: history, bookmarks, saved
passwords and settings. If you say no, they stay in `%LOCALAPPDATA%\Ferrix` and Ferrix finds them
again if you reinstall it. To remove them later, delete that folder.

## Ferrix for Android

Ferrix also comes as an Android app (Android 8 or newer), with the same Bead blocker, bookmarks
and sunset new tab page. The address bar sits at the bottom; swipe on it to switch tabs. It has
tab groups, private tabs, and imports the same bookmarks file as the Windows app.

The Android download will be on the [releases page](https://github.com/JorgBurg1309/Ferrix/releases)
with the next release. To install it, open the downloaded `.apk` on your phone and allow your
browser to install apps when Android asks. To make Ferrix your default browser, open Ferrix's
**Settings** and tap **Make Ferrix the default browser**.

## Privacy

What Ferrix stores, and where:

- Your history, bookmarks, settings, open tabs, download list and site permissions are stored in
  `%LOCALAPPDATA%\Ferrix` on your PC. Cookies, the cache and saved passwords are in its `webview2`
  folder.
- There is no account and no sync. Nothing is copied to a server.
- Private windows keep their data in a temporary folder that is deleted when you close the last
  one.

What leaves your PC, besides the pages you visit:

- **Search suggestions.** While you type in the address bar or the new tab search box, what you
  type is sent to your search engine (DuckDuckGo unless you choose another) to get suggestions.
  Text that looks like a web address, such as `example.com`, is not sent.
  Turn this off in Settings > **Search** > **Search suggestions**.
- **Microsoft's safety checks.** Ferrix uses the web engine built into Windows, made by Microsoft.
  Like in Microsoft Edge, Microsoft Defender SmartScreen checks sites and downloads, and your
  Windows privacy settings for diagnostic data apply to it.
- **Pages in Servo** are loaded by Servo directly. Servo has no reporting of its own.

Ferrix itself does not send usage data, crash reports or anything else to its makers. The ad
and tracker lists come with Ferrix and are updated with new versions; Ferrix does not download
them. You can also ask sites not to track you in Settings > **Privacy and security**. This is off
by default, and sites decide whether to honor it.

## Need help?

Open an issue on [GitHub Issues](https://github.com/JorgBurg1309/Ferrix/issues). Say which
Windows version you use and what happened, step by step.

---

Want to build Ferrix yourself? See [docs/BUILDING.md](docs/BUILDING.md).
Ferrix uses open-source software; see [THIRD-PARTY-LICENSES](THIRD-PARTY-LICENSES).
