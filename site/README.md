# aesplin.com

The one-page website for Aesplin Dictation. Plain HTML, CSS and a little
JavaScript: no build step, no web fonts, no cookies or analytics.

- `index.html`, `styles.css`, `main.js`: the page. `main.js` asks GitHub for
  the latest release so the download buttons go straight to the installer and
  portable zip; without it they go to the latest release page.
- `assets/`: the Aesplin artwork, icons and the link-preview image (`og.png`).
- `netlify.toml`: Netlify settings (security headers, and only redeploying
  when `site/` changes).

Preview locally with `python3 -m http.server -d site 8000` and open
http://localhost:8000.

## Deploying on Netlify

In Netlify: **Add new site → Import an existing project → GitHub →
atulkj/aesplin-dictation**, then set **Base directory** to `site`, leave the build
command empty and set **Publish directory** to `site`. Pushes to `main` that
touch `site/` redeploy it.

## Moving aesplin.com from DreamHost to Netlify

This keeps DreamHost as the DNS host, so any email on the domain keeps working.

1. Deploy the site on Netlify as above and note its address, such as
   `aesplin.netlify.app`. Check it there first.
2. In Netlify, **Domain management → Add a domain** → `aesplin.com`. Netlify
   adds `www.aesplin.com` too and redirects one to the other.
3. In the DreamHost panel, under **Websites**, change aesplin.com's hosting to
   **DNS only** (DreamHost won't let you edit the main records while it hosts
   the site). Keep a copy of the old site's files first if you want them.
4. In DreamHost's DNS settings for aesplin.com, add:
   - an **A** record for the bare domain (host empty) → `75.2.60.5`
     (Netlify's load balancer);
   - a **CNAME** record for `www` → your Netlify address, such as
     `aesplin.netlify.app`.
     Leave MX and other email records alone.
5. Wait for DNS to update (minutes to a few hours, up to a day). Netlify then
   issues the HTTPS certificate on its own; check **Domain management → HTTPS**.

Alternative: move the whole domain's DNS to Netlify by switching the name
servers at the registrar to the four Netlify gives you. Copy any MX/TXT
records across first, or email on the domain stops.
