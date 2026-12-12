# aesplin.com

The one-page website for Aesplin Dictation. Plain HTML, CSS and a little
JavaScript: no build step, no web fonts, no cookies or analytics.

- `index.html`, `styles.css`, `main.js`: the page. `main.js` asks GitHub for
  the latest release so the download buttons go straight to the installer and
  portable zip; without it they go to the latest release page.
- `assets/`: the Aesplin artwork, icons and the link-preview image (`og.png`).
- `netlify.toml`: Netlify settings (security headers, `www` → bare domain, and
  only redeploying when `site/` changes).

Preview locally with `python3 -m http.server -d site 8000` and open
http://localhost:8000.

## Deploying on Netlify

In Netlify: **Add new site → Import an existing project → GitHub →
atulkj/aesplin-dictation**, then set **Base directory** to `site`, leave the build
command empty and set **Publish directory** to `site`. Pushes to `main` that
touch `site/` redeploy it.
