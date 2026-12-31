# Privacy

Download Buddy has no accounts, no analytics, no advertising and no server of its own. Nothing about
you or your downloads is sent to its authors.

## What goes over the network

- The sites you download from see your requests, as with a browser.
- When you paste a link, the app asks that link's own site for the title and picture right away. The
  browser extension does the same when you open it on a video page of a known video site, with that
  site's cookies, and never in a private window.
- Torrents: other peers and trackers see your IP address and which torrent you share. With DHT on
  (Settings), so does the DHT network.
- yt-dlp, FFmpeg and Deno updates come from GitHub and the FFmpeg build site used for macOS.
- Once a day the desktop and Android apps ask GitHub whether a newer Download Buddy has been
  released. GitHub sees your IP address and the app's version. Turn this off in Settings.
- If you set a proxy, requests go through it.

## What the browser extension handles

To download a file the way your browser would, the extension passes the link, the page it came from,
your browser's user agent and that site's cookies to the Download Buddy app **on the same device**
(through the browser's native messaging, or a paired connection on `127.0.0.1` for phone browsers).
It reads pages to find videos and links. None of this leaves your device except as part of the
download you asked for.

## What is stored on your device

The download list, settings, and, until a download finishes, the cookies or sign-in it needs. They
are in the app's data folder, which other users of the computer cannot read. A proxy password is
kept in the system's credential store where there is one.
